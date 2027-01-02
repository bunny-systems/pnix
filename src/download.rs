use std::path::PathBuf;

use serde::Deserialize;

use crate::found::Fetcher;
use crate::nix;
use crate::program::Answer;

const DOWNLOAD_NIX: &str = include_str!("download.nix");

// Archives without a real date often say 1970 or 1980.
pub(crate) const YEAR_2000: i64 = 946_684_800;

#[derive(Debug, PartialEq)]
pub(crate) struct Downloaded {
    pub(crate) path: PathBuf,
    pub(crate) hash: String,
    pub(crate) date: Option<i64>,
}

#[derive(Deserialize)]
struct FromNix {
    path: PathBuf,
    hash: Option<String>,
    date: Option<i64>,
}

pub(crate) fn download(fetcher: &Fetcher) -> Result<Option<Downloaded>, String> {
    if matches!(fetcher, Fetcher::Path { .. }) {
        return Ok(None);
    }

    let fetcher_text = serde_json::to_string(fetcher)
        .map_err(|error| format!("could not pass the source to Nix: {error}"))?;
    let Answer { text, warnings } = nix::evaluate_with_warnings(
        DOWNLOAD_NIX,
        &[("fetcher", fetcher_text.as_ref())],
        &[
            // Lix only has `fetchTree` together with flakes.
            ("extra-experimental-features", "fetch-tree flakes"),
            ("tarball-ttl", "0"),
        ],
    )
    .map_err(|error| error.join("\n"))?;
    if let Some(reason) = why_not_reachable(&warnings) {
        return Err(reason);
    }

    let FromNix { path, hash, date } = serde_json::from_str(&text)
        .map_err(|error| format!("could not read the answer from Nix: {error}"))?;
    let hash = match hash {
        Some(hash) => hash,
        None => nix::hash_download(&path)?,
    };
    Ok(Some(Downloaded {
        path,
        hash,
        date: date.filter(|date| *date >= YEAR_2000 && !is_zip(fetcher)),
    }))
}

// Nix then uses the file from the last time, without an error.
fn why_not_reachable(warnings: &str) -> Option<String> {
    let (warnings, _) = warnings.split_once("; using cached version")?;
    let warnings = nix::without_page(warnings);
    let reason = warnings
        .rsplit_once("warning: ")
        .map_or(warnings, |(_, reason)| reason);
    Some(reason.trim_start_matches("error: ").to_owned())
}

fn is_zip(fetcher: &Fetcher) -> bool {
    matches!(fetcher, Fetcher::FetchTarball { url } if url.ends_with(".zip"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::temp_folder::TempFolder;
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
    fn the_nix_files_download_as_little_of_a_repo() {
        let fetch_nix = include_str!("../nix/eval/fetch.nix");
        let is_shallow = |version: &str| {
            let expression = format!(
                r#"
                let
                  nix = builtins;
                in
                let
                  builtins = nix // {{
                    nixVersion = "{version}";
                    fetchGit = arguments: {{
                      outPath = arguments.shallow;
                      narHash = null;
                    }};
                  }};
                  fetcher = {{
                    kind = "fetchGit";
                    url = "https://example.org/foot";
                    rev = "fb9a580";
                    submodules = true;
                  }};
                in
                [
                  (({DOWNLOAD_NIX}) {{ fetcher = builtins.toJSON fetcher; }}).path
                  (({fetch_nix}) {{ project = /.; }} (fetcher // {{ hash = null; }}))
                ]
                "#
            );
            nix::evaluate(&expression, &[], &[]).unwrap()
        };
        assert_eq!(is_shallow("2.19.7").trim(), "[false,false]");
        assert_eq!(is_shallow("2.20.0").trim(), "[true,true]");
    }

    #[test]
    fn a_placeholder_date_is_left_out() {
        let repo = repo_with_a_file("download-date");
        repo.git(&[
            "archive",
            "--prefix=a/",
            "--mtime=1980-01-01",
            "--output=a.tar.gz",
            "HEAD",
        ]);
        let url = format!("file://{}/a.tar.gz", repo.url());
        let downloaded = download(&Fetcher::FetchTarball { url }).unwrap().unwrap();
        assert_eq!(downloaded.date, None);
    }

    #[test]
    fn a_file_has_the_hash_of_its_content_and_no_date() {
        let repo = repo_with_a_file("download-file");
        let url = format!("file://{}/hello", repo.url());
        let downloaded = download(&Fetcher::FetchUrl { url }).unwrap().unwrap();
        assert_eq!(
            downloaded.hash,
            "sha256-LPJNul+wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ="
        );
        assert_eq!(downloaded.date, None);
        assert_eq!(fs::read_to_string(downloaded.path).unwrap(), "hello");
    }

    #[test]
    fn the_page_of_a_server_is_not_part_of_the_reason() {
        let page = "\n\nresponse body:\n\n<html>\nwarning: gone\n</html>";
        for (warning, reason) in [
            ("warning: HTTP error 404".to_owned(), "HTTP error 404"),
            (format!("warning: HTTP error 404{page}"), "HTTP error 404"),
            (
                format!("warning: unknown setting\nwarning: error: HTTP error 404{page}"),
                "HTTP error 404",
            ),
        ] {
            let warnings = format!("{warning}; using cached version\n");
            assert_eq!(why_not_reachable(&warnings).as_deref(), Some(reason));
        }
        assert_eq!(why_not_reachable("warning: unknown setting\n"), None);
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

    #[test]
    fn an_old_copy_is_not_used_if_the_file_is_gone() {
        let folder = TempFolder::new().unwrap();
        let file = folder.path().join("fix.diff");
        fs::write(&file, format!("{}", file.display())).unwrap();
        let fetcher = Fetcher::FetchUrl {
            url: format!("file://{}", file.display()),
        };
        assert!(download(&fetcher).is_ok());

        fs::remove_file(&file).unwrap();
        let error = download(&fetcher).unwrap_err();
        assert!(error.contains("fix.diff"), "{error}");
    }
}
