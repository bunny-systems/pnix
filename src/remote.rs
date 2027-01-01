use std::collections::BTreeMap;
use std::env;
use std::process::Command;
use std::sync::OnceLock;

use crate::program::run;
use crate::temp_folder::TempFolder;

pub(crate) fn list_refs(arguments: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let output = git(Command::new("git").arg("ls-remote").args(arguments))?;
    Ok(parse_refs(&output))
}

// `git ls-remote` would download every ref just to find `HEAD`, 15 s for nixpkgs.
pub(crate) fn default_commit(url: &str) -> Result<String, String> {
    fetch_commit(url, "HEAD", 1, "FETCH_HEAD")
}

pub(crate) fn parent_commit(url: &str, commit: &str) -> Result<String, String> {
    fetch_commit(url, commit, 2, "FETCH_HEAD^")
}

fn fetch_commit(url: &str, fetched: &str, depth: u32, wanted: &str) -> Result<String, String> {
    let temp = TempFolder::new()?;
    let in_temp = |arguments: &[&str]| {
        git(Command::new("git")
            .arg("-C")
            .arg(temp.path())
            .args(arguments))
    };
    in_temp(&["init", "--quiet", "--bare"])?;
    in_temp(&[
        "fetch",
        "--quiet",
        "--no-tags",
        &format!("--depth={depth}"),
        "--filter=tree:0",
        "--",
        url,
        fetched,
    ])?;
    let commit = in_temp(&["rev-parse", "--verify", wanted])?;
    Ok(commit.trim().to_owned())
}

fn git(command: &mut Command) -> Result<String, String> {
    on_its_own(command);
    run(command).map_err(|error| explain(&error))
}

// Also for programs that start git themselves.
pub(crate) fn on_its_own(command: &mut Command) {
    static SSH: OnceLock<Option<String>> = OnceLock::new();

    // The live display would hide a question, and nobody could answer it.
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "");
    if let Some(ssh) = SSH.get_or_init(ssh_without_questions) {
        command.env("GIT_SSH_COMMAND", ssh);
    }
    // Git sets these in hooks, and would then change the repo that the hook belongs to.
    for variable in [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
    ] {
        command.env_remove(variable);
    }
}

fn ssh_without_questions() -> Option<String> {
    let configured = || {
        run(Command::new("git").args(["config", "--get", "core.sshCommand"]))
            .ok()
            .map(|command| command.trim().to_owned())
    };
    let ssh = match env::var("GIT_SSH_COMMAND").ok().or_else(configured) {
        Some(ssh) => ssh,
        None if env::var_os("GIT_SSH").is_some() => return None,
        None => "ssh".to_owned(),
    };
    Some(format!("{ssh} -o BatchMode=yes"))
}

pub(crate) fn list_tags(url: &str) -> Result<BTreeMap<String, String>, String> {
    let refs = list_refs(&["--tags", "--", url])?;
    Ok(refs
        .into_iter()
        .filter_map(|(name, commit)| Some((name.strip_prefix("refs/tags/")?.to_owned(), commit)))
        .collect())
}

// Servers do not say whether a repo is missing or private, and git then asks for a password.
fn explain(error: &str) -> String {
    let has = |text: &str| error.contains(text);
    let explained = if has("could not read Username")
        || (has("repository '") && error.ends_with("not found"))
    {
        "the repo does not exist or is private"
    } else if has("Host key verification failed") {
        "ssh does not know this server yet, connect to it once with `ssh`"
    } else if has("Permission denied (") {
        "ssh was not let in, is the right key in your ssh agent?"
    } else {
        error.strip_prefix("fatal: ").unwrap_or(error)
    };
    explained.to_owned()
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
    use std::fs;
    use std::path::Path;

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
    fn the_repo_of_a_git_hook_is_left_alone() {
        let project = TestRepo::new("remote-hook");
        let config = Path::new(project.url()).join(".git/config");
        let before = fs::read_to_string(&config).unwrap();

        let temp = TempFolder::new().unwrap();
        git(Command::new("git")
            .env("GIT_DIR", config.parent().unwrap())
            .arg("-C")
            .arg(temp.path())
            .args(["init", "--quiet", "--bare"]))
        .unwrap();

        assert_eq!(fs::read_to_string(&config).unwrap(), before);
        assert!(temp.path().join("HEAD").exists());
    }

    #[test]
    fn a_missing_repo_is_explained() {
        let missing = "the repo does not exist or is private";
        assert_eq!(
            explain(
                "fatal: could not read Username for 'https://github.com': terminal prompts disabled"
            ),
            missing
        );
        assert_eq!(
            explain("fatal: repository 'https://foo/' not found"),
            missing
        );
        assert_eq!(
            explain("fatal: unable to access 'https://foo/': Could not resolve host: foo"),
            "unable to access 'https://foo/': Could not resolve host: foo"
        );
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
    fn the_parent_is_the_commit_before() {
        let repo = TestRepo::new("parent-commit");
        let parent = repo.commit();
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);
        let commit = repo.commit();
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=three"]);
        assert_eq!(parent_commit(repo.url(), &commit), Ok(parent.clone()));
        assert!(parent_commit(repo.url(), &parent).is_err());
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
            list_refs(&["--heads", "--", repo.url(), "refs/heads/nope"]),
            Ok(BTreeMap::new())
        );
    }

    #[test]
    fn a_missing_repo_is_an_error_with_the_message_from_git() {
        let error = list_refs(&["--", "/does/not/exist"]).unwrap_err();
        assert!(error.contains("/does/not/exist"), "{error}");
        assert_eq!(error, error.trim());
    }

    #[test]
    fn git_cannot_ask_questions() {
        let mut command = Command::new("git");
        on_its_own(&mut command);
        let has = |name: &str, expected: &str| {
            command.get_envs().any(|(found, value)| {
                found == name && value.is_some_and(|it| it.to_string_lossy().ends_with(expected))
            })
        };
        assert!(has("GIT_TERMINAL_PROMPT", "0"));
        assert!(has("GIT_ASKPASS", ""));
        assert!(has("GIT_SSH_COMMAND", "-o BatchMode=yes"));
    }
}
