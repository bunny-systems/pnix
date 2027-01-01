use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::download::{Downloaded, download};
use crate::found::Fetcher;
use crate::lock::path_in;
use crate::nix::hash_file;
use crate::pull_request::PullRequest;
use crate::source_type::git::is_full_commit;
use crate::source_type::{is_local_path, is_web_url, quoted_path};

#[derive(Debug, PartialEq)]
pub(crate) enum Patch {
    Url(String),
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum LockedPatch {
    Url {
        url: String,
        hash: String,
        #[serde(default, skip_serializing_if = "is_false")]
        merged: bool,
    },
    File {
        path: String,
        hash: String,
        #[serde(default, skip_serializing_if = "is_false")]
        merged: bool,
    },
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_false(value: &bool) -> bool {
    !value
}

impl LockedPatch {
    pub(crate) fn name(&self) -> &str {
        match self {
            LockedPatch::Url { url, .. } => url,
            LockedPatch::File { path, .. } => path,
        }
    }

    pub(crate) fn is_merged(&self) -> bool {
        match self {
            LockedPatch::Url { merged, .. } | LockedPatch::File { merged, .. } => *merged,
        }
    }

    pub(crate) fn with_merged(mut self, is_merged: bool) -> LockedPatch {
        match &mut self {
            LockedPatch::Url { merged, .. } | LockedPatch::File { merged, .. } => {
                *merged = is_merged;
            }
        }
        self
    }

    // Whether a patch is merged depends on the source, not on the patch.
    pub(crate) fn is_same(&self, other: &LockedPatch) -> bool {
        self.clone().with_merged(false) == other.clone().with_merged(false)
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct ReadyPatch {
    pub(crate) locked: LockedPatch,
    pub(crate) file: PathBuf,
    pub(crate) not_fixed: Option<String>,
}

impl Patch {
    pub(crate) fn lock(&self, old: &[LockedPatch], project: &Path) -> Result<ReadyPatch, String> {
        match self {
            Patch::Url(url) => {
                let Downloaded { path, hash, .. } =
                    download(&Fetcher::FetchUrl { url: url.clone() })?
                        .ok_or_else(|| format!("patch `{url}` was not downloaded"))?;
                check_diff(url, &path)?;
                let (url, not_fixed) = match fixed_url(url, &hash, old) {
                    Ok(fixed) => (fixed.unwrap_or_else(|| url.clone()), None),
                    Err(error) => (url.clone(), Some(error)),
                };
                Ok(ReadyPatch {
                    locked: LockedPatch::Url {
                        url,
                        hash,
                        merged: false,
                    },
                    file: path,
                    not_fixed,
                })
            }
            Patch::File(file) => {
                let path = path_in(project, &file.to_string_lossy());
                let hash = hash_file(file)
                    .map_err(|error| format!("could not read patch `{path}`: {error}"))?;
                check_diff(&path, file)?;
                Ok(ReadyPatch {
                    locked: LockedPatch::File {
                        path,
                        hash,
                        merged: false,
                    },
                    file: file.clone(),
                    not_fixed: None,
                })
            }
        }
    }

    // A url between fixed commits always has the same content.
    pub(crate) fn cannot_change(&self, old: &[LockedPatch]) -> Option<LockedPatch> {
        let Patch::Url(declared) = self else {
            return None;
        };
        let page = declared
            .strip_suffix(".diff")
            .or_else(|| declared.strip_suffix(".patch"))?;
        let (_, commits) = page.rsplit_once('/')?;
        let is_same =
            |patch: &&LockedPatch| matches!(patch, LockedPatch::Url { url, .. } if url == declared);
        old.iter()
            .find(is_same)
            .filter(|_| commits.split("...").all(is_full_commit))
            .map(|patch| patch.clone().with_merged(false))
    }

    pub(crate) fn check(text: &str, problems: &mut Vec<String>) -> Option<Patch> {
        if is_local_path(text) {
            Some(Patch::File(PathBuf::from(text)))
        } else if is_web_url(text) {
            Some(Patch::Url(text.to_string()))
        } else if let Some(problem) = quoted_path(text) {
            problems.push(problem);
            None
        } else {
            problems.push(format!(
                "`{text}` is not a patch, use a url or a path like `./fix.patch`"
            ));
            None
        }
    }
}

fn fixed_url(url: &str, hash: &str, old: &[LockedPatch]) -> Result<Option<String>, String> {
    let Some(pull_request) = PullRequest::parse(url) else {
        return Ok(None);
    };
    let already_fixed = old.iter().find_map(|patch| match patch {
        LockedPatch::Url { url, hash: old, .. }
            if old == hash && pull_request.is_fixed_url(url) =>
        {
            Some(url.clone())
        }
        LockedPatch::Url { .. } | LockedPatch::File { .. } => None,
    });
    match already_fixed {
        Some(url) => Ok(Some(url)),
        None => pull_request.fixed_url(hash),
    }
}

fn check_diff(name: &str, file: &Path) -> Result<(), String> {
    let content =
        fs::read(file).map_err(|error| format!("could not read patch `{name}`: {error}"))?;
    let content = String::from_utf8_lossy(&content);

    if content.trim().is_empty() {
        Err(format!("patch `{name}` is empty"))
    } else if is_diff(&content) {
        Ok(())
    } else {
        Err(format!("patch `{name}` is not a diff"))
    }
}

fn is_diff(content: &str) -> bool {
    let next_lines = content.lines().skip(1);
    content.lines().zip(next_lines).any(|(line, next)| {
        line.starts_with("diff --git ") || line.starts_with("--- ") && next.starts_with("+++ ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TestRepo;

    const DIFF: &str = "--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-one\n+two\n";
    const DIFF_HASH: &str = "sha256-7/hZ+DCGsMImpBrSpJcKgpScdQGAuyUcl7ilveXz9C4=";

    #[test]
    fn a_patch_is_locked_with_its_hash() {
        let repo = TestRepo::new("patch");
        let project = Path::new(repo.url());
        let locked = |patch: &Patch| patch.lock(&[], project).map(|ready| ready.locked);
        let file = project.join("my fix.patch");
        fs::write(&file, DIFF).unwrap();
        fs::write(project.join("12.diff"), DIFF).unwrap();
        let url = format!("file://{}/12.diff", repo.url());

        assert_eq!(
            locked(&Patch::File(file)),
            Ok(LockedPatch::File {
                path: "./my fix.patch".to_owned(),
                hash: "sha256:eff859f83086b0c226a41ad2a4970a82949c750180bb251c97b8a5bde5f3f42e"
                    .to_owned(),
                merged: false,
            })
        );
        assert_eq!(
            locked(&Patch::Url(url.clone())),
            Ok(LockedPatch::Url {
                url,
                hash: DIFF_HASH.to_owned(),
                merged: false,
            })
        );
    }

    #[test]
    fn only_a_url_with_full_commits_cannot_change() {
        let commit = "fb9a580a5b6d3ab7cb2d8a5d9a3b1e1e3ce5f0aa";
        let cannot_change = |url: &str, locked: &str| {
            let old = LockedPatch::Url {
                url: locked.to_owned(),
                hash: DIFF_HASH.to_owned(),
                merged: true,
            };
            let same = Patch::Url(url.to_owned()).cannot_change(&[old]);
            assert!(!same.as_ref().is_some_and(LockedPatch::is_merged));
            same.is_some()
        };
        for (end, expected) in [
            (format!("commit/{commit}.patch"), true),
            (format!("compare/{commit}...{commit}.diff"), true),
            (format!("compare/main...{commit}.diff"), false),
            ("commit/fb9a580.patch".to_owned(), false),
            ("pull/12.diff".to_owned(), false),
        ] {
            let url = format!("https://github.com/foo/bar/{end}");
            assert_eq!(cannot_change(&url, &url), expected, "{url}");
            assert!(!cannot_change(&url, "https://example.org/other.diff"));
        }
    }

    #[test]
    fn a_patch_without_a_diff_is_an_error() {
        let repo = TestRepo::new("patch-content");
        let project = Path::new(repo.url());
        let locked = |patch: &Patch| patch.lock(&[], project).map(|ready| ready.locked);
        let file = project.join("fix.patch");
        for (content, error) in [
            ("", "patch `./fix.patch` is empty"),
            ("\n", "patch `./fix.patch` is empty"),
            (
                "<!DOCTYPE html>\n<html></html>\n",
                "patch `./fix.patch` is not a diff",
            ),
        ] {
            fs::write(&file, content).unwrap();
            assert_eq!(locked(&Patch::File(file.clone())), Err(error.to_owned()));
        }
        let missing = Patch::File(project.join("nope.patch")).lock(&[], project);
        assert!(missing.unwrap_err().contains("`./nope.patch`"));
    }

    #[test]
    fn every_kind_of_diff_is_recognised() {
        for diff in [
            DIFF,
            "From 1a2b Mon Sep 17 00:00:00 2001\nSubject: fix\n---\n foot | 2 +-\n\n--- a/foot\n+++ b/foot\n",
            "diff --git a/foot b/foot\nold mode 100644\nnew mode 100755\n",
        ] {
            assert!(is_diff(diff), "{diff}");
        }
        assert!(!is_diff("--- a title\ntext\n"));
    }

    #[test]
    fn a_locked_patch_is_either_a_url_or_a_path() {
        for text in [
            r#"{"url":"https://example.org/12.diff","hash":"sha256-abc"}"#,
            r#"{"path":"./fix.patch","hash":"sha256-abc"}"#,
            r#"{"path":"./fix.patch","hash":"sha256-abc","merged":true}"#,
        ] {
            let patch: LockedPatch = serde_json::from_str(text).unwrap();
            assert_eq!(serde_json::to_string(&patch).unwrap(), text);
        }
    }
}
