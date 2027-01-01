use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use crate::nix::{hash_folder, store_folder};
use crate::patch::ReadyPatch;
use crate::program::{not_started, run};
use crate::temp_folder::TempFolder;

#[derive(Debug, PartialEq)]
pub(crate) struct Patched {
    // There is none if the source already contains every patch.
    pub(crate) hash: Option<String>,
    pub(crate) merged: BTreeSet<usize>,
}

pub(crate) fn build_patched(source: &Path, patches: &[ReadyPatch]) -> Result<Patched, String> {
    let mut merged = BTreeSet::new();
    while merged.len() < patches.len() {
        match build_without(&merged, source, patches)? {
            Built::Hash(hash) => {
                return Ok(Patched {
                    hash: Some(hash),
                    merged,
                });
            }
            Built::FoundMerged(index) => merged.insert(index),
        };
    }
    Ok(Patched { hash: None, merged })
}

enum Built {
    Hash(String),
    FoundMerged(usize),
}

// A merged patch leaves rejected changes behind, so the next try needs a new copy.
fn build_without(
    merged: &BTreeSet<usize>,
    source: &Path,
    patches: &[ReadyPatch],
) -> Result<Built, String> {
    let temp = TempFolder::new()?;
    let folder = temp.path().join("source");
    run(Command::new("cp").arg("-R").arg(source).arg(&folder))?;
    run(Command::new("chmod").args(["-R", "u+w"]).arg(&folder))?;

    for (index, patch) in patches.iter().enumerate() {
        if merged.contains(&index) {
            continue;
        }
        match apply(&folder, patch)? {
            Applied::Now => {}
            Applied::Before => return Ok(Built::FoundMerged(index)),
        }
    }
    store_folder(&folder)?;
    hash_folder(&folder).map(Built::Hash)
}

enum Applied {
    Now,
    Before,
}

fn apply(folder: &Path, patch: &ReadyPatch) -> Result<Applied, String> {
    let is_already_applied = run_patch(folder, patch, &["--reverse", "--force", "--dry-run"])?;
    let applied = run_patch(folder, patch, &["--forward", "--batch"])?;

    match (applied, is_already_applied) {
        (Ok(()), _) => Ok(Applied::Now),
        (Err(_), Ok(())) => Ok(Applied::Before),
        (Err(output), Err(_)) => Err(format!(
            "patch `{}` does not fit\n{}",
            patch.locked.name(),
            what_failed(&output)
        )),
    }
}

