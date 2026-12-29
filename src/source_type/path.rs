use std::path::PathBuf;

use super::{KnownType, SourceType};
use crate::declaration::Declaration;

#[derive(Debug, PartialEq)]
pub(crate) struct Path {
    pub(crate) source: PathBuf,
}

impl KnownType for Path {
    const NAME: &'static str = "path";

    fn infer(source: &str) -> bool {
        ["/", "./", "../"]
            .iter()
            .any(|start| source.starts_with(start))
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
