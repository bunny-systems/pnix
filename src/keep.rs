use std::collections::BTreeMap;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::Deserialize;

use crate::apply::build_patched;
use crate::lock::{Lock, Locked};
use crate::nix;
use crate::parallel::in_parallel;
use crate::patch::ReadyPatch;
use crate::select::Selection;

const KEEP_NIX: &str = include_str!("keep.nix");
const FETCH_NIX: &str = include_str!("../nix/eval/fetch.nix");

const PROJECT: &str = "project";
const PINS: &str = "pins";

#[derive(Deserialize)]
struct Stored {
    source: Option<PathBuf>,
    patches: Vec<PathBuf>,
}

// Nix deletes everything that no link leads to when it collects garbage.
pub(crate) fn keep_sources(
    lock: &Lock,
    project: &Path,
    state: &Path,
    selection: &Selection,
) -> Vec<String> {
    let all_projects = state.join("projects");
    let folder = all_projects.join(file_name(&project.to_string_lossy()));
    let pins = folder.join(PINS);

    let prepared = fs::create_dir_all(&pins)
        .and_then(|()| replace_link(&folder.join(PROJECT), project))
        .and_then(|()| forget_missing_projects(&all_projects))
        .and_then(|()| remove_others(&pins, lock.pins.keys().map(|name| file_name(name))));
    if let Err(error) = prepared {
        return vec![format!("could not use `{}`: {error}", folder.display())];
    }

    let entries: Vec<_> = lock
        .pins
        .iter()
        .filter(|(name, _)| selection.contains(name))
        .collect();
    in_parallel(&entries, |(name, entry)| {
        keep_pin(&entry.locked, project, &pins.join(file_name(name)))
            .err()
            .map(|error| format!("{name}: {error}"))
    })
    .into_iter()
    .flatten()
    .collect()
}

fn keep_pin(locked: &Locked, project: &Path, folder: &Path) -> Result<(), String> {
    let links = stored_paths(locked, project)?;
    let in_folder = |error: io::Error| format!("could not use `{}`: {error}", folder.display());

    fs::create_dir_all(folder).map_err(in_folder)?;
    for (name, stored) in &links {
        nix::link_and_keep(&folder.join(name), stored)?;
    }
    remove_others(folder, links.into_keys()).map_err(in_folder)
}

fn stored_paths(locked: &Locked, project: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let locked_text = serde_json::to_string(&serde_json::json!({
        "fetch": locked.fetch,
        "patches": locked.patches,
    }))
    .map_err(|error| format!("could not pass the pin to Nix: {error}"))?;
    let answer = nix::evaluate(
        &format!("({KEEP_NIX}) ({FETCH_NIX})"),
        &[
            ("project", project.as_os_str()),
            ("locked", locked_text.as_ref()),
        ],
        &[("experimental-features", "")],
    )
    .map_err(|error| error.join("\n"))?;
    let Stored { source, patches } = serde_json::from_str(&answer)
        .map_err(|error| format!("could not read the answer from Nix: {error}"))?;

    let mut links = BTreeMap::new();
    if let (Some(source), Some(hash)) = (&source, &locked.patched_hash) {
        links.insert(
            "patched".to_owned(),
            patched_path(hash, source, locked, &patches)?,
        );
    }
    links.extend(source.map(|source| ("source".to_owned(), source)));
    links.extend(
        (1..)
            .zip(patches)
            .map(|(number, patch)| (format!("patch-{number}"), patch)),
    );
    Ok(links)
}

fn patched_path(
    hash: &str,
    source: &Path,
    locked: &Locked,
    files: &[PathBuf],
) -> Result<PathBuf, String> {
    let path = nix::store_path(hash)?;
    if !path.exists() {
        let patches: Vec<ReadyPatch> = locked
            .patches
            .iter()
            .cloned()
            .zip(files.iter().cloned())
            .map(|(locked, file)| ReadyPatch {
                locked,
                file,
                not_fixed: None,
            })
            .collect();
        build_patched(source, &patches)?;
    }
    Ok(path)
}

