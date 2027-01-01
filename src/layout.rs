use std::path::{Path, PathBuf};

use crate::declaration::Declaration;
use crate::found::Fetcher;
use crate::lock::{LockEntry, Locked};
use crate::nix;

pub(crate) fn paths_outside(declaration: &Declaration, project: &Path) -> Vec<String> {
    let paths = declaration
        .source
        .iter()
        .chain(declaration.patches.iter().flatten());
    paths
        .filter(|path| path.starts_with('/') && !Path::new(path).starts_with(project))
        .map(|path| format!("`{path}` is outside the project, so it is missing on other machines"))
        .collect()
}

// Only known if the sources are in the store.
pub(crate) fn surprises(
    name: &str,
    old: Option<&LockEntry>,
    new: &LockEntry,
    project: &Path,
) -> Vec<String> {
    if let Some(dir) = missing_dir(new, project) {
        return vec![format!(
            "`dir` is set, but there is no folder `{dir}` in it"
        )];
    }
    let has_follows = new
        .declaration
        .follows
        .as_ref()
        .is_some_and(|it| !it.is_empty());
    let changed = old.filter(|old| {
        new.declaration.flake.is_none()
            && old.declaration.flake.is_none()
            && old.declaration.dir == new.declaration.dir
            && old.locked != new.locked
    });
    if !has_follows && changed.is_none() {
        return Vec::new();
    }
    let Some(folder) = folder_of(new, project) else {
        return Vec::new();
    };

    let is_flake = has_flake(&folder);
    let is_loaded_as_flake = is_flake && new.declaration.flake != Some(false);
    let mut surprises = Vec::new();
    if has_follows && !is_loaded_as_flake && !folder.join(".pnix").exists() {
        surprises.push(
            "`follows` has no effect, because it is not a flake and does not use pnix".to_owned(),
        );
    }
    let was_flake = changed
        .and_then(|old| folder_of(old, project))
        .map(|folder| has_flake(&folder));
    match (was_flake, is_flake) {
        (Some(true), false) => surprises.push(format!(
            "its `flake.nix` is gone, so `sources.{name}` has no outputs anymore"
        )),
        (Some(false), true) => surprises.push(format!(
            "it has a `flake.nix` now, set `flake = false` to keep `sources.{name}` as it was"
        )),
        (Some(_) | None, _) => {}
    }
    surprises
}

fn missing_dir<'a>(entry: &'a LockEntry, project: &Path) -> Option<&'a String> {
    entry.declaration.dir.as_ref().filter(|dir| {
        root_of(&entry.locked, project)
            .is_some_and(|root| root.is_dir() && !root.join(dir).is_dir())
    })
}

fn has_flake(folder: &Path) -> bool {
    folder.join("flake.nix").exists()
}

fn folder_of(entry: &LockEntry, project: &Path) -> Option<PathBuf> {
    let root = root_of(&entry.locked, project)?;
    let folder = match &entry.declaration.dir {
        Some(dir) => root.join(dir),
        None => root,
    };
    folder.is_dir().then_some(folder)
}

fn root_of(locked: &Locked, project: &Path) -> Option<PathBuf> {
    match &locked.fetch.fetcher {
        Fetcher::Path { path } => Some(project.join(path)),
        Fetcher::FetchTarball { .. } | Fetcher::FetchGit { .. } | Fetcher::FetchUrl { .. } => {
            let hash = locked
                .patched_hash
                .as_ref()
                .or(locked.fetch.hash.as_ref())?;
            nix::store_path(hash).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};

    use super::*;
    use crate::temp_folder::TempFolder;

    fn entry(folder: &str, more: Value) -> LockEntry {
        let mut declaration = json!({ "source": folder });
        for (name, value) in more.as_object().unwrap() {
            declaration[name] = value.clone();
        }
        serde_json::from_value(json!({
            "declaration": declaration,
            "locked": { "fetch": { "kind": "path", "path": folder } },
        }))
        .unwrap()
    }

    #[test]
    fn a_path_outside_the_project_is_named() {
        let declaration: Declaration = serde_json::from_value(json!({
            "source": "/project/foot",
            "patches": ["/project/a.patch", "/projects/b.patch", "https://example.org/c.patch"],
        }))
        .unwrap();
        let outside = paths_outside(&declaration, Path::new("/project"));
        assert_eq!(outside.len(), 1);
        assert!(outside[0].starts_with("`/projects/b.patch`"));
    }

    #[test]
    fn surprises_depend_on_what_is_in_the_folder() {
        let project = TempFolder::new().unwrap();
        let root = project.path();
        for folder in ["plain", "flake", "pnix/.pnix"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("flake/flake.nix"), "{ }").unwrap();
        let count = |old: Option<&LockEntry>, new: &LockEntry| {
            surprises("foot", old, new, root)
                .iter()
                .map(|text| text.split(' ').next().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let none = || json!({});
        let follows = |flake: Option<bool>| json!({ "follows": { "a": "b" }, "flake": flake });

        assert_eq!(count(None, &entry("plain", follows(None))), ["`follows`"]);
        assert_eq!(
            count(None, &entry("flake", follows(Some(false)))),
            ["`follows`"]
        );
        assert!(count(None, &entry("flake", follows(None))).is_empty());
        assert!(count(None, &entry("pnix", follows(None))).is_empty());
        assert!(count(None, &entry("plain", none())).is_empty());

        let missing = entry("plain", json!({ "dir": "nope" }));
        assert_eq!(count(None, &missing), ["`dir`"]);
        assert!(count(None, &entry("pnix", json!({ "dir": ".pnix" }))).is_empty());

        let (plain, flake) = (entry("plain", none()), entry("flake", none()));
        let gone = surprises("foot", Some(&flake), &plain, root);
        assert!(gone[0].starts_with("its `flake.nix` is gone"));
        let appeared = surprises("foot", Some(&plain), &flake, root);
        assert!(appeared[0].starts_with("it has a `flake.nix` now"));
        let decided = entry("flake", json!({ "flake": false }));
        assert!(surprises("foot", Some(&plain), &decided, root).is_empty());
    }
}
