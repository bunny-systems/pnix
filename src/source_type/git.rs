use super::{KnownType, SourceType};
use crate::declaration::Declaration;

#[derive(Debug, PartialEq)]
pub(crate) struct Git {
    pub(crate) source: String,
    pub(crate) pick: Pick,
    pub(crate) submodules: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Pick {
    DefaultBranch,
    Branch(String),
    Commit(String),
    Tag(String),
}

impl KnownType for Git {
    const NAME: &'static str = "git";

    fn infer(source: &str) -> bool {
        source.starts_with("ssh://") || source.starts_with("git@") || is_github_repo(source)
    }

    fn check(
        source: &str,
        declaration: &Declaration,
        problems: &mut Vec<String>,
    ) -> Option<SourceType> {
        Some(SourceType::Git(Git {
            source: source.to_owned(),
            pick: check_pick(declaration, problems)?,
            submodules: declaration.submodules.unwrap_or_default(),
        }))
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

fn is_full_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_github_repo(source: &str) -> bool {
    source
        .strip_prefix("https://github.com/")
        .is_some_and(|repo| repo.trim_end_matches('/').split('/').count() == 2)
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
    fn full_commits_have_40_or_64_hex_digits() {
        assert!(is_full_commit(&"a1".repeat(20)));
        assert!(is_full_commit(&"a1".repeat(32)));
    }

    #[test]
    fn anything_else_is_not_a_full_commit() {
        assert!(!is_full_commit(""));
        assert!(!is_full_commit("5c2a91f"));
        assert!(!is_full_commit(&"a".repeat(41)));
        assert!(!is_full_commit(&"g".repeat(40)));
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
    fn ssh_urls_and_github_repos_are_git() {
        assert!(Git::infer("ssh://git@example.org/niri"));
        assert!(Git::infer("git@example.org:niri"));
        assert!(Git::infer("https://github.com/NixOS/nixpkgs"));
        assert!(Git::infer("https://github.com/NixOS/nixpkgs/"));
    }

    #[test]
    fn other_urls_are_not_git() {
        assert!(!Git::infer("https://github.com/NixOS/nixpkgs/pull/12.diff"));
        assert!(!Git::infer("https://example.org/niri"));
        assert!(!Git::infer("/home/nimeses/niri"));
    }
}
