use serde::Deserialize;
use serde_json::json;

use crate::found::Fetcher;
use crate::nix;

const DOWNLOAD_NIX: &str = include_str!("download.nix");

#[derive(Debug, PartialEq, Deserialize)]
pub(crate) struct Downloaded {
    pub(crate) hash: String,
    pub(crate) date: Option<i64>,
}

pub(crate) fn download(fetcher: &Fetcher) -> Result<Option<Downloaded>, String> {
    let (kind, arguments) = match fetcher {
        Fetcher::FetchTarball { url } => ("fetchTarball", json!({ "url": url })),
        Fetcher::FetchUrl { url } => ("fetchurl", json!({ "url": url })),
        Fetcher::FetchGit {
            url,
            commit,
            submodules,
        } => (
            "fetchGit",
            json!({ "url": url, "rev": commit, "submodules": submodules }),
        ),
        Fetcher::Path { .. } => return Ok(None),
    };

    let answer = nix::evaluate(
        DOWNLOAD_NIX,
        &[
            ("kind", kind.as_ref()),
            ("arguments", arguments.to_string().as_ref()),
        ],
        &[
            ("experimental-features", "fetch-tree"),
            ("tarball-ttl", "0"),
        ],
    )
    .map_err(|error| error.join("\n"))?;

    let mut downloaded: Downloaded = serde_json::from_str(&answer)
        .map_err(|error| format!("could not read the answer from Nix: {error}"))?;
    if is_zip(fetcher) {
        downloaded.date = None;
    }
    Ok(Some(downloaded))
}

fn is_zip(fetcher: &Fetcher) -> bool {
    matches!(fetcher, Fetcher::FetchTarball { url } if url.ends_with(".zip"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::test_repo::TestRepo;

    fn repo_with_a_file(test: &str) -> TestRepo {
        let repo = TestRepo::new(test);
        fs::write(format!("{}/hello", repo.url()), "hello").unwrap();
        repo.git(&["add", "hello"]);
        repo.git(&["commit", "--quiet", "--message=hello"]);
        repo
    }

    #[test]
    fn an_archive_and_a_clone_of_a_commit_are_the_same() {
        let repo = repo_with_a_file("download");
        let date = repo.git(&["log", "-1", "--format=%ct"]).parse().unwrap();
        repo.git(&["archive", "--prefix=a/", "--output=a.tar.gz", "HEAD"]);

        let archive = download(&Fetcher::FetchTarball {
            url: format!("file://{}/a.tar.gz", repo.url()),
        });
        let clone = download(&Fetcher::FetchGit {
            url: repo.url().to_owned(),
            commit: repo.commit(),
            submodules: false,
        });
        assert_eq!(archive, clone);
        assert_eq!(archive.unwrap().unwrap().date, Some(date));
    }

    #[test]
    fn a_file_has_the_hash_of_its_content_and_no_date() {
        let repo = repo_with_a_file("download-file");
        assert_eq!(
            download(&Fetcher::FetchUrl {
                url: format!("file://{}/hello", repo.url()),
            }),
            Ok(Some(Downloaded {
                hash: "sha256-LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ=".to_owned(),
                date: None,
            }))
        );
    }

    #[test]
    fn a_path_is_not_downloaded() {
        let path = "/home/me/foot".into();
        assert_eq!(download(&Fetcher::Path { path }), Ok(None));
    }

    #[test]
    fn a_failed_download_says_why() {
        let url = "file:///does/not/exist.tar.gz".to_owned();
        let error = download(&Fetcher::FetchTarball { url }).unwrap_err();
        assert!(error.contains("/does/not/exist.tar.gz"), "{error}");
    }
}
