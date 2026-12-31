use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{self, Command};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs};

pub(crate) fn list_refs(arguments: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let output = git(Command::new("git").arg("ls-remote").args(arguments))?;
    Ok(parse_refs(&output))
}

// `git ls-remote` would download every ref just to find `HEAD`, 15 s for nixpkgs.
pub(crate) fn default_commit(url: &str) -> Result<String, String> {
    let repo = EmptyRepo::new()?;
    git(repo.command().args([
        "fetch",
        "--quiet",
        "--no-tags",
        "--depth=1",
        "--filter=tree:0",
        "--",
        url,
        "HEAD",
    ]))?;
    let commit = git(repo.command().args(["rev-parse", "FETCH_HEAD"]))?;
    Ok(commit.trim().to_owned())
}

struct EmptyRepo {
    folder: PathBuf,
}

impl EmptyRepo {
    fn new() -> Result<EmptyRepo, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);

        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = env::temp_dir().join(format!("pnix-{}-{number}", process::id()));
        let repo = EmptyRepo { folder };
        git(Command::new("git")
            .args(["init", "--quiet", "--bare", "--"])
            .arg(&repo.folder))?;
        Ok(repo)
    }

    fn command(&self) -> Command {
        let mut command = Command::new("git");
        command.arg("--git-dir").arg(&self.folder);
        command
    }
}

impl Drop for EmptyRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn git(command: &mut Command) -> Result<String, String> {
    let output = command
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|error| format!("could not run `git`: {error}"))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

pub(crate) fn list_tags(url: &str) -> Result<BTreeMap<String, String>, String> {
    let refs = list_refs(&["--tags", "--", url])?;
    Ok(refs
        .into_iter()
        .filter_map(|(name, commit)| Some((name.strip_prefix("refs/tags/")?.to_owned(), commit)))
        .collect())
}

fn parse_refs(output: &str) -> BTreeMap<String, String> {
    let mut refs = BTreeMap::new();

    for line in output.lines() {
        if let Some((commit, name)) = line.split_once('\t') {
            let name = name.strip_suffix("^{}").unwrap_or(name);
            refs.insert(name.to_owned(), commit.to_owned());
        }
    }

    refs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TestRepo;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn refs(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, commit)| ((*name).to_owned(), (*commit).to_owned()))
            .collect()
    }

    #[test]
    fn every_line_is_a_name_and_its_commit() {
        let output = format!("{A}\tHEAD\n{A}\trefs/heads/main\n{B}\trefs/tags/v1.0\n");
        assert_eq!(
            parse_refs(&output),
            refs(&[("HEAD", A), ("refs/heads/main", A), ("refs/tags/v1.0", B)])
        );
    }

    #[test]
    fn an_annotated_tag_is_the_commit_it_points_to() {
        let output = format!("{A}\trefs/tags/v1.0\n{B}\trefs/tags/v1.0^{{}}\n");
        assert_eq!(parse_refs(&output), refs(&[("refs/tags/v1.0", B)]));
    }

    #[test]
    fn a_line_without_a_tab_is_ignored() {
        let output = format!("warning: redirecting\n\n{A}\tHEAD\n");
        assert_eq!(parse_refs(&output), refs(&[("HEAD", A)]));
    }

    #[test]
    fn no_output_is_no_refs() {
        assert_eq!(parse_refs(""), BTreeMap::new());
    }

    #[test]
    fn the_refs_of_a_repo_are_listed() {
        let repo = TestRepo::new("refs");
        let commit = repo.commit();
        assert_eq!(
            list_refs(&["--", repo.url()]),
            Ok(refs(&[
                ("HEAD", &commit),
                ("refs/heads/main", &commit),
                ("refs/tags/v1.0", &commit),
            ]))
        );
    }

    #[test]
    fn the_default_commit_is_the_newest_on_the_default_branch() {
        let repo = TestRepo::new("default-commit");
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);
        let commit = repo.commit();
        repo.git(&["checkout", "--quiet", "-b", "dev"]);
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=three"]);
        repo.git(&["checkout", "--quiet", "main"]);
        assert_eq!(default_commit(repo.url()), Ok(commit));
    }

    #[test]
    fn a_missing_repo_has_no_default_commit() {
        let error = default_commit("/does/not/exist").unwrap_err();
        assert!(error.contains("/does/not/exist"), "{error}");
    }

    #[test]
    fn a_missing_branch_is_not_an_error() {
        let repo = TestRepo::new("missing-branch");
        assert_eq!(
            list_refs(&["--branches", "--", repo.url(), "refs/heads/nope"]),
            Ok(BTreeMap::new())
        );
    }

    #[test]
    fn a_missing_repo_is_an_error_with_the_message_from_git() {
        let error = list_refs(&["--", "/does/not/exist"]).unwrap_err();
        assert!(error.contains("/does/not/exist"), "{error}");
        assert_eq!(error, error.trim());
    }
}
