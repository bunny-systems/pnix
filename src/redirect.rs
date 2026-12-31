use std::process::Command;

const MOST_REDIRECTS: usize = 10;

pub(crate) fn lasting_url(declared: &str) -> Result<String, String> {
    let mut lasting = declared.to_owned();
    let mut current = declared.to_owned();

    for _ in 0..MOST_REDIRECTS {
        let Some(next) = next_url(&current)? else {
            return Ok(lasting);
        };
        if !next.contains('?') {
            lasting.clone_from(&next);
        }
        current = next;
    }
    Err(format!("`{declared}` redirects too often"))
}

fn next_url(url: &str) -> Result<Option<String>, String> {
    let output = Command::new("curl")
        .args(["--silent", "--show-error", "--head", "--no-location"])
        .args(["--globoff", "--max-time", "60", "--output", "/dev/null"])
        .args(["--write-out", "%{redirect_url}", "--url", url])
        .output()
        .map_err(|error| format!("could not run `curl`: {error}"))?;

    if output.status.success() {
        let next = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok(Some(next).filter(|next| !next.is_empty()))
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::TestServer;

    #[test]
    fn a_channel_becomes_the_release_it_points_to() {
        let server = TestServer::new(&[("/channel", "/moved"), ("/moved", "/release-1.tar.xz")]);
        assert_eq!(
            lasting_url(&server.url("/channel")),
            Ok(server.url("/release-1.tar.xz"))
        );
    }

    #[test]
    fn a_temporary_url_is_never_kept() {
        let server = TestServer::new(&[
            ("/latest", "/v1/foo.zip"),
            ("/v1/foo.zip", "/storage/foo?expires=1"),
        ]);
        for declared in ["/latest", "/v1/foo.zip"] {
            assert_eq!(
                lasting_url(&server.url(declared)),
                Ok(server.url("/v1/foo.zip"))
            );
        }
    }

    #[test]
    fn a_declared_url_without_redirects_stays() {
        let server = TestServer::new(&[]);
        for declared in ["/foo.zip", "/foo.zip?raw=1", "/foo-[1].zip"] {
            let url = server.url(declared);
            assert_eq!(lasting_url(&url), Ok(url.clone()));
        }
    }

    #[test]
    fn a_circle_of_redirects_is_an_error() {
        let server = TestServer::new(&[("/a", "/b"), ("/b", "/a")]);
        let url = server.url("/a");
        assert_eq!(
            lasting_url(&url),
            Err(format!("`{url}` redirects too often"))
        );
    }

    #[test]
    fn an_unreachable_server_is_an_error() {
        let error = lasting_url("http://127.0.0.1:1/foo.zip").unwrap_err();
        assert!(error.contains("127.0.0.1"), "{error}");
    }
}
