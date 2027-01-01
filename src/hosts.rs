struct Host {
    name: &'static str,
    has_subgroups: bool,
    archive_url: fn(repo: &str, commit: &str) -> String,
    compare_path: Option<&'static str>,
}

const HOSTS: [Host; 5] = [
    Host {
        name: "github.com",
        has_subgroups: false,
        archive_url: common_archive_url,
        compare_path: Some("/compare/"),
    },
    Host {
        name: "codeberg.org",
        has_subgroups: false,
        archive_url: common_archive_url,
        compare_path: Some("/compare/"),
    },
    Host {
        name: "git.sr.ht",
        has_subgroups: false,
        archive_url: common_archive_url,
        compare_path: None,
    },
    Host {
        name: "tangled.org",
        has_subgroups: false,
        archive_url: common_archive_url,
        compare_path: None,
    },
    Host {
        name: "gitlab.com",
        has_subgroups: true,
        archive_url: gitlab_archive_url,
        compare_path: Some("/-/compare/"),
    },
];

pub(crate) fn is_repo(source: &str) -> bool {
    host_of(without_ending(source)).is_some()
}

pub(crate) fn archive_url(source: &str, commit: &str) -> Option<String> {
    let repo = without_ending(source);
    host_of(repo).map(|host| (host.archive_url)(repo, commit))
}

pub(crate) fn compare_url(source: &str, from: &str, to: &str) -> Option<String> {
    let repo = without_ending(source);
    let path = host_of(repo)?.compare_path?;
    Some(format!("{repo}{path}{from}...{to}"))
}

fn host_of(repo: &str) -> Option<&'static Host> {
    let (name, path) = repo.strip_prefix("https://")?.split_once('/')?;
    let host = HOSTS.iter().find(|host| host.name == name)?;

    let parts: Vec<&str> = path.split('/').collect();
    let is_repo = if host.has_subgroups {
        parts.len() >= 2 && !parts.contains(&"-")
    } else {
        parts.len() == 2
    };
    (is_repo && !parts.contains(&"")).then_some(host)
}

fn without_ending(source: &str) -> &str {
    let source = source.trim_end_matches('/');
    source.strip_suffix(".git").unwrap_or(source)
}

fn common_archive_url(repo: &str, commit: &str) -> String {
    format!("{repo}/archive/{commit}.tar.gz")
}

fn gitlab_archive_url(repo: &str, commit: &str) -> String {
    let name = repo.rsplit('/').next().unwrap_or(repo);
    format!("{repo}/-/archive/{commit}/{name}-{commit}.tar.gz")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_host_has_an_archive_url() {
        for (source, url) in [
            (
                "https://github.com/hyprwm/Hyprland",
                "https://github.com/hyprwm/Hyprland/archive/c0.tar.gz",
            ),
            (
                "https://github.com/hyprwm/Hyprland.git",
                "https://github.com/hyprwm/Hyprland/archive/c0.tar.gz",
            ),
            (
                "https://codeberg.org/dnkl/foot/",
                "https://codeberg.org/dnkl/foot/archive/c0.tar.gz",
            ),
            (
                "https://git.sr.ht/~sircmpwn/scdoc",
                "https://git.sr.ht/~sircmpwn/scdoc/archive/c0.tar.gz",
            ),
            (
                "https://tangled.org/tangled.org/core",
                "https://tangled.org/tangled.org/core/archive/c0.tar.gz",
            ),
            (
                "https://gitlab.com/gitlab-org/cli",
                "https://gitlab.com/gitlab-org/cli/-/archive/c0/cli-c0.tar.gz",
            ),
            (
                "https://gitlab.com/group/subgroup/project",
                "https://gitlab.com/group/subgroup/project/-/archive/c0/project-c0.tar.gz",
            ),
        ] {
            assert!(is_repo(source), "{source}");
            assert_eq!(archive_url(source, "c0").as_deref(), Some(url), "{source}");
        }
    }

    #[test]
    fn anything_else_has_none() {
        for source in [
            "https://example.org/a/b",
            "https://github.com",
            "https://github.com/hyprwm",
            "https://github.com/hyprwm/",
            "https://github.com//Hyprland",
            "https://github.com/hyprwm/Hyprland/pull/12",
            "https://gitlab.com/gitlab-org/cli/-/tree/main",
            "https://github.com.example.org/a/b",
            "git@github.com:hyprwm/Hyprland",
            "/home/me/Hyprland",
        ] {
            assert!(!is_repo(source), "{source}");
            assert_eq!(archive_url(source, "c0"), None, "{source}");
        }
    }

    #[test]
    fn some_hosts_have_a_page_that_compares_commits() {
        assert_eq!(
            compare_url("https://github.com/foo/bar.git", "a", "b").as_deref(),
            Some("https://github.com/foo/bar/compare/a...b")
        );
        assert_eq!(
            compare_url("https://gitlab.com/foo/bar/baz", "a", "b").as_deref(),
            Some("https://gitlab.com/foo/bar/baz/-/compare/a...b")
        );
        assert_eq!(compare_url("https://git.sr.ht/~foo/bar", "a", "b"), None);
        assert_eq!(compare_url("https://example.org/foo/bar", "a", "b"), None);
    }
}
