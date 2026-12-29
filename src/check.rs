use crate::declaration::Declaration;
use crate::pin::Pick;

fn check_pick(declaration: &Declaration, problems: &mut Vec<String>) -> Option<Pick> {
    match (
        &declaration.branch,
        &declaration.commit,
        &declaration.tag,
        &declaration.version,
    ) {
        (None, None, None, None) => Some(Pick::DefaultBranch),
        (Some(branch), None, None, None) => Some(Pick::Branch(branch.to_string())),
        (None, Some(commit), None, None) => Some(Pick::Commit(commit.to_string())),
        (None, None, Some(tag), None) => Some(Pick::Tag(tag.to_string())),
        (None, None, None, Some(_)) => todo!("needs `Range`"),
        _ => {
            problems.push("use only one of `branch`, `commit`, `tag` and `version`".to_owned());
            None
        }
    }
}

#[cfg(test)]
mod tests {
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
}
