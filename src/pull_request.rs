use std::fs;
use std::path::Path;

use crate::download::download;
use crate::found::Fetcher;
use crate::remote::parent_commit;

const MOST_VERSIONS: u32 = 100;

struct Form {
    pull_request: &'static str,
    compare: &'static str,
    before_ending: &'static str,
}

const FORMS: [Form; 3] = [
    Form {
        pull_request: "/pull/",
        compare: "/compare/",
        before_ending: ".",
    },
    Form {
        pull_request: "/pulls/",
        compare: "/compare/",
        before_ending: ".",
    },
    Form {
        pull_request: "/-/merge_requests/",
        compare: "/-/compare/",
        before_ending: "?format=",
    },
];

pub(crate) enum PullRequest<'a> {
    Commits(Commits<'a>),
    Versions(Versions<'a>),
}

impl PullRequest<'_> {
    pub(crate) fn parse(url: &str) -> Option<PullRequest<'_>> {
        Commits::parse(url)
            .map(PullRequest::Commits)
            .or_else(|| Versions::parse(url).map(PullRequest::Versions))
    }

    pub(crate) fn is_fixed_url(&self, url: &str) -> bool {
        match self {
            PullRequest::Commits(commits) => commits.is_fixed_url(url),
            PullRequest::Versions(versions) => versions.is_fixed_url(url),
        }
    }

    pub(crate) fn fixed_url(&self, hash: &str) -> Result<Option<String>, String> {
        match self {
            PullRequest::Commits(commits) => commits.fixed_url(hash),
            PullRequest::Versions(versions) => versions.fixed_url(hash),
        }
    }
}

pub(crate) struct Commits<'a> {
    form: &'static Form,
    repo: &'a str,
    page: &'a str,
    ending: &'a str,
}

impl Commits<'_> {
    fn parse(url: &str) -> Option<Commits<'_>> {
        let (page, ending) = url
            .rsplit_once('.')
            .filter(|(_, ending)| matches!(*ending, "diff" | "patch"))?;
        FORMS.iter().find_map(|form| {
            let (repo, number) = page.split_once(form.pull_request)?;
            is_number(number).then_some(Commits {
                form,
                repo,
                page,
                ending,
            })
        })
    }

    fn is_fixed_url(&self, url: &str) -> bool {
        url.strip_prefix(self.repo)
            .is_some_and(|rest| rest.starts_with(self.form.compare))
    }

    fn fixed_url(&self, hash: &str) -> Result<Option<String>, String> {
        let url = format!("{}.patch", self.page);
        let Some(commits) = download(&Fetcher::FetchUrl { url })? else {
            return Ok(None);
        };
        let Some((first, last)) = first_and_last_commit(&commits.path)? else {
            return Ok(None);
        };

        let url = self.compare_url(&parent_commit(self.repo, &first)?, &last);
        let fixed = download(&Fetcher::FetchUrl { url: url.clone() })?;
        Ok(fixed.filter(|fixed| fixed.hash == hash).map(|_| url))
    }

    fn compare_url(&self, from: &str, to: &str) -> String {
        let Form {
            compare,
            before_ending,
            ..
        } = self.form;
        let Commits { repo, ending, .. } = self;
        format!("{repo}{compare}{from}...{to}{before_ending}{ending}")
    }
}

// Tangled keeps every version of a pull request.
pub(crate) struct Versions<'a> {
    page: &'a str,
}

