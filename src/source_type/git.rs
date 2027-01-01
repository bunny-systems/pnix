use super::{KnownType, SourceType, ends_with_any, is_web_url, starts_with_any};
use crate::declaration::Declaration;
use crate::found::{Fetcher, Found};
use crate::hosts;
use crate::remote::{default_commit, list_refs, list_tags};
use crate::version::VersionPick;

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
    Version(VersionPick),
}

impl KnownType for Git {
    const NAME: &'static str = "git";
    const FIELDS: &'static [&'static str] = &[
        "branch",
        "commit",
        "tag",
        "version",
        "prerelease",
        "frozen",
        "submodules",
        "flake",
        "dir",
        "follows",
        "excludeFollows",
        "patches",
    ];

    fn infer(source: &str) -> bool {
        starts_with_any(source, &["ssh://", "git@"])
            || (is_web_url(source) && ends_with_any(source, &[".git"]))
            || hosts::is_repo(source)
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

impl Git {
    pub(crate) fn look_up(&self) -> Result<Found, String> {
        let (commit, version, newer_prerelease) = match &self.pick {
            Pick::Commit(commit) => (commit.clone(), None, None),
            Pick::DefaultBranch => (default_commit(&self.source)?, None, None),
            Pick::Branch(branch) => (self.find(&BRANCHES, branch)?, None, None),
            Pick::Tag(tag) => {
                let commit = self.find(&TAGS, tag)?;
                (commit, Some(without_v(tag).to_owned()), None)
            }
            Pick::Version(version_pick) => {
                let tags = list_tags(&self.source)?;
                let versions = tags.iter().map(|(tag, commit)| (without_v(tag), commit));
                let newest = version_pick.newest(versions)?;
                let commit = newest.commit.clone();
                (commit, Some(newest.version), newest.newer_prerelease)
            }
        };
        Ok(Found {
            fetcher: self.fetcher(&commit),
            commit: Some(commit),
            version,
            newer_prerelease,
        })
    }

    pub(crate) fn fetcher(&self, commit: &str) -> Fetcher {
        match hosts::archive_url(&self.source, commit) {
            Some(url) if !self.submodules => Fetcher::FetchTarball { url },
            _ => Fetcher::FetchGit {
                url: self.source.clone(),
                commit: commit.to_owned(),
                submodules: self.submodules,
            },
        }
    }

    fn find(&self, kind: &RefKind, name: &str) -> Result<String, String> {
        if let Some(commit) = self.find_ref(kind, name)? {
            return Ok(commit);
        }
        let other = if kind.field == BRANCHES.field {
            &TAGS
        } else {
            &BRANCHES
        };
        let hint = match self.find_ref(other, name)? {
            Some(_) => format!(", but a {0} with this name, use `{0}`", other.field),
            None => String::new(),
        };
        Err(format!("there is no {} `{name}`{hint}", kind.field))
    }

    fn find_ref(&self, kind: &RefKind, name: &str) -> Result<Option<String>, String> {
        let name = format!("{}{name}", kind.folder);
        let pattern = format!("{name}*");
        Ok(list_refs(&[kind.filter, "--", &self.source, &pattern])?.remove(&name))
    }
}

struct RefKind {
    field: &'static str,
    filter: &'static str,
    folder: &'static str,
}

const BRANCHES: RefKind = RefKind {
    field: "branch",
    filter: "--heads",
    folder: "refs/heads/",
};

const TAGS: RefKind = RefKind {
    field: "tag",
    filter: "--tags",
    folder: "refs/tags/",
};

fn without_v(tag: &str) -> &str {
    tag.strip_prefix('v')
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or(tag)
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
        (None, None, Some(tag), None) if tag.starts_with(['^', '~', '<', '>', '*']) => {
            problems.push(format!(
                "`{tag}` is a range, use `version` instead of `tag`"
            ));
            None
        }
        (None, None, Some(tag), None) => Some(Pick::Tag(tag.to_string())),
        (None, None, None, Some(range)) => {
            let prerelease = declaration.prerelease.unwrap_or_default();
            VersionPick::check(range, prerelease, problems).map(Pick::Version)
        }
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

pub(crate) fn is_full_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TestRepo;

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
    fn a_range_is_picked() {
        let version_pick = VersionPick::check("^1.2", true, &mut Vec::new()).unwrap();
        assert_eq!(
            pick(r#"{ "version": "^1.2", "prerelease": true }"#),
            (Some(Pick::Version(version_pick)), vec![])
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
    fn ssh_urls_are_git() {
        assert!(Git::infer("ssh://git@example.org/niri"));
        assert!(Git::infer("git@example.org:niri"));
    }

    #[test]
    fn repos_on_known_hosts_are_git() {
        assert!(Git::infer("https://github.com/NixOS/nixpkgs"));
        assert!(Git::infer("https://github.com/NixOS/nixpkgs/"));
        assert!(Git::infer("https://gitlab.com/gitlab-org/cli"));
        assert!(Git::infer("https://codeberg.org/dwl/dwl"));
        assert!(Git::infer("https://git.sr.ht/~sircmpwn/scdoc"));
    }

    #[test]
    fn urls_ending_in_git_are_git_on_any_host() {
        assert!(Git::infer("https://example.org/group/niri.git"));
        assert!(!Git::infer("/home/nimeses/niri.git"));
    }

    #[test]
    fn other_urls_are_not_git() {
        assert!(!Git::infer("https://github.com/NixOS/nixpkgs/pull/12.diff"));
        assert!(!Git::infer(
            "https://github.com/NixOS/nixpkgs/archive/refs/heads/master.tar.gz"
        ));
        assert!(!Git::infer("https://example.org/niri"));
        assert!(!Git::infer("/home/nimeses/niri"));
    }

    fn find_commit(repo: &TestRepo, pick: Pick) -> Result<(String, Option<String>), String> {
        Git {
            source: repo.url().to_owned(),
            pick,
            submodules: false,
        }
        .look_up()
        .map(|found| (found.commit.unwrap_or_default(), found.version))
    }

    #[test]
    fn every_pick_finds_its_commit() {
        let repo = TestRepo::new("picks");
        let first = repo.commit();
        repo.git(&["branch", "old"]);
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);
        repo.git(&["tag", "v1.0.1"]);
        let second = repo.commit();
        assert_ne!(first, second);

        repo.git(&["tag", "vanilla", "old"]);

        let range = |text| Pick::Version(VersionPick::check(text, false, &mut vec![]).unwrap());
        for (pick, commit, version) in [
            (Pick::DefaultBranch, &second, None),
            (Pick::Branch("main".to_owned()), &second, None),
            (Pick::Branch("old".to_owned()), &first, None),
            (Pick::Tag("v1.0".to_owned()), &first, Some("1.0")),
            (Pick::Tag("v1.0.1".to_owned()), &second, Some("1.0.1")),
            (Pick::Tag("vanilla".to_owned()), &first, Some("vanilla")),
            (Pick::Commit(first.clone()), &first, None),
            (range("^1"), &second, Some("1.0.1")),
            (range("<=1.0"), &first, Some("1.0")),
        ] {
            let label = format!("{pick:?}");
            assert_eq!(
                find_commit(&repo, pick),
                Ok((commit.clone(), version.map(str::to_owned))),
                "{label}"
            );
        }
        assert_eq!(
            find_commit(&repo, range("^2")),
            Err("no tag matches `^2`".to_owned())
        );
    }

    #[test]
    fn a_missing_branch_or_tag_is_named() {
        let repo = TestRepo::new("missing-picks");
        assert_eq!(
            find_commit(&repo, Pick::Branch("v1.0".to_owned())),
            Err("there is no branch `v1.0`, but a tag with this name, use `tag`".to_owned())
        );
        assert_eq!(
            find_commit(&repo, Pick::Tag("main".to_owned())),
            Err("there is no tag `main`, but a branch with this name, use `branch`".to_owned())
        );
        assert_eq!(
            find_commit(&repo, Pick::Tag("v1".to_owned())),
            Err("there is no tag `v1`".to_owned())
        );
    }

    #[test]
    fn only_a_known_host_without_submodules_has_an_archive() {
        let commit = "a1".repeat(20);
        let fetcher = |source: &str, submodules| {
            let pick = Pick::Commit(commit.clone());
            let source = source.to_owned();
            let git = Git {
                source,
                pick,
                submodules,
            };
            git.look_up().unwrap().fetcher
        };
        let cloned = |url: &str, submodules| Fetcher::FetchGit {
            url: url.to_owned(),
            commit: commit.clone(),
            submodules,
        };

        let foot = "https://codeberg.org/dnkl/foot";
        let own_server = "https://git.example.org/me/project";
        assert_eq!(
            fetcher(foot, false),
            Fetcher::FetchTarball {
                url: format!("{foot}/archive/{commit}.tar.gz")
            }
        );
        assert_eq!(fetcher(foot, true), cloned(foot, true));
        assert_eq!(fetcher(own_server, false), cloned(own_server, false));
    }

    #[test]
    fn looking_up_a_version_finds_everything_the_lock_needs() {
        let repo = TestRepo::new("look-up");
        let commit = repo.commit();
        let git = Git {
            source: repo.url().to_owned(),
            pick: Pick::Version(VersionPick::check("^1", false, &mut vec![]).unwrap()),
            submodules: false,
        };
        assert_eq!(
            git.look_up(),
            Ok(Found {
                fetcher: Fetcher::FetchGit {
                    url: repo.url().to_owned(),
                    commit: commit.clone(),
                    submodules: false,
                },
                commit: Some(commit),
                version: Some("1.0".to_owned()),
                newer_prerelease: None,
            })
        );
    }

    #[test]
    fn a_tag_is_not_a_range() {
        let declaration = Declaration {
            tag: Some("^1.2".to_owned()),
            ..Declaration::default()
        };
        let mut problems = Vec::new();
        assert_eq!(check_pick(&declaration, &mut problems), None);
        assert_eq!(
            problems,
            ["`^1.2` is a range, use `version` instead of `tag`"]
        );
    }
}
