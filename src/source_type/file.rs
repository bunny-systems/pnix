use super::{KnownType, SourceType, check_url_version};
use crate::declaration::Declaration;
use crate::version::VersionPick;

#[derive(Debug, PartialEq)]
pub(crate) struct File {
    pub(crate) source: String,
    pub(crate) version: Option<VersionPick>,
}

impl KnownType for File {
    const NAME: &'static str = "file";
    const FIELDS: &'static [&'static str] = &["version", "prerelease", "frozen"];

    fn infer(_source: &str) -> bool {
        false
    }

    fn check(
        source: &str,
        declaration: &Declaration,
        problems: &mut Vec<String>,
    ) -> Option<SourceType> {
        Some(SourceType::File(File {
            source: source.to_owned(),
            version: check_url_version(source, declaration, problems),
        }))
    }
}
