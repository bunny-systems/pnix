use std::path::Path;

use crate::declaration::Declaration;
use crate::lock::{LockEntry, declaration_in};

#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    LookUp,
    Keep,
}

pub(crate) fn next_step(
    name: &str,
    declaration: &Declaration,
    old: Option<&LockEntry>,
    project: &Path,
    force: bool,
) -> Result<Step, Vec<String>> {
    let frozen = declaration.frozen.unwrap_or_default();
    let Some(old) = old.filter(|_| frozen && !force) else {
        return Ok(Step::LookUp);
    };

    let changed = declaration_in(project, declaration).changed_download(&old.declaration);
    if changed.is_empty() {
        Ok(Step::Keep)
    } else {
        Err(vec![
            format!("is frozen, but `{}` changed", changed.join("`, `")),
            format!("undo the change, or run `pnix update {name} --force`"),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::found::Fetcher;
    use crate::lock::{Fetch, Locked};

    fn step(old: Option<&str>, new: &str, force: bool) -> Result<Step, Vec<String>> {
        let old = old.map(|old| LockEntry {
            declaration: serde_json::from_str(old).unwrap(),
            locked: Locked {
                fetch: Fetch {
                    fetcher: Fetcher::FetchTarball {
                        url: "https://example.org/foot.tar.gz".to_owned(),
                    },
                    hash: None,
                },
                commit: None,
                version: None,
                date: None,
            },
        });
        let new = serde_json::from_str(new).unwrap();
        next_step("foot", &new, old.as_ref(), Path::new("/project"), force)
    }

    const MAIN: &str = r#"{ "source": "https://codeberg.org/dnkl/foot", "branch": "main" }"#;
    const FROZEN: &str =
        r#"{ "source": "https://codeberg.org/dnkl/foot", "branch": "main", "frozen": true }"#;
    const FROZEN_ON_DEV: &str = r#"{ "source": "https://codeberg.org/dnkl/foot", "branch": "dev", "submodules": true, "frozen": true }"#;

    #[test]
    fn a_pin_that_is_not_frozen_is_looked_up() {
        assert_eq!(step(Some(MAIN), MAIN, false), Ok(Step::LookUp));
        assert_eq!(step(Some(FROZEN), MAIN, false), Ok(Step::LookUp));
    }

    #[test]
    fn a_new_frozen_pin_is_looked_up_once() {
        assert_eq!(step(None, FROZEN, false), Ok(Step::LookUp));
        assert_eq!(step(Some(MAIN), FROZEN, false), Ok(Step::Keep));
        assert_eq!(step(Some(FROZEN), FROZEN, false), Ok(Step::Keep));
    }

    #[test]
    fn a_frozen_pin_can_change_what_does_not_affect_the_download() {
        let new = r#"{
            "source": "https://codeberg.org/dnkl/foot",
            "branch": "main",
            "frozen": true,
            "submodules": false,
            "flake": false,
            "dir": "nix",
            "groups": ["terminal"],
            "follows": { "nixpkgs": "nixpkgs" },
            "excludeFollows": ["utils"]
        }"#;
        assert_eq!(step(Some(FROZEN), new, false), Ok(Step::Keep));
    }

    #[test]
    fn a_changed_download_of_a_frozen_pin_is_a_problem() {
        assert_eq!(
            step(Some(FROZEN), FROZEN_ON_DEV, false),
            Err(vec![
                "is frozen, but `branch`, `submodules` changed".to_owned(),
                "undo the change, or run `pnix update foot --force`".to_owned(),
            ])
        );
    }

    #[test]
    fn force_looks_up_a_frozen_pin() {
        assert_eq!(step(Some(FROZEN), FROZEN, true), Ok(Step::LookUp));
        assert_eq!(step(Some(FROZEN), FROZEN_ON_DEV, true), Ok(Step::LookUp));
    }

    #[test]
    fn local_paths_are_compared_as_the_lock_stores_them() {
        let old = r#"{ "source": "./foot", "type": "git", "patches": ["./fix.patch"] }"#;
        let same = r#"{ "source": "/project/foot", "type": "git", "patches": ["/project/fix.patch"], "frozen": true }"#;
        assert_eq!(step(Some(old), same, false), Ok(Step::Keep));
    }

    #[test]
    fn every_field_that_changes_the_download_is_compared() {
        for (field, value) in [
            ("source", r#""https://example.org/foot""#),
            ("type", r#""git""#),
            ("branch", r#""dev""#),
            ("commit", r#""fb9a580""#),
            ("tag", r#""1.0""#),
            ("version", r#""^1""#),
            ("prerelease", "true"),
            ("submodules", "true"),
            ("patches", r#"["/fix.patch"]"#),
        ] {
            let new = format!(r#"{{ "frozen": true, "{field}": {value} }}"#);
            let problem = step(Some("{}"), &new, false).unwrap_err();
            assert_eq!(problem[0], format!("is frozen, but `{field}` changed"));
        }
    }
}
