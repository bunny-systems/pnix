use std::path::PathBuf;

use super::{KnownType, SourceType, starts_with_any};
use crate::declaration::Declaration;

#[derive(Debug, PartialEq)]
pub(crate) struct Path {
    pub(crate) source: PathBuf,
}

impl KnownType for Path {
    const NAME: &'static str = "path";
    const FIELDS: &'static [&'static str] = &["flake", "dir", "follows", "excludeFollows"];

    fn infer(source: &str) -> bool {
        starts_with_any(source, &["/", "./", "../"])
    }

    fn check(
        source: &str,
        _declaration: &Declaration,
        _problems: &mut Vec<String>,
    ) -> Option<SourceType> {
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
        assert!(Path::infer("./niri"));
        assert!(Path::infer("../niri"));
        assert!(!Path::infer("https://example.org/niri"));
    }
}
