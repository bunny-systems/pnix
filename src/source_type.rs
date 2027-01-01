pub(crate) mod archive;
pub(crate) mod file;
pub(crate) mod git;
pub(crate) mod path;

use crate::declaration::Declaration;
use crate::found::Found;
use archive::Archive;
use file::File;
use git::Git;
use path::Path;

#[derive(Debug, PartialEq)]
pub(crate) enum SourceType {
    Git(Git),
    Archive(Archive),
    File(File),
    Path(Path),
}

const KNOWN_TYPES: [TypeEntry; 4] = [
    entry::<Git>(),
    entry::<Archive>(),
    entry::<File>(),
    entry::<Path>(),
];

const FLAKE_URLS: [&str; 6] = [
    "github:",
    "gitlab:",
    "sourcehut:",
    "flake:",
    "git+",
    "tarball+",
];

trait KnownType {
    const NAME: &'static str;
    const FIELDS: &'static [&'static str];

    fn infer(source: &str) -> bool;

    fn check(
        source: &str,
        declaration: &Declaration,
        problems: &mut Vec<String>,
    ) -> Option<SourceType>;
}

struct TypeEntry {
    name: &'static str,
    fields: &'static [&'static str],
    infer: fn(&str) -> bool,
    check: fn(&str, &Declaration, &mut Vec<String>) -> Option<SourceType>,
}

const fn entry<T: KnownType>() -> TypeEntry {
    TypeEntry {
        name: T::NAME,
        fields: T::FIELDS,
        infer: T::infer,
        check: T::check,
    }
}

impl SourceType {
    pub(crate) fn check(
        declaration: &Declaration,
        problems: &mut Vec<String>,
    ) -> Option<SourceType> {
        let Some(source) = &declaration.source else {
            if !declaration.has_other_name_for_source() {
                problems.push("`source` is missing".to_owned());
            }
            return None;
        };
        if let Some(problem) = quoted_path(source) {
            problems.push(problem);
            return None;
        }

        let known_type = match &declaration.r#type {
            Some(name) => KNOWN_TYPES.iter().find(|known| known.name == name),
            None => KNOWN_TYPES
                .iter()
                .find(|known| (known.infer)(source))
                .or_else(|| infer_from_fields(declaration)),
        };

        match known_type {
            Some(known) => {
                check_fields(known, declaration, problems);
                (known.check)(source, declaration, problems)
            }
            None => {
                problems.push(unknown_type(declaration));
                None
            }
        }
    }

    pub(crate) fn look_up(&self) -> Result<Found, String> {
        match self {
            SourceType::Git(git) => git.look_up(),
            SourceType::Archive(archive) => archive.look_up(),
            SourceType::File(file) => file.look_up(),
            SourceType::Path(path) => path.look_up(),
        }
    }
}

fn check_fields(known: &TypeEntry, declaration: &Declaration, problems: &mut Vec<String>) {
    for field in declaration.declared_fields() {
        if !known.fields.contains(&field) {
            let is_repo = known.name == Path::NAME && Git::FIELDS.contains(&field);
            let hint = if is_repo {
                ", set `type = \"git\"` if it is a git repo"
            } else {
                ""
            };
            problems.push(format!(
                "`{field}` does not work with type `{}`{hint}",
                known.name
            ));
        }
    }
}

fn infer_from_fields(declaration: &Declaration) -> Option<&'static TypeEntry> {
    let possible_types: Vec<&TypeEntry> = KNOWN_TYPES
        .iter()
        .filter(|possible_type| {
            declaration
                .declared_fields()
                .iter()
                .all(|field| possible_type.fields.contains(field))
        })
        .collect();

    match possible_types[..] {
        [only] => Some(only),
        _ => None,
    }
}

fn unknown_type(declaration: &Declaration) -> String {
    let names = KNOWN_TYPES
        .map(|known| format!("`{}`", known.name))
        .join(", ");
    let is_flake_url = declaration
        .source
        .as_ref()
        .is_some_and(|source| starts_with_any(source, &FLAKE_URLS));
    match &declaration.r#type {
        None if is_flake_url => {
            "`source` is a url for flakes, use the normal one that starts with `https://`"
                .to_owned()
        }
        Some(name) => format!("`{name}` is not a type, use one of {names}"),
        None => format!("cannot tell what `source` is, set `type` to one of {names}"),
    }
}

pub(crate) fn is_web_url(source: &str) -> bool {
    source.starts_with("https://") || source.starts_with("http://")
}

// Also a `file://` url, which Nix can download.
fn is_url(source: &str) -> bool {
    source.contains("://")
}

pub(crate) fn is_local_path(source: &str) -> bool {
    source.starts_with('/')
}

// Nix makes every path absolute, so a relative one was written as text.
pub(crate) fn quoted_path(text: &str) -> Option<String> {
    starts_with_any(text, &["./", "../"])
        .then(|| format!("`{text}` is text, write it as a path without quotes"))
}

fn starts_with_any(source: &str, starts: &[&str]) -> bool {
    starts.iter().any(|start| source.starts_with(start))
}

fn ends_with_any(source: &str, endings: &[&str]) -> bool {
    endings.iter().any(|ending| source.ends_with(ending))
}

#[cfg(test)]
mod tests {
    use crate::found::Fetcher;
    use crate::test_server::TestServer;
    use std::path::PathBuf;

    use super::git::Pick;
    use super::*;

    fn source_type(declaration: &str) -> (Option<SourceType>, Vec<String>) {
        let declaration = serde_json::from_str(declaration).unwrap();
        let mut problems = Vec::new();
        let source_type = SourceType::check(&declaration, &mut problems);
        (source_type, problems)
    }

