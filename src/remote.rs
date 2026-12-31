use std::collections::BTreeMap;
use std::process::Command;

fn list_refs(arguments: &[&str]) -> Result<BTreeMap<String, String>, String> {
    let output = Command::new("git")
        .arg("ls-remote")
        .args(arguments)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|error| format!("could not run `git`: {error}"))?;

    if output.status.success() {
        Ok(parse_refs(&String::from_utf8_lossy(&output.stdout)))
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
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
    use std::path::PathBuf;

    use super::*;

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

    struct TestRepo {
        folder: PathBuf,
    }

    impl TestRepo {
        fn new(test: &str) -> TestRepo {
            let folder = std::env::temp_dir().join(format!("pnix-{test}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            let repo = TestRepo { folder };
            repo.git(&["init", "--quiet", "--initial-branch=main"]);
            repo.git(&["commit", "--quiet", "--allow-empty", "--message=one"]);
            repo.git(&["tag", "--annotate", "--message=first", "v1.0"]);
            repo
        }

        fn git(&self, arguments: &[&str]) -> String {
            let output = Command::new("git")
                .current_dir(&self.folder)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(["-c", "user.name=pnix", "-c", "user.email=pnix@invalid"])
                .args(arguments)
                .output()
                .unwrap();
            assert!(output.status.success(), "git {arguments:?}: {output:?}");
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }

        fn url(&self) -> &str {
            self.folder.to_str().unwrap()
        }
    }

    impl Drop for TestRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn the_refs_of_a_repo_are_listed() {
        let repo = TestRepo::new("refs");
        let commit = repo.git(&["rev-parse", "HEAD"]);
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
