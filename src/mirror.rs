use crate::declaration::Declaration;
use crate::download::download;
use crate::found::Fetcher;
use crate::lock::Locked;
use crate::source_type::SourceType;

// Nix looks for content by its hash, so it does not matter where it came from.
pub(crate) fn download_from(mirror: &str, locked: &Locked) -> Result<(), String> {
    let (Fetcher::FetchTarball { .. }, Some(hash)) = (&locked.fetch.fetcher, &locked.fetch.hash)
    else {
        return Err("only a pin that is downloaded as an archive can use a mirror".to_owned());
    };

    let source_type = match locked.commit {
        Some(_) => "git",
        None => "archive",
    };
    let declaration = Declaration {
        source: Some(mirror.to_owned()),
        r#type: Some(source_type.to_owned()),
        commit: locked.commit.clone(),
        ..Declaration::default()
    };
    let mut problems = Vec::new();
    let source = SourceType::check(&declaration, &mut problems)
        .filter(|_| problems.is_empty())
        .ok_or_else(|| problems.join("\n"))?;

    let downloaded = download(&source.look_up()?.fetcher)?
        .ok_or_else(|| format!("`{mirror}` was not downloaded"))?;
    if downloaded.hash == *hash {
        Ok(())
    } else {
        Err(format!("`{mirror}` has other content than the lock"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::lock::Fetch;
    use crate::test_repo::TestRepo;

    #[test]
    fn only_the_same_content_is_accepted() {
        let repo = TestRepo::new("mirror");
        fs::write(format!("{}/foot", repo.url()), "foot").unwrap();
        repo.git(&["add", "foot"]);
        repo.git(&["commit", "--quiet", "--message=foot"]);
        let commit = repo.commit();
        let fetcher = Fetcher::FetchGit {
            url: repo.url().to_owned(),
            commit: commit.clone(),
            submodules: false,
        };
        let hash = download(&fetcher).unwrap().unwrap().hash;

        let locked = |fetcher: Fetcher, hash: &str, commit: &str| Locked {
            fetch: Fetch {
                fetcher,
                hash: Some(hash.to_owned()),
            },
            commit: Some(commit.to_owned()),
            version: None,
            date: None,
            patches: Vec::new(),
            patched_hash: None,
        };
        let archive = || Fetcher::FetchTarball {
            url: "https://foot.invalid/foot.tar.gz".to_owned(),
        };
        let mirror = repo.url();
        assert_eq!(
            download_from(mirror, &locked(archive(), &hash, &commit)),
            Ok(())
        );
        assert_eq!(
            download_from(mirror, &locked(archive(), "sha256-other", &commit)),
            Err(format!("`{mirror}` has other content than the lock"))
        );
        let missing = "0".repeat(40);
        assert!(download_from(mirror, &locked(archive(), &hash, &missing)).is_err());
        assert!(download_from(mirror, &locked(fetcher, &hash, &commit)).is_err());
    }
}
