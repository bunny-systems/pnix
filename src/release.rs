use crate::declaration::Declaration;
use crate::remote::list_tags;
use crate::version::{Newest, VersionPick};

const PLACEHOLDER: &str = "{version}";

#[derive(Debug, PartialEq)]
pub(crate) struct Release {
    repo: String,
    before_version: String,
    after_version: String,
    version_pick: VersionPick,
}

impl Release {
    pub(crate) fn check(
        source: &str,
        declaration: &Declaration,
        problems: &mut Vec<String>,
    ) -> Option<Release> {
        let range = match (source.contains(PLACEHOLDER), &declaration.version) {
            (true, Some(range)) => range,
            (false, None) => return None,
            (false, Some(_)) => {
                problems.push("`version` needs `{version}` in `source`".to_owned());
                return None;
            }
            (true, None) => {
                problems.push("`{version}` in `source` needs `version`".to_owned());
                return None;
            }
        };

        let prerelease = declaration.prerelease.unwrap_or_default();
        let version_pick = VersionPick::check(range, prerelease, problems);
        let Some((repo, before_version, after_version)) = repo_and_tag(source) else {
            problems.push(
                "`{version}` only works in a release url like \
                 `<repo>/releases/download/v{version}/<file>`"
                    .to_owned(),
            );
            return None;
        };
        Some(Release {
            repo: repo.to_owned(),
            before_version: before_version.to_owned(),
            after_version: after_version.to_owned(),
            version_pick: version_pick?,
        })
    }

    fn find_newest(&self) -> Result<Newest<()>, String> {
        let tags = list_tags(&self.repo)?;
        let versions = tags.keys().filter_map(|tag| {
            let version = tag
                .strip_prefix(&self.before_version)?
                .strip_suffix(&self.after_version)?;
            Some((version, ()))
        });
        self.version_pick.newest(versions)
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct NewestUrl {
    pub(crate) url: String,
    pub(crate) version: Option<String>,
    pub(crate) newer_prerelease: Option<String>,
}

pub(crate) fn newest_url(source: &str, release: Option<&Release>) -> Result<NewestUrl, String> {
    let Some(release) = release else {
        return Ok(NewestUrl {
            url: source.to_owned(),
            version: None,
            newer_prerelease: None,
        });
    };
    let newest = release.find_newest()?;
    Ok(NewestUrl {
        url: source.replace(PLACEHOLDER, &newest.version),
        version: Some(newest.version),
        newer_prerelease: newest.newer_prerelease,
    })
}

fn repo_and_tag(source: &str) -> Option<(&str, &str, &str)> {
    let (repo, tag) = if let Some((repo, rest)) = source.split_once("/-/releases/") {
        (repo, rest.split_once("/downloads/")?.0)
    } else {
        let (repo, rest) = source.split_once("/releases/download/")?;
        (repo, rest.split_once('/')?.0)
    };
    let (before_version, after_version) = tag.split_once(PLACEHOLDER)?;
    Some((repo, before_version, after_version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TestRepo;

    fn check(source: &str, version: &str) -> (Option<Release>, Vec<String>) {
        let declaration = serde_json::from_str(&format!(r#"{{ {version} }}"#)).unwrap();
        let mut problems = Vec::new();
        let release = Release::check(source, &declaration, &mut problems);
        (release, problems)
    }

    #[test]
    fn the_repo_and_the_tag_are_read_from_the_url() {
        for (source, parts) in [
            (
                "https://github.com/a/b/releases/download/unzip-v{version}/unzip-{version}.zip",
                ("https://github.com/a/b", "unzip-v", ""),
            ),
            (
                "https://git.example.org/a/b/releases/download/{version}-stable/b.zip",
                ("https://git.example.org/a/b", "", "-stable"),
            ),
            (
                "https://gitlab.com/a/b/c/-/releases/v{version}/downloads/bin/c.tar.gz",
                ("https://gitlab.com/a/b/c", "v", ""),
            ),
        ] {
            assert_eq!(repo_and_tag(source), Some(parts), "{source}");
        }
    }

    #[test]
    fn any_other_url_with_a_version_is_a_problem() {
        for source in [
            "https://example.org/foot-{version}.zip",
            "https://github.com/a/b/releases/download/latest/b-{version}.zip",
            "https://github.com/a/b/archive/v{version}.tar.gz",
        ] {
            let (release, problems) = check(source, r#""version": "^1""#);
            assert_eq!(release, None);
            assert_eq!(problems.len(), 1, "{source}");
            assert!(problems[0].contains("only works in a release url"));
        }
    }

    #[test]
    fn version_and_its_place_in_the_url_need_each_other() {
        assert_eq!(check("https://example.org/foot.zip", ""), (None, vec![]));
        assert_eq!(
            check("https://example.org/foot.zip", r#""version": "^2""#).1,
            ["`version` needs `{version}` in `source`"]
        );
        assert_eq!(
            check("https://example.org/foot-{version}.zip", "").1,
            ["`{version}` in `source` needs `version`"]
        );
    }

    #[test]
    fn only_tags_of_the_same_project_count() {
        let repo = TestRepo::new("release");
        for tag in ["unzip-v2.0.0", "unzip-v2.1.0", "draw-io-v2.2.0"] {
            repo.git(&["tag", tag]);
        }
        let source = format!(
            "{}/releases/download/unzip-v{{version}}/unzip-{{version}}.zip",
            repo.url()
        );

        let (release, _) = check(&source, r#""version": "^2""#);
        assert_eq!(
            newest_url(&source, release.as_ref()),
            Ok(NewestUrl {
                url: format!(
                    "{}/releases/download/unzip-v2.1.0/unzip-2.1.0.zip",
                    repo.url()
                ),
                version: Some("2.1.0".to_owned()),
                newer_prerelease: None,
            })
        );

        let (release, _) = check(&source, r#""version": "^3""#);
        assert_eq!(
            newest_url(&source, release.as_ref()),
            Err("no tag matches `^3`".to_owned())
        );
    }
}
