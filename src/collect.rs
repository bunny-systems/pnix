use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf, absolute};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::check::Problem;
use crate::declaration::Declaration;
use crate::discover::discover;
use crate::nix;
use crate::parallel::in_parallel;

const COLLECT_NIX: &str = include_str!("collect.nix");

#[derive(Debug, PartialEq)]
pub(crate) struct Collected {
    pub(crate) name: String,
    pub(crate) file: PathBuf,
    pub(crate) line: Option<u32>,
    pub(crate) declaration: Declaration,
}

impl Collected {
    pub(crate) fn location(&self) -> String {
        location(&self.file, self.line)
    }
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Collection {
    pub(crate) collected: Vec<Collected>,
    pub(crate) unreadable_files: Vec<PathBuf>,
}

#[derive(Deserialize)]
struct Entry {
    line: Option<u32>,
    declaration: Value,
}

pub(crate) fn collect(root: &Path) -> Result<Collection, Vec<Problem>> {
    let unsearchable = |error: io::Error| vec![problem(error.to_string(), vec![])];
    let root = absolute(root).map_err(unsearchable)?;
    let files = discover(&root).map_err(unsearchable)?;

    let mut collection = Collection::default();
    let mut problems = Vec::new();
    for (file, answer) in files.iter().zip(in_parallel(&files, |file| evaluate(file))) {
        let file = file.strip_prefix(&root).unwrap_or(file);
        match answer {
            Ok(json) => read_answer(file, &json, &mut collection, &mut problems),
            Err(details) => problems.push(problem(file.display().to_string(), details)),
        }
    }

    if problems.is_empty() {
        Ok(collection)
    } else {
        Err(problems)
    }
}

fn evaluate(file: &Path) -> Result<String, Vec<String>> {
    nix::evaluate(
        COLLECT_NIX,
        &[("file", file.as_os_str())],
        &[("experimental-features", "")],
    )
}

fn read_answer(file: &Path, json: &str, collection: &mut Collection, problems: &mut Vec<Problem>) {
    let entries: BTreeMap<String, Entry> = match serde_json::from_str(json) {
        Ok(Some(entries)) => entries,
        Ok(None) => {
            collection.unreadable_files.push(file.to_owned());
            return;
        }
        Err(error) => {
            let details = vec![format!("could not read the answer from Nix: {error}")];
            problems.push(problem(file.display().to_string(), details));
            return;
        }
    };

    for (name, Entry { line, declaration }) in entries {
        let headline = format!("pin `{name}` in {}", location(file, line));
        if !declaration.is_object() {
            let details = vec!["a pin has to be a set like `{ source = \"…\"; }`".to_owned()];
            problems.push(problem(headline, details));
            continue;
        }
        match serde_json::from_value(declaration.clone()) {
            Ok(declaration) => collection.collected.push(Collected {
                name,
                file: file.to_owned(),
                line,
                declaration,
            }),
            Err(_) => problems.push(problem(headline, wrong_fields(&declaration))),
        }
    }
}

// The error about a whole declaration does not say which field it is about.
fn wrong_fields(declaration: &Value) -> Vec<String> {
    let fields = declaration.as_object().into_iter().flatten();
    fields
        .filter_map(|(name, value)| {
            let only_this = json!({ name: value });
            let error = serde_json::from_value::<Declaration>(only_this).err()?;
            let in_nix_words = error
                .to_string()
                .replace("sequence", "list")
                .replace("a map", "a set")
                .replace("type: map", "type: set");
            Some(format!("`{name}`: {in_nix_words}"))
        })
        .collect()
}

fn location(file: &Path, line: Option<u32>) -> String {
    match line {
        Some(line) => format!("{}:{line}", file.display()),
        None => file.display().to_string(),
    }
}

fn problem(headline: String, details: Vec<String>) -> Problem {
    Problem { headline, details }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn collect_files(test: &str, files: &[(&str, &str)]) -> Result<Collection, Vec<Problem>> {
        let root = std::env::temp_dir().join(format!("pnix-{test}-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        for (file, content) in files {
            fs::write(root.join(file), content).unwrap();
        }
        let result = collect(&root);
        fs::remove_dir_all(&root).unwrap();
        result
    }

    fn locations(collection: &Collection) -> Vec<(&str, String)> {
        collection
            .collected
            .iter()
            .map(|entry| (entry.name.as_str(), entry.location()))
            .collect()
    }

    #[test]
    fn written_and_generated_pins_are_collected() {
        let collection = collect_files(
            "collected",
            &[
                (
                    "foot.nix",
                    "{ pkgs, ... }:\n{\n  pins.foot.source = \"https://codeberg.org/dnkl/foot\";\n  packages = [ pkgs.foot ];\n}",
                ),
                (
                    "generated.nix",
                    "{ lib, ... }:\n{\n  pins = builtins.mapAttrs (name: version: {\n    source = \"https://example.org/${name}\";\n    inherit version;\n  }) {\n    unzip = \"^2\";\n    bpmn = \"^1\";\n  };\n}",
                ),
            ],
        )
        .unwrap();
        assert_eq!(
            locations(&collection),
            [
                ("foot", "foot.nix:3".to_owned()),
                ("bpmn", "generated.nix:3".to_owned()),
                ("unzip", "generated.nix:3".to_owned()),
            ]
        );
        let unzip = &collection.collected[2].declaration;
        assert_eq!(unzip.source.as_deref(), Some("https://example.org/unzip"));
        assert_eq!(unzip.version.as_deref(), Some("^2"));
    }

    #[test]
    fn an_imported_pin_has_the_line_of_the_import() {
        let collection = collect_files(
            "imported",
            &[
                ("foot.nix", "{ pins = import ./list.nix; }"),
                (
                    "list.nix",
                    "\n\n{ foot.source = \"https://codeberg.org/dnkl/foot\"; }",
                ),
            ],
        )
        .unwrap();
        assert_eq!(locations(&collection), [("foot", "foot.nix:1".to_owned())]);
    }

    #[test]
    fn a_path_is_not_copied_into_the_store() {
        let collection = collect_files(
            "path",
            &[(
                "a.nix",
                "{ pins.a = { source = ./a; patches = [ ./b.patch ]; }; }",
            )],
        )
        .unwrap();
        let declaration = &collection.collected[0].declaration;
        assert!(
            !declaration
                .source
                .as_deref()
                .unwrap()
                .contains("/nix/store")
        );
        assert!(!declaration.patches.as_ref().unwrap()[0].contains("/nix/store"));
    }

    #[test]
    fn a_file_that_needs_its_arguments_is_unreadable() {
        let collection = collect_files(
            "unreadable",
            &[(
                "foot.nix",
                "{ lib, ... }: lib.mkIf true { pins.foot.source = \"x\"; }",
            )],
        )
        .unwrap();
        assert_eq!(collection.collected, []);
        assert_eq!(collection.unreadable_files, [Path::new("foot.nix")]);
    }

    #[test]
    fn every_broken_file_is_a_problem() {
        let problems = collect_files(
            "broken",
            &[
                ("a.nix", "{ pkgs, ... }: { pins.a.source = pkgs.foo; }"),
                ("b.nix", "{ pins.b.source = missing; }"),
                (
                    "c.nix",
                    "{ pins.c.source = \"https://codeberg.org/dnkl/foot\"; }",
                ),
            ],
        )
        .unwrap_err();
        assert_eq!(problems.len(), 2);
        assert_eq!(
            problems[0],
            Problem {
                headline: "a.nix".to_owned(),
                details: vec!["a pin uses the module argument `pkgs`".to_owned()],
            }
        );
        assert_eq!(problems[1].headline, "b.nix");
        assert_eq!(problems[1].details[0], "undefined variable 'missing'");
    }

    #[test]
    fn a_wrong_value_is_described_in_the_words_of_nix() {
        let wrong = |declaration| wrong_fields(&declaration).concat();
        assert_eq!(
            wrong(json!({ "patches": [{ "pr": 12 }] })),
            "`patches`: invalid type: set, expected a string"
        );
        assert_eq!(
            wrong(json!({ "groups": "terminal" })),
            "`groups`: invalid type: string \"terminal\", expected a list"
        );
        assert_eq!(
            wrong(json!({ "follows": "nixpkgs" })),
            "`follows`: invalid type: string \"nixpkgs\", expected a set"
        );
    }

    #[test]
    fn a_wrong_kind_of_value_is_a_problem_of_its_pin() {
        let mut collection = Collection::default();
        let mut problems = Vec::new();
        read_answer(
            Path::new("foot.nix"),
            r#"{
                "bar": { "line": 2, "declaration": "https://example.org" },
                "foot": { "line": 7, "declaration": { "source": "x", "frozen": "yes" } }
            }"#,
            &mut collection,
            &mut problems,
        );
        assert_eq!(collection, Collection::default());
        assert_eq!(
            problems,
            [
                Problem {
                    headline: "pin `bar` in foot.nix:2".to_owned(),
                    details: vec!["a pin has to be a set like `{ source = \"…\"; }`".to_owned()],
                },
                Problem {
                    headline: "pin `foot` in foot.nix:7".to_owned(),
                    details: vec![
                        "`frozen`: invalid type: string \"yes\", expected a boolean".to_owned()
                    ],
                },
            ]
        );
    }
}
