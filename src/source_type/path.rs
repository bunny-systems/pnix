use std::path::PathBuf;

use super::{KnownType, SourceType, is_local_path};
use crate::declaration::Declaration;
use crate::found::{Fetcher, Found};

#[derive(Debug, PartialEq)]
pub(crate) struct Path {
    pub(crate) source: PathBuf,
}

impl Path {
    pub(crate) fn look_up(&self) -> Result<Found, String> {
        if !self.source.exists() {
            return Err(format!("`{}` does not exist", self.source.display()));
        }
        Ok(Found {
            fetcher: Fetcher::Path {
                path: self.source.clone(),
            },
            commit: None,
            version: None,
            newer_prerelease: None,
        })
    }
}

impl KnownType for Path {
    const NAME: &'static str = "path";
    const FIELDS: &'static [&'static str] = &["flake", "dir", "follows", "excludeFollows"];

    fn infer(source: &str) -> bool {
        is_local_path(source)
    }

    fn check(
        source: &str,
        _declaration: &Declaration,
        problems: &mut Vec<String>,
    ) -> Option<SourceType> {
        if !is_local_path(source) {
            problems.push("type `path` needs a path like `./foo`".to_owned());
            return None;
        }
        Some(SourceType::Path(Path {
            source: PathBuf::from(source),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_paths_are_paths() {
        assert!(Path::infer("/home/nimeses/niri"));
        assert!(!Path::infer("https://example.org/niri"));
    }
}