impl Versions<'_> {
    fn parse(url: &str) -> Option<Versions<'_>> {
        let page = url.strip_suffix("/latest.patch")?;
        let (_, number) = page.rsplit_once("/pulls/")?;
        is_number(number).then_some(Versions { page })
    }

    fn is_fixed_url(&self, url: &str) -> bool {
        url.strip_prefix(self.page)
            .and_then(|rest| rest.strip_prefix('/')?.strip_suffix(".patch"))
            .is_some_and(is_number)
    }

    fn fixed_url(&self, hash: &str) -> Result<Option<String>, String> {
        for version in 0..MOST_VERSIONS {
            let url = format!("{}/{version}.patch", self.page);
            let patch = download(&Fetcher::FetchUrl { url: url.clone() })?;
            if patch.is_some_and(|patch| patch.hash == hash) {
                return Ok(Some(url));
            }
        }
        Ok(None)
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn first_and_last_commit(file: &Path) -> Result<Option<(String, String)>, String> {
    let content =
        fs::read(file).map_err(|error| format!("could not read `{}`: {error}", file.display()))?;
    let content = String::from_utf8_lossy(&content);
    let mut commits = content.lines().filter_map(|line| {
        line.strip_prefix("From ")?
            .strip_suffix(" Mon Sep 17 00:00:00 2001")
    });
    let Some(first) = commits.next() else {
        return Ok(None);
    };
    let last = commits.next_back().unwrap_or(first);
    Ok(Some((first.to_owned(), last.to_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch::{LockedPatch, Patch, ReadyPatch};
    use crate::test_repo::TestRepo;

    #[test]
    fn a_pull_request_has_a_url_between_two_commits() {
        for (url, fixed) in [
            (
                "https://github.com/a/b/pull/12.diff",
                "https://github.com/a/b/compare/1a...2b.diff",
            ),
            (
                "https://github.com/a/b/pull/12.patch",
                "https://github.com/a/b/compare/1a...2b.patch",
            ),
            (
                "https://git.example.org/a/b/pulls/12.diff",
                "https://git.example.org/a/b/compare/1a...2b.diff",
            ),
            (
                "https://gitlab.com/a/b/c/-/merge_requests/12.diff",
                "https://gitlab.com/a/b/c/-/compare/1a...2b?format=diff",
            ),
        ] {
            let pull_request = Commits::parse(url).unwrap();
            assert_eq!(pull_request.compare_url("1a", "2b"), fixed);
            assert!(pull_request.is_fixed_url(fixed));
            assert!(!pull_request.is_fixed_url(url));
        }
    }

    #[test]
    fn other_patches_are_not_pull_requests() {
        for url in [
            "https://github.com/a/b/commit/1a2b.diff",
            "https://github.com/a/b/compare/main...fix.diff",
            "https://github.com/a/b/pull/12",
            "https://github.com/a/b/pull/12/commits/1a2b.diff",
            "https://github.com/a/b/pull/.diff",
            "https://tangled.org/a/b/pulls/12/0.patch",
        ] {
            assert!(PullRequest::parse(url).is_none(), "{url}");
        }
    }

    struct Forge {
        repo: TestRepo,
    }

    impl Forge {
        fn new(test: &str) -> Forge {
            let forge = Forge {
                repo: TestRepo::new(test),
            };
            fs::create_dir_all(forge.path("pull")).unwrap();
            fs::create_dir_all(forge.path("compare")).unwrap();
            forge.push("one");
            forge
        }

        fn path(&self, file: &str) -> String {
            format!("{}/{file}", self.repo.url())
        }

        fn push(&self, content: &str) {
            fs::write(self.path("foot"), format!("{content}\n")).unwrap();
            self.repo.git(&["add", "foot"]);
            self.repo.git(&["commit", "--quiet", "--message=change"]);
        }

        fn publish(&self, base: &str) -> String {
            let diff = self.repo.git(&["diff", base, "HEAD"]);
            let range = format!("{base}..HEAD");
            let commits = self.repo.git(&["format-patch", "--stdout", &range]);
            let name = format!("{base}...{}.diff", self.repo.commit());
            fs::write(self.path("pull/12.diff"), &diff).unwrap();
            fs::write(self.path("pull/12.patch"), commits).unwrap();
            fs::write(self.path(&format!("compare/{name}")), diff).unwrap();
            format!("file://{}", self.path(&format!("compare/{name}")))
        }

        fn ready(&self, old: &[LockedPatch]) -> ReadyPatch {
            let url = format!("file://{}", self.path("pull/12.diff"));
            Patch::Url(url).lock(old, Path::new("/project")).unwrap()
        }

        fn lock(&self, old: &[LockedPatch]) -> LockedPatch {
            self.ready(old).locked
        }
    }

    #[test]
    fn a_pull_request_is_locked_to_its_commits() {
        let forge = Forge::new("pull-request");
        let base = forge.repo.commit();
        forge.push("two");
        let one_commit = forge.publish(&base);
        let first = forge.lock(&[]);
        assert_eq!(first.name(), one_commit);

        fs::remove_file(forge.path("pull/12.patch")).unwrap();
        let unchanged = forge.lock(std::slice::from_ref(&first));
        assert_eq!(unchanged, first);

        forge.push("three");
        let two_commits = forge.publish(&base);
        assert_eq!(forge.lock(&[first]).name(), two_commits);
    }

    #[test]
    fn a_pull_request_with_another_diff_keeps_its_url() {
        let forge = Forge::new("pull-request-different");
        let base = forge.repo.commit();
        forge.push("two");
        let fixed = forge.publish(&base);
        let pull_request = format!("file://{}", forge.path("pull/12.diff"));

        let other = "--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-one\n+other\n";
        fs::write(fixed.trim_start_matches("file://"), other).unwrap();
        let different = forge.ready(&[]);
        assert_eq!(different.locked.name(), pull_request);
        assert_eq!(different.not_fixed, None);
    }

    #[test]
    fn a_pull_request_without_a_reachable_fixed_url_says_why() {
        let forge = Forge::new("pull-request-unreachable");
        let base = forge.repo.commit();
        forge.push("two");
        let fixed = forge.publish(&base);
        fs::remove_file(fixed.trim_start_matches("file://")).unwrap();

        let unreachable = forge.ready(&[]);
        let pull_request = format!("file://{}", forge.path("pull/12.diff"));
        assert_eq!(unreachable.locked.name(), pull_request);
        assert!(unreachable.not_fixed.unwrap().contains("compare/"));
    }

    #[test]
    fn a_pull_request_with_versions_is_locked_to_one_of_them() {
        let forge = Forge::new("pull-request-versions");
        fs::create_dir_all(forge.path("pulls/12")).unwrap();
        let publish = |file: &str, line: &str| {
            let diff = format!("--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-one\n+{line}\n");
            fs::write(forge.path(&format!("pulls/12/{file}.patch")), diff).unwrap();
        };
        let url = |file: &str| format!("file://{}", forge.path(&format!("pulls/12/{file}.patch")));
        let lock = |old: &[LockedPatch]| {
            Patch::Url(url("latest"))
                .lock(old, Path::new("/project"))
                .unwrap()
                .locked
        };

        publish("0", "two");
        publish("1", "three");
        publish("latest", "three");
        let locked = lock(&[]);
        assert_eq!(locked.name(), url("1"));

        fs::remove_file(forge.path("pulls/12/0.patch")).unwrap();
        assert_eq!(lock(std::slice::from_ref(&locked)), locked);

        publish("latest", "unknown");
        assert_eq!(lock(&[locked]).name(), url("latest"));
    }
}
