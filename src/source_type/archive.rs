use super::{KnownType, SourceType};
use crate::declaration::Declaration;
use crate::version::VersionPick;

const ENDINGS: [&str; 7] = [
    ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tar.xz", ".tar.zst", ".zip",
];

#[derive(Debug, PartialEq)]
pub(crate) struct Archive {
    pub(crate) source: String,
    pub(crate) version: Option<VersionPick>,
}

impl KnownType for Archive {
    const NAME: &'static str = "archive";

    fn infer(source: &str) -> bool {
        let is_url = source.starts_with("https://") || source.starts_with("http://");
        is_url && ENDINGS.iter().any(|ending| source.ends_with(ending))
    }

    fn check(
        source: &str,
        declaration: &Declaration,
        _problems: &mut Vec<String>,
    ) -> Option<SourceType> {
        Some(SourceType::Archive(Archive {
            source: source.to_owned(),
            version: match &declaration.version {
                None => None,
                Some(_) => todo!("needs `Range`"),
            },
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_with_an_archive_ending_are_archives() {
        for ending in ENDINGS {
            assert!(Archive::infer(&format!("https://example.org/niri{ending}")));
        }
    }

    #[test]
    fn anything_else_is_not_an_archive() {
        assert!(!Archive::infer("https://example.org/niri.patch"));
        assert!(!Archive::infer("/home/nimeses/niri.tar.gz"));
    }
}