    #[test]
    fn git_allows_every_field() {
        let declaration: Declaration = serde_json::from_str(
            r#"{
                "branch": "main",
                "commit": "5c2a91f",
                "tag": "v1.2.3",
                "version": "^1.2",
                "prerelease": true,
                "frozen": true,
                "submodules": true,
                "flake": true,
                "dir": "nix",
                "follows": {},
                "excludeFollows": [],
                "patches": []
            }"#,
        )
        .unwrap();
        assert_eq!(declaration.unknown, Default::default());
        assert_eq!(declaration.declared_fields(), Git::FIELDS);
    }

    #[test]
    fn every_type_only_names_real_fields() {
        for known in KNOWN_TYPES {
            for field in known.fields {
                assert!(Git::FIELDS.contains(field), "{}: {field}", known.name);
            }
        }
    }

    #[test]
    fn the_type_is_inferred() {
        let archive = "https://example.org/niri.tar.gz";
        assert_eq!(
            source_type(&format!(r#"{{ "source": "{archive}" }}"#)),
            (
                Some(SourceType::Archive(Archive {
                    source: archive.to_owned(),
                    release: None,
                })),
                vec![]
            )
        );
        assert_eq!(
            source_type(r#"{ "source": "/home/nimeses/niri" }"#),
            (
                Some(SourceType::Path(Path {
                    source: PathBuf::from("/home/nimeses/niri"),
                })),
                vec![]
            )
        );
    }

    #[test]
    fn a_field_only_git_has_makes_it_git() {
        assert_eq!(
            source_type(r#"{ "source": "https://example.org/niri", "branch": "main" }"#),
            (
                Some(SourceType::Git(Git {
                    source: "https://example.org/niri".to_owned(),
                    pick: Pick::Branch("main".to_owned()),
                    submodules: false,
                })),
                vec![]
            )
        );
    }

    #[test]
    fn a_field_several_types_have_says_nothing() {
        let (source_type, problems) =
            source_type(r#"{ "source": "https://example.org/niri", "frozen": true }"#);
        assert_eq!(source_type, None);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].starts_with("cannot tell what `source` is"));
    }

    #[test]
    fn the_url_comes_before_the_fields() {
        let (_, problems) =
            source_type(r#"{ "source": "https://example.org/niri.tar.gz", "branch": "main" }"#);
        assert_eq!(
            problems,
            vec!["`branch` does not work with type `archive`".to_owned()]
        );
    }

    #[test]
    fn a_declared_type_wins_over_the_inferred_one() {
        let archive = "https://example.org/niri.tar.gz";
        assert_eq!(
            source_type(&format!(r#"{{ "source": "{archive}", "type": "file" }}"#)),
            (
                Some(SourceType::File(File {
                    source: archive.to_owned(),
                    release: None,
                })),
                vec![]
            )
        );
        assert_eq!(
            source_type(r#"{ "source": "/home/nimeses/niri", "type": "git" }"#),
            (
                Some(SourceType::Git(Git {
                    source: "/home/nimeses/niri".to_owned(),
                    pick: Pick::DefaultBranch,
                    submodules: false,
                })),
                vec![]
            )
        );
    }

    #[test]
    fn a_source_has_to_fit_its_type() {
        for (source, r#type, expected) in [
            ("https://example.org/a", Some("path"), "type `path` needs"),
            ("/foo/a.tar.gz", Some("archive"), "type `archive` needs"),
            ("/foo/a", Some("file"), "type `file` needs"),
            ("github:NixOS/nixpkgs", None, "`source` is a url for flakes"),
        ] {
            let declaration = Declaration {
                source: Some(source.to_owned()),
                r#type: r#type.map(str::to_owned),
                ..Declaration::default()
            };
            let mut problems = Vec::new();
            assert_eq!(SourceType::check(&declaration, &mut problems), None);
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert!(problems[0].starts_with(expected), "{problems:?}");
        }
    }

    #[test]
    fn an_unknown_type_is_a_problem() {
        assert_eq!(
            source_type(r#"{ "source": "https://example.org/niri", "type": "gti" }"#),
            (
                None,
                vec!["`gti` is not a type, use one of `git`, `archive`, `file`, `path`".to_owned()]
            )
        );
    }

    #[test]
    fn a_source_that_cannot_be_inferred_is_a_problem() {
        assert_eq!(
            source_type(r#"{ "source": "https://example.org/niri" }"#),
            (
                None,
                vec![
                    "cannot tell what `source` is, set `type` to one of `git`, `archive`, `file`, `path`"
                        .to_owned()
                ]
            )
        );
    }

    #[test]
    fn a_url_is_looked_up_by_following_its_redirects() {
        let server = TestServer::new(&[("/latest.zip", "/foot-1.zip")]);
        let source = server.url("/latest.zip");
        let url = server.url("/foot-1.zip");
        for (r#type, fetcher) in [
            ("archive", Fetcher::FetchTarball { url: url.clone() }),
            ("file", Fetcher::FetchUrl { url }),
        ] {
            let declaration = format!(r#"{{ "source": "{source}", "type": "{type}" }}"#);
            assert_eq!(look_up(&declaration), Ok(without_commit(fetcher)));
        }
    }

    #[test]
    fn a_path_has_to_exist() {
        let path = "/bin".into();
        assert_eq!(
            look_up(r#"{ "source": "/bin" }"#),
            Ok(without_commit(Fetcher::Path { path }))
        );
        assert_eq!(
            look_up(r#"{ "source": "/does/not/exist" }"#),
            Err("`/does/not/exist` does not exist".to_owned())
        );
    }

    fn look_up(declaration: &str) -> Result<Found, String> {
        source_type(declaration).0.unwrap().look_up()
    }

    fn without_commit(fetcher: Fetcher) -> Found {
        Found {
            fetcher,
            commit: None,
            version: None,
            newer_prerelease: None,
        }
    }
}
