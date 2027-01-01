use super::{KnownType, SourceType, ends_with_any, is_url, is_web_url};
use crate::declaration::Declaration;
use crate::found::{Fetcher, Found};
use crate::redirect::lasting_url;
use crate::release::{NewestUrl, Release, newest_url};

const ENDINGS: [&str; 7] = [
    ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tar.xz", ".tar.zst", ".zip",
];

#[derive(Debug, PartialEq)]
pub(crate) struct Archive {
    pub(crate) source: String,
    pub(crate) release: Option<Release>,
}

impl Archive {
    pub(crate) fn look_up(&self) -> Result<Found, String> {
        let NewestUrl {
            url,
            version,
            newer_prerelease,
        } = newest_url(&self.source, self.release.as_ref())?;
        Ok(Found {
            fetcher: Fetcher::FetchTarball {
                url: lasting_url(&url)?,
            },
            commit: None,
            version,
            newer_prerelease,
        })
    }
}

impl KnownType for Archive {
    const NAME: &'static str = "archive";
    const FIELDS: &'static [&'static str] = &[
        "version",
        "prerelease",
        "frozen",
        "flake",
        "dir",
        "follows",
        "excludeFollows",
        "patches",
    ];

    fn infer(source: &str) -> bool {
        is_web_url(source) && ends_with_any(source, &ENDINGS)
    }

    fn check(
        source: &str,
        declaration: &Declaration,
        problems: &mut Vec<String>,
    ) -> Option<SourceType> {
        if !is_url(source) {
            problems.push("type `archive` needs a url like `https://…`".to_owned());
            return None;
        }
        Some(SourceType::Archive(Archive {
            source: source.to_owned(),
            release: Release::check(source, declaration, problems),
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
