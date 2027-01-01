use std::collections::BTreeMap;

use crate::declaration::Declaration;
use crate::patch::Patch;
use crate::source_type::SourceType;

#[derive(Debug, PartialEq)]
pub(crate) struct Pin {
    pub(crate) name: String,
    pub(crate) groups: Vec<String>,
    pub(crate) source_type: SourceType,
    pub(crate) frozen: bool,
    pub(crate) patches: Vec<Patch>,
    pub(crate) flake_options: FlakeOptions,
}

impl Pin {
    pub(crate) fn check(name: &str, declaration: &Declaration) -> Result<Pin, Vec<String>> {
        let mut problems: Vec<String> = Vec::new();

        declaration.check_unknown_fields(&mut problems);
        declaration.check_field_combinations(&mut problems);

        let source_type = SourceType::check(declaration, &mut problems);
        let patches = declaration
            .patches
            .iter()
            .flatten()
            .filter_map(|text| Patch::check(text, &mut problems))
            .collect();

        match source_type {
            Some(source_type) if problems.is_empty() => Ok(Pin {
                name: name.to_owned(),
                groups: declaration.groups.clone().unwrap_or_default(),
                source_type,
                frozen: declaration.frozen.unwrap_or_default(),
                patches,
                flake_options: FlakeOptions {
                    flake: declaration.flake,
                    dir: declaration.dir.clone(),
                    follows: declaration.follows.clone().unwrap_or_default(),
                    exclude_follows: declaration.exclude_follows.clone().unwrap_or_default(),
                },
            }),
            _ => Err(problems),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct FlakeOptions {
    pub(crate) flake: Option<bool>,
    pub(crate) dir: Option<String>,
    pub(crate) follows: BTreeMap<String, String>,
    pub(crate) exclude_follows: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source_type::git::{Git, Pick};

    #[test]
    fn a_git_declaration_becomes_a_pin() {
        let declaration = serde_json::from_str(
            r#"{
                "source": "https://github.com/hyprwm/Hyprland",
                "branch": "main",
                "submodules": true,
                "groups": ["desktop"],
                "patches": ["https://github.com/hyprwm/Hyprland/pull/12.diff", "/home/me/fix.patch"],
                "follows": { "nixpkgs": "nixpkgs" }
            }"#,
        )
        .unwrap();

        assert_eq!(
            Pin::check("hyprland", &declaration),
            Ok(Pin {
                name: "hyprland".to_owned(),
                groups: vec!["desktop".to_owned()],
                source_type: SourceType::Git(Git {
                    source: "https://github.com/hyprwm/Hyprland".to_owned(),
                    pick: Pick::Branch("main".to_owned()),
                    submodules: true,
                }),
                frozen: false,
                patches: vec![
                    Patch::Url("https://github.com/hyprwm/Hyprland/pull/12.diff".to_owned()),
                    Patch::File("/home/me/fix.patch".into()),
                ],
                flake_options: FlakeOptions {
                    flake: None,
                    dir: None,
                    follows: BTreeMap::from([("nixpkgs".to_owned(), "nixpkgs".to_owned())]),
                    exclude_follows: vec![],
                },
            })
        );
    }

    #[test]
    fn a_missing_source_is_a_problem() {
        let declaration = serde_json::from_str("{}").unwrap();
        assert_eq!(
            Pin::check("foot", &declaration),
            Err(vec!["`source` is missing".to_owned()])
        );
    }

    #[test]
    fn every_problem_is_listed() {
        let declaration = serde_json::from_str(r#"{ "ref": "main" }"#).unwrap();
        assert_eq!(
            Pin::check("foot", &declaration),
            Err(vec![
                "unknown field `ref`, use `branch` or `tag`".to_owned(),
                "`source` is missing".to_owned(),
            ])
        );
    }

    #[test]
    fn every_unreadable_patch_is_a_problem() {
        let declaration = serde_json::from_str(
            r#"{
                "source": "https://github.com/hyprwm/Hyprland",
                "patches": ["fix.patch", "/home/me/fix.patch", "pull/12"]
            }"#,
        )
        .unwrap();
        assert_eq!(
            Pin::check("hyprland", &declaration),
            Err(vec![
                "`fix.patch` is not a patch, use a url or a path like `./fix.patch`".to_owned(),
                "`pull/12` is not a patch, use a url or a path like `./fix.patch`".to_owned(),
            ])
        );
    }

    #[test]
    fn a_path_in_quotes_is_a_problem() {
        let declaration =
            serde_json::from_str(r#"{ "source": "./foot", "patches": ["../fix.patch"] }"#).unwrap();
        assert_eq!(
            Pin::check("foot", &declaration),
            Err(vec![
                "`./foot` is text, write it as a path without quotes".to_owned(),
                "`../fix.patch` is text, write it as a path without quotes".to_owned(),
            ])
        );
    }

    #[test]
    fn prerelease_without_version_is_a_problem() {
        let declaration = serde_json::from_str(
            r#"{ "source": "https://github.com/hyprwm/Hyprland", "prerelease": true }"#,
        )
        .unwrap();
        assert_eq!(
            Pin::check("hyprland", &declaration),
            Err(vec!["`prerelease` needs `version`".to_owned()])
        );
    }

    #[test]
    fn fields_the_type_cannot_use_are_a_problem() {
        let problems = |declaration| {
            Pin::check("foot", &serde_json::from_str(declaration).unwrap()).unwrap_err()
        };
        assert_eq!(
            problems(r#"{ "source": "https://example.org/foot.tar.gz", "submodules": true }"#),
            vec!["`submodules` does not work with type `archive`"]
        );
        assert_eq!(
            problems(
                r#"{ "source": "/home/nimeses/foot", "patches": ["/home/nimeses/fix.patch"] }"#
            ),
            vec![
                "`patches` does not work with type `path`, set `type = \"git\"` if it is a git repo"
            ]
        );
        assert_eq!(
            problems(
                r#"{
                    "source": "https://example.org/foot.ini",
                    "type": "file",
                    "branch": "main",
                    "submodules": true
                }"#
            ),
            vec![
                "`branch` does not work with type `file`",
                "`submodules` does not work with type `file`",
            ]
        );
    }

    #[test]
    fn unknown_fields_are_a_problem() {
        let declaration = serde_json::from_str(
            r#"{
                "source": "https://github.com/hyprwm/Hyprland",
                "submodule": true
            }"#,
        )
        .unwrap();
        assert_eq!(
            Pin::check("hyprland", &declaration),
            Err(vec![
                "unknown field `submodule`, did you mean `submodules`?".to_owned()
            ])
        );
    }

    #[test]
    fn old_field_names_point_to_the_new_ones() {
        let declaration = serde_json::from_str(
            r#"{
                "source": "https://github.com/hyprwm/Hyprland",
                "channel": "nixos-unstable",
                "excludeFollow": [],
                "path": "./hyprland",
                "ref": "main",
                "release": "^1.2",
                "rev": "5c2a91f",
                "url": "https://github.com/hyprwm/Hyprland"
            }"#,
        )
        .unwrap();
        assert_eq!(
            Pin::check("hyprland", &declaration),
            Err(vec![
                "unknown field `channel`, use `source`".to_owned(),
                "unknown field `excludeFollow`, did you mean `excludeFollows`?".to_owned(),
                "unknown field `path`, use `source`".to_owned(),
                "unknown field `ref`, use `branch` or `tag`".to_owned(),
                "unknown field `release`, use `version`".to_owned(),
                "unknown field `rev`, use `commit`".to_owned(),
                "unknown field `url`, use `source`".to_owned(),
            ])
        );
    }
}