fn run_patch(
    folder: &Path,
    patch: &ReadyPatch,
    arguments: &[&str],
) -> Result<Result<(), String>, String> {
    let mut command = Command::new("patch");
    command
        .args(["-p1", "--no-backup-if-mismatch"])
        .args(arguments)
        .arg("--input")
        .arg(&patch.file)
        .current_dir(folder)
        .env("LC_ALL", "C");

    let output = command
        .output()
        .map_err(|error| not_started(&command, &error))?;
    if output.status.success() {
        return Ok(Ok(()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    Ok(Err(format!("{stdout}{stderr}")))
}

fn what_failed(output: &str) -> String {
    let mut file = "";
    let mut failures = Vec::new();
    for line in output.lines() {
        if let Some(name) = line.strip_prefix("patching file ") {
            file = name;
        } else if line.contains(" FAILED at ") {
            failures.push(format!("{file}: {line}"));
        } else if let Some(name) = line.strip_prefix("|+++ b/") {
            failures.push(format!("{name}: there is no such file"));
        } else if line.starts_with("Reversed ") {
            failures.push(format!("{file}: already contains this change"));
        } else if line.ends_with(" not supported.") {
            failures.push(line.to_owned());
        }
    }

    if failures.is_empty() {
        output.trim().to_owned()
    } else {
        failures.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::patch::LockedPatch;
    use crate::test_repo::TestRepo;

    struct Source {
        repo: TestRepo,
        patches: TempFolder,
    }

    impl Source {
        fn new(test: &str) -> Source {
            let source = Source {
                repo: TestRepo::new(test),
                patches: TempFolder::new().unwrap(),
            };
            let lines: String = (1..=40).map(|number| format!("line {number}\n")).collect();
            source.write("foot", &lines);
            source.write("other", &lines);
            source.commit();
            source
        }

        fn write(&self, file: &str, content: &str) {
            fs::write(Path::new(self.repo.url()).join(file), content).unwrap();
        }

        fn replace(&self, file: &str, from: &str, to: &str) {
            let content = fs::read_to_string(Path::new(self.repo.url()).join(file)).unwrap();
            assert!(content.contains(from));
            self.write(file, &content.replacen(from, to, 1));
        }

        fn commit(&self) {
            self.repo.git(&["add", "--all"]);
            self.repo.git(&["commit", "--quiet", "--message=change"]);
        }

        fn patch(&self, name: &str) -> ReadyPatch {
            self.commit();
            let file = self.patches.path().join(name);
            let output = format!("--output={}", file.display());
            self.repo.git(&["diff", "--binary", &output, "HEAD~1"]);
            self.patch_again(name)
        }

        fn patch_again(&self, name: &str) -> ReadyPatch {
            ReadyPatch {
                locked: LockedPatch::File {
                    path: format!("./{name}"),
                    hash: String::new(),
                    merged: false,
                },
                file: self.patches.path().join(name),
                not_fixed: None,
            }
        }

        fn checkout(&self, commit: &str) -> TempFolder {
            let folder = TempFolder::new().unwrap();
            let work_tree = format!("--work-tree={}", folder.path().display());
            self.repo
                .git(&[&work_tree, "checkout", "--quiet", commit, "--", "."]);
            self.repo.git(&["reset", "--quiet"]);
            folder
        }

        fn hash(&self, commit: &str) -> String {
            hash_folder(self.checkout(commit).path()).unwrap()
        }

        fn patched(&self, commit: &str, patches: &[ReadyPatch]) -> Result<String, String> {
            let patched = build_patched(self.checkout(commit).path(), patches)?;
            assert_eq!(patched.merged, BTreeSet::new());
            Ok(patched.hash.unwrap())
        }
    }

    #[test]
    fn the_patched_source_is_the_commit_the_patches_were_made_from() {
        let source = Source::new("apply");
        source.replace("foot", "line 20\n", "LINE 20\n");
        source.write("new", "new\n");
        let first = source.patch("1.patch");
        source.replace("foot", "LINE 20\n", "LINE twenty\n");
        fs::remove_file(Path::new(source.repo.url()).join("other")).unwrap();
        let second = source.patch("2.patch");
        assert_eq!(
            source.patched("HEAD~2", &[first, second]),
            Ok(source.hash("HEAD"))
        );
    }

    #[test]
    fn a_patch_with_moved_lines_leaves_no_copy_behind() {
        let source = Source::new("apply-moved");
        source.replace("foot", "line 30\n", "LINE 30\n");
        let patch = source.patch("1.patch");
        source.replace("foot", "line 1\n", "new\nline 1\n");
        source.commit();
        let expected = source.hash("HEAD");
        source.replace("foot", "LINE 30\n", "line 30\n");
        source.commit();
        assert_eq!(source.patched("HEAD", &[patch]), Ok(expected));
    }

    #[test]
    fn a_patch_that_does_not_fit_says_where() {
        let source = Source::new("apply-unfit");
        source.replace("foot", "line 20\n", "LINE 20\n");
        source.replace("other", "line 20\n", "LINE 20\n");
        let patch = || source.patch_again("1.patch");
        source.patch("1.patch");

        source.write("foot", "something else\n");
        source.commit();
        let error = source.patched("HEAD", &[patch()]).unwrap_err();
        assert_eq!(
            error,
            "patch `./1.patch` does not fit\n\
             foot: Hunk #1 FAILED at 17.\n\
             other: already contains this change"
        );

        fs::remove_file(Path::new(source.repo.url()).join("foot")).unwrap();
        source.commit();
        let error = source.patched("HEAD", &[patch()]).unwrap_err();
        assert!(error.contains("foot: there is no such file"), "{error}");
    }

    #[test]
    fn merged_patches_are_left_out() {
        let source = Source::new("apply-merged");
        source.replace("foot", "line 20\n", "LINE 20\n");
        source.write("new", "new\n");
        source.patch("merged.patch");
        source.replace("foot", "line 30\n", "LINE 30\n");
        source.patch("needed.patch");
        let build = |names: &[&str]| {
            let patches: Vec<_> = names.iter().map(|name| source.patch_again(name)).collect();
            build_patched(source.checkout("HEAD~1").path(), &patches).unwrap()
        };

        let expected = Some(source.hash("HEAD"));
        for (names, hash, merged) in [
            (&["merged.patch", "needed.patch"][..], expected.clone(), 0),
            (&["needed.patch", "merged.patch"], expected, 1),
            (&["merged.patch"], None, 0),
        ] {
            let merged = BTreeSet::from([merged]);
            assert_eq!(build(names), Patched { hash, merged }, "{names:?}");
        }
    }

    #[test]
    fn a_binary_patch_is_an_error() {
        let source = Source::new("apply-binary");
        source.write("foot", "\0\u{1}\u{2}");
        let patch = source.patch("1.patch");
        let error = source.patched("HEAD~1", &[patch]).unwrap_err();
        assert!(error.contains("binary diffs are not supported"), "{error}");
    }
}
