use super::{KnownType, SourceType};
use crate::declaration::Declaration;
use crate::found::{Fetcher, Found};
use crate::redirect::lasting_url;
use crate::release::{Release, newest_url};

#[derive(Debug, PartialEq)]
pub(crate) struct File {
    pub(crate) source: String,
    pub(crate) release: Option<Release>,
}

impl File {
    pub(crate) fn look_up(&self) -> Result<Found, String> {
        let (url, version) = newest_url(&self.source, self.release.as_ref())?;
        Ok(Found {
            fetcher: Fetcher::FetchUrl {
                url: lasting_url(&url)?,
            },
            commit: None,
            version,
        })
    }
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
            release: Release::check(source, declaration, problems),
        }))
    }
}
