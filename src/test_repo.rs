use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub(crate) struct TestRepo {
    folder: PathBuf,
}

impl TestRepo {
    pub(crate) fn new(test: &str) -> TestRepo {
        let folder = std::env::temp_dir().join(format!("pnix-{test}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let repo = TestRepo { folder };
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=one"]);
        repo.git(&["tag", "--annotate", "--message=first", "v1.0"]);
        repo
    }

    pub(crate) fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.folder)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["-c", "user.name=pnix", "-c", "user.email=pnix@invalid"])
            .args(arguments)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    pub(crate) fn commit(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    pub(crate) fn url(&self) -> &str {
        self.folder.to_str().unwrap()
    }
}

impl Drop for TestRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}