fn forget_missing_projects(all_projects: &Path) -> io::Result<()> {
    for entry in fs::read_dir(all_projects)? {
        let folder = entry?.path();
        if fs::read_link(folder.join(PROJECT)).is_ok_and(|project| !project.exists()) {
            fs::remove_dir_all(folder)?;
        }
    }
    Ok(())
}

fn remove_others(folder: &Path, wanted: impl Iterator<Item = String>) -> io::Result<()> {
    let wanted: Vec<String> = wanted.collect();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if wanted.iter().any(|name| **name == *entry.file_name()) {
            continue;
        }
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn replace_link(link: &Path, target: &Path) -> io::Result<()> {
    match fs::remove_file(link) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => symlink(target, link),
    }
}

fn file_name(text: &str) -> String {
    let is_safe = |byte: u8| byte.is_ascii_alphanumeric() || b"-_+".contains(&byte);
    text.bytes()
        .map(|byte| {
            if is_safe(byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::collect::collect;
    use crate::temp_folder::TempFolder;
    use crate::test_repo::TestRepo;
    use crate::update::{Action, update};

    fn lock(repo: &TestRepo, pins: &str) -> Lock {
        let project = Path::new(repo.url());
        fs::write(project.join("pins.nix"), format!("{{ {pins} }}")).unwrap();
        let collected = collect(project).unwrap().collected;
        let empty = Lock::new(BTreeMap::new());
        update(
            &collected,
            &empty,
            project,
            &Selection::Everything,
            Action::Update { force: false },
            &mpsc::channel().0,
        )
        .unwrap()
        .lock
    }

    fn links(state: &TempFolder, repo: &TestRepo) -> BTreeMap<String, PathBuf> {
        let pins = state
            .path()
            .join("projects")
            .join(file_name(repo.url()))
            .join(PINS);
        let mut links = BTreeMap::new();
        for pin in fs::read_dir(pins).unwrap() {
            let pin = pin.unwrap();
            for link in fs::read_dir(pin.path()).unwrap() {
                let link = link.unwrap();
                let name = format!(
                    "{}/{}",
                    pin.file_name().display(),
                    link.file_name().display()
                );
                links.insert(name, fs::read_link(link.path()).unwrap());
            }
        }
        links
    }

    fn names(links: &BTreeMap<String, PathBuf>) -> Vec<&str> {
        links.keys().map(String::as_str).collect()
    }

    fn is_kept(stored: &Path) -> bool {
        let _ = std::process::Command::new("nix-store")
            .arg("--delete")
            .arg(stored)
            .output();
        stored.exists()
    }

    fn repo_with_a_patch(test: &str) -> TestRepo {
        let repo = TestRepo::new(test);
        let write = |file: &str, content: &str| {
            fs::write(Path::new(repo.url()).join(file), content).unwrap();
        };
        let unique = format!("{test} {}", std::process::id());
        write("foot", &format!("{unique}\n"));
        repo.git(&["add", "foot"]);
        repo.git(&["commit", "--quiet", "--message=foot"]);
        write("foot", &format!("{unique} patched\n"));
        let diff = repo.git(&["diff"]);
        write("fix.patch", &format!("{diff}\n"));
        repo
    }

    const PATCHED: &str =
        r#"pins.foot = { source = ./.; type = "git"; patches = [ ./fix.patch ]; };"#;
    const PLAIN: &str = r#"pins.foot = { source = ./.; type = "git"; };"#;

    #[test]
    fn everything_a_pin_needs_is_kept_until_it_is_no_longer_used() {
        let repo = repo_with_a_patch("keep");
        let state = TempFolder::new().unwrap();
        let project = Path::new(repo.url());
        let keep = |lock: &Lock| keep_sources(lock, project, state.path(), &Selection::Everything);

        let pins = format!("{PATCHED} pins.folder.source = ./.;");
        assert_eq!(keep(&lock(&repo, &pins)), Vec::<String>::new());
        let kept = links(&state, &repo);
        assert_eq!(
            names(&kept),
            ["foot/patch-1", "foot/patched", "foot/source"]
        );
        for stored in kept.values() {
            assert!(is_kept(stored), "{}", stored.display());
        }

        assert_eq!(keep(&lock(&repo, PLAIN)), Vec::<String>::new());
        assert_eq!(names(&links(&state, &repo)), ["foot/source"]);
        assert!(!is_kept(&kept["foot/patched"]));

        assert_eq!(keep(&lock(&repo, "pins = { };")), Vec::<String>::new());
        assert!(links(&state, &repo).is_empty());
        assert!(!is_kept(&kept["foot/source"]));
    }

    #[test]
    fn a_patched_source_that_is_gone_is_built_again() {
        let repo = repo_with_a_patch("keep-gone");
        let state = TempFolder::new().unwrap();
        let lock = lock(&repo, PATCHED);
        let hash = lock.pins["foot"].locked.patched_hash.as_ref().unwrap();
        let patched = nix::store_path(hash).unwrap();
        assert!(patched.exists());
        assert!(!is_kept(&patched));

        let warnings = keep_sources(
            &lock,
            Path::new(repo.url()),
            state.path(),
            &Selection::Everything,
        );
        assert_eq!(warnings, Vec::<String>::new());
        assert!(is_kept(&patched));
    }

    #[test]
    fn links_that_nix_does_not_know_are_repaired() {
        let repo = repo_with_a_patch("keep-repair");
        let state = TempFolder::new().unwrap();
        let project = Path::new(repo.url());
        let lock = lock(&repo, PLAIN);
        keep_sources(&lock, project, state.path(), &Selection::Everything);

        let moved = TempFolder::new().unwrap();
        fs::rename(state.path().join("projects"), moved.path().join("projects")).unwrap();
        keep_sources(&lock, project, moved.path(), &Selection::Everything);
        assert!(is_kept(&links(&moved, &repo)["foot/source"]));
    }

    #[test]
    fn a_source_that_cannot_be_kept_is_only_a_warning() {
        let repo = repo_with_a_patch("keep-warning");
        let state = TempFolder::new().unwrap();
        let lock = lock(&repo, PATCHED);
        fs::write(Path::new(repo.url()).join("fix.patch"), "changed\n").unwrap();

        let warnings = keep_sources(
            &lock,
            Path::new(repo.url()),
            state.path(),
            &Selection::Everything,
        );
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("foot: "), "{warnings:?}");
        assert!(warnings[0].contains("was changed"), "{warnings:?}");
    }

    #[test]
    fn projects_that_no_longer_exist_are_forgotten() {
        let state = TempFolder::new().unwrap();
        let gone = TestRepo::new("keep-project-gone");
        let gone_folder = state.path().join("projects").join(file_name(gone.url()));
        let empty = Lock::new(BTreeMap::new());
        keep_sources(
            &empty,
            Path::new(gone.url()),
            state.path(),
            &Selection::Everything,
        );
        assert!(gone_folder.exists());
        drop(gone);

        let here = TestRepo::new("keep-project-here");
        keep_sources(
            &empty,
            Path::new(here.url()),
            state.path(),
            &Selection::Everything,
        );
        assert!(!gone_folder.exists());
        keep_sources(
            &empty,
            Path::new(here.url()),
            state.path(),
            &Selection::Everything,
        );
        assert!(links(&state, &here).is_empty());
    }

    #[test]
    fn a_name_never_leaves_its_folder() {
        assert_eq!(file_name("nixpkgs-unstable"), "nixpkgs-unstable");
        assert_eq!(file_name("../foo"), "%2E%2E%2Ffoo");
        assert_eq!(file_name(".."), "%2E%2E");
        assert_ne!(file_name("a/b"), file_name("a%2Fb"));
    }
}
