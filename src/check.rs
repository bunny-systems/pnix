use crate::declaration::Declaration;
use crate::git::is_full_commit;
use crate::pin::{FlakeOptions, Git, Pick, Pin, SourceType};

fn check_pin(name: &str, declaration: &Declaration) -> Result<Pin, Vec<String>> {
    let mut problems: Vec<String> = Vec::new();

    check_unknown_fields(declaration, &mut problems);

    let source_type = check_source_type(declaration, &mut problems);

    match source_type {
        Some(source_type) if problems.is_empty() => Ok(Pin {
            name: name.to_owned(),
            groups: declaration.groups.clone().unwrap_or_default(),
            source_type,
            frozen: declaration.frozen.unwrap_or_default(),
            patches: match &declaration.patches {
                None => Vec::new(),
                Some(_) => todo!("check patches"),
            },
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

fn check_unknown_fields(declaration: &Declaration, problems: &mut Vec<String>) {
    for field in declaration.unknown.keys() {
        match field.as_str() {
            "ref" => problems.push("unknown field `ref`, use `branch` or `tag`".to_owned()),
            "rev" => problems.push("unknown field `rev`, use `commit`".to_owned()),
            "release" => problems.push("unknown field `release`, use `version`".to_owned()),
            "url" => problems.push("unknown field `url`, use `source`".to_owned()),
            "path" => problems.push("unknown field `path`, use `source`".to_owned()),
            "channel" => problems.push("unknown field `channel`, use `source`".to_owned()),
            "excludeFollow" => problems
                .push("unknown field `excludeFollow`, did you mean `excludeFollows`?".to_owned()),
            _ => problems.push(format!("unknown field `{field}`")),
        }
    }
}

fn check_source_type(declaration: &Declaration, problems: &mut Vec<String>) -> Option<SourceType> {
    let pick = check_pick(declaration, problems);
    let Some(source) = &declaration.source else {
        problems.push("`source` is missing".to_owned());
        return None;
    };

    match declaration.r#type.as_deref() {
        None | Some("git") => Some(SourceType::Git(Git {
            source: source.to_string(),
            pick: pick?,
            submodules: declaration.submodules.unwrap_or_default(),
        })),
        Some(_) => todo!("other types"),
    }
}

fn check_pick(declaration: &Declaration, problems: &mut Vec<String>) -> Option<Pick> {
    match (
        &declaration.branch,
        &declaration.commit,
        &declaration.tag,
        &declaration.version,
    ) {
        (None, None, None, None) => Some(Pick::DefaultBranch),
        (Some(branch), None, None, None) => Some(Pick::Branch(branch.to_string())),
        (None, Some(commit), None, None) => check_commit(commit, problems),
        (None, None, Some(tag), None) => Some(Pick::Tag(tag.to_string())),
        (None, None, None, Some(_)) => todo!("needs `Range`"),
        _ => {
            problems.push("use only one of `branch`, `commit`, `tag` and `version`".to_owned());
            None
        }
    }
}

fn check_commit(commit: &str, problems: &mut Vec<String>) -> Option<Pick> {
    if is_full_commit(commit) {
        Some(Pick::Commit(commit.to_string()))
    } else {
        problems.push(format!(
            "`{commit}` is not a full commit, use all 40 characters"
        ));
        None
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn pick(declaration: &str) -> (Option<Pick>, Vec<String>) {
        let declaration = serde_json::from_str(declaration).unwrap();
        let mut problems = Vec::new();
        let pick = check_pick(&declaration, &mut problems);
        (pick, problems)
    }

    #[test]
    fn nothing_declared_picks_the_default_branch() {
        assert_eq!(pick("{}"), (Some(Pick::DefaultBranch), vec![]));
    }

    #[test]
    fn one_field_is_picked() {
        let commit = "5c2a91f0c3b1d4e5f60718293a4b5c6d7e8f9012";
        assert_eq!(
            pick(r#"{ "branch": "main" }"#),
            (Some(Pick::Branch("main".to_owned())), vec![])
        );
        assert_eq!(
            pick(&format!(r#"{{ "commit": "{commit}" }}"#)),
            (Some(Pick::Commit(commit.to_owned())), vec![])
        );
        assert_eq!(
            pick(r#"{ "tag": "v1.2.3" }"#),
            (Some(Pick::Tag("v1.2.3".to_owned())), vec![])
        );
    }

    #[test]
    fn a_short_commit_is_a_problem() {
        assert_eq!(
            pick(r#"{ "commit": "5c2a91f" }"#),
            (
                None,
                vec!["`5c2a91f` is not a full commit, use all 40 characters".to_owned()]
            )
        );
    }

    #[test]
    fn several_fields_are_a_problem() {
        assert_eq!(
            pick(r#"{ "branch": "main", "tag": "v1.2.3" }"#),
            (
                None,
                vec!["use only one of `branch`, `commit`, `tag` and `version`".to_owned()]
            )
        );
        assert_eq!(
            pick(r#"{ "tag": "v1.2.3", "version": "^1.2" }"#),
            (
                None,
                vec!["use only one of `branch`, `commit`, `tag` and `version`".to_owned()]
            )
        );
    }

    #[test]
    fn a_git_declaration_becomes_a_pin() {
        let declaration = serde_json::from_str(
            r#"{
                "source": "https://github.com/hyprwm/Hyprland",
                "branch": "main",
                "submodules": true,
                "groups": ["desktop"],
                "follows": { "nixpkgs": "nixpkgs" }
            }"#,
        )
        .unwrap();

        assert_eq!(
            check_pin("hyprland", &declaration),
            Ok(Pin {
                name: "hyprland".to_owned(),
                groups: vec!["desktop".to_owned()],
                source_type: SourceType::Git(Git {
                    source: "https://github.com/hyprwm/Hyprland".to_owned(),
                    pick: Pick::Branch("main".to_owned()),
                    submodules: true,
                }),
                frozen: false,
                patches: vec![],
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
            check_pin("foot", &declaration),
            Err(vec!["`source` is missing".to_owned()])
        );
    }

    #[test]
    fn every_problem_is_listed() {
        let declaration = serde_json::from_str(r#"{ "branch": "main", "tag": "v1.2.3" }"#).unwrap();
        assert_eq!(
            check_pin("foot", &declaration),
            Err(vec![
                "use only one of `branch`, `commit`, `tag` and `version`".to_owned(),
                "`source` is missing".to_owned(),
            ])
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
            check_pin("hyprland", &declaration),
            Err(vec!["unknown field `submodule`".to_owned()])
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
            check_pin("hyprland", &declaration),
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
