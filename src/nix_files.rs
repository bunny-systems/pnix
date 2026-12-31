use std::fs;
use std::path::Path;

const FILES: [(&str, &str); 6] = [
    ("default.nix", include_str!("../nix/default.nix")),
    ("eval/date.nix", include_str!("../nix/eval/date.nix")),
    ("eval/fetch.nix", include_str!("../nix/eval/fetch.nix")),
    ("eval/lock.nix", include_str!("../nix/eval/lock.nix")),
    ("eval/patch.nix", include_str!("../nix/eval/patch.nix")),
    ("eval/source.nix", include_str!("../nix/eval/source.nix")),
];

pub(crate) fn write(folder: &Path) -> Result<(), String> {
    fs::create_dir_all(folder.join("eval"))
        .map_err(|error| format!("could not create `{}`: {error}", folder.display()))?;
    for (name, content) in FILES {
        let file = folder.join(name);
        fs::write(&file, content)
            .map_err(|error| format!("could not write `{}`: {error}", file.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::*;
    use crate::collect::collect;
    use crate::lock::Lock;
    use crate::nix;
    use crate::test_repo::TestRepo;
    use crate::test_server::TestServer;
    use crate::update::update;

    const LOCK: &str = ".pnix/pins.lock.json";

    fn lock(repo: &TestRepo, pins: &str) -> Lock {
        let project = Path::new(repo.url());
        fs::write(project.join("pins.nix"), format!("{{ {pins} }}")).unwrap();
        let collected = collect(project).unwrap().collected;
        let empty = Lock::new(BTreeMap::new());
        let lock = update(&collected, &empty, project, false).unwrap().lock;
        write(&project.join(".pnix")).unwrap();
        lock.write(&project.join(LOCK)).unwrap();
        lock
    }

    fn evaluate(repo: &TestRepo, expression: &str) -> Result<Value, String> {
        evaluate_with(repo, "{ }", expression)
    }

    fn evaluate_with(repo: &TestRepo, arguments: &str, expression: &str) -> Result<Value, String> {
        let expression = format!(
            "let sources = import {}/.pnix {arguments}; in {expression}",
            repo.url()
        );
        nix::evaluate(&expression, &[], &[("experimental-features", "")])
            .map(|json| serde_json::from_str(&json).unwrap())
            .map_err(|error| error.join("\n"))
    }

    fn repo_with_foot(test: &str) -> TestRepo {
        let repo = TestRepo::new(test);
        fs::create_dir_all(Path::new(repo.url()).join("folder")).unwrap();
        fs::write(Path::new(repo.url()).join("folder/foot.nix"), "\"foot\"").unwrap();
        repo.git(&["add", "folder"]);
        repo.git(&["commit", "--quiet", "--message=foot"]);
        repo.git(&["tag", "v1.2"]);
        repo
    }

    #[test]
    fn every_kind_of_pin_can_be_imported() {
        let repo = repo_with_foot("nix-kinds");
        repo.git(&["archive", "--prefix=a/", "--output=foot.tar.gz", "HEAD"]);
        let url = format!("file://{}", repo.url());
        lock(
            &repo,
            &format!(
                r#"
                pins.archive.source = "{url}/foot.tar.gz";
                pins.archive.type = "archive";
                pins.file.source = "{url}/folder/foot.nix";
                pins.file.type = "file";
                pins.git.source = ./.;
                pins.git.type = "git";
                pins.path.source = ./folder;
                "#
            ),
        );
        assert_eq!(
            evaluate(
                &repo,
                r#"[
                    (import "${sources.archive}/folder/foot.nix")
                    (import sources.file)
                    (import "${sources.git}/folder/foot.nix")
                    (import "${sources.path}/foot.nix")
                    (import (sources.path + "/foot.nix"))
                ]"#
            ),
            Ok(json!(["foot", "foot", "foot", "foot", "foot"]))
        );
    }

    #[test]
    fn a_source_has_the_same_attributes_as_one_from_nix() {
        let repo = repo_with_foot("nix-source");
        lock(
            &repo,
            r#"
            pins.git = { source = ./.; type = "git"; version = "^1"; };
            pins.path.source = ./folder;
            "#,
        );
        let names = r#"[ "lastModified" "lastModifiedDate" "narHash" "rev" "shortRev" ]"#;
        let expression = format!(
            r#"
            let
              fromNix = builtins.fetchGit {{ url = {}; rev = "{}"; }};
              select = source: map (name: source.${{name}}) {names};
            in
            select sources.git == select fromNix
            "#,
            repo.url(),
            repo.commit()
        );
        assert_eq!(evaluate(&repo, &expression), Ok(json!(true)));
        assert_eq!(evaluate(&repo, "sources.git.version"), Ok(json!("1.2")));
        assert_eq!(
            evaluate(&repo, "builtins.attrNames sources.path"),
            Ok(json!(["outPath"]))
        );
    }

    #[test]
    fn a_downloaded_file_is_found_again_whatever_its_url() {
        let server = TestServer::new(&[]);
        let url = server.url("/compare/main...me%2Ffix.diff?raw=1");
        let repo = TestRepo::new("nix-file-name");
        lock(
            &repo,
            &format!(r#"pins.file = {{ source = "{url}"; type = "file"; }};"#),
        );
        let path = evaluate(&repo, "toString sources.file").unwrap();
        let path = path.as_str().unwrap();
        assert!(path.ends_with("-main...me-2Ffix.diff?raw=1"), "{path}");
    }

    const FAKE_NIXPKGS: &str = r#"
        { system, config, overlays }:
        {
          applyPatches = arguments: {
            overrideAttrs = change: {
              outPath = builtins.toJSON (arguments // change { } // {
                inherit system;
                patches = map builtins.readFile arguments.patches;
              });
            };
          };
        }
    "#;

    fn repo_with_patches(test: &str) -> TestRepo {
        let repo = TestRepo::new(test);
        let write = |file: &str, content: &str| {
            fs::write(Path::new(repo.url()).join(file), content).unwrap();
        };
        write("foot", "one\n");
        repo.git(&["add", "foot"]);
        repo.git(&["commit", "--quiet", "--message=foot"]);
        write("first fix.patch", &diff("one", "two"));
        write("second.diff", &diff("two", "three"));
        fs::create_dir_all(Path::new(repo.url()).join("nixpkgs")).unwrap();
        write("nixpkgs/default.nix", FAKE_NIXPKGS);
        repo
    }

    fn diff(from: &str, to: &str) -> String {
        format!("--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-{from}\n+{to}\n")
    }

    const PATCHED_PIN: &str = r#"pins.foot = {
        source = ./.;
        type = "git";
        patches = [ (./. + "/first fix.patch") ./second.diff ];
    };"#;

    #[test]
    fn patches_are_applied_like_the_lock_says() {
        let repo = repo_with_patches("nix-patches");
        let pins = format!("{PATCHED_PIN} pins.nixpkgs.source = ./nixpkgs;");
        let locked = &lock(&repo, &pins).pins["foot"].locked;

        let file = Path::new(repo.url()).join(LOCK);
        let url = format!(r#""url": "file://{}/second.diff""#, repo.url());
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains(r#""path": "./second.diff""#));
        fs::write(&file, text.replace(r#""path": "./second.diff""#, &url)).unwrap();

        let arguments = evaluate_with(
            &repo,
            r#"{ system = "some-system"; }"#,
            r#"
            let arguments = builtins.unsafeDiscardStringContext sources.foot.outPath;
            in removeAttrs (builtins.fromJSON arguments) [ "src" ]
            "#,
        );
        assert_eq!(
            arguments,
            Ok(json!({
                "name": "source",
                "patches": [diff("one", "two"), diff("two", "three")],
                "patchFlags": ["-p1", "--no-backup-if-mismatch"],
                "outputHashMode": "recursive",
                "outputHashAlgo": "sha256",
                "outputHash": locked.patched_hash,
                "allowSubstitutes": true,
                "system": "some-system",
            }))
        );
        assert_eq!(
            evaluate(&repo, "sources.foot.narHash"),
            Ok(json!(locked.patched_hash))
        );
    }

    #[test]
    fn all_follows_chooses_the_nixpkgs_for_patches() {
        let repo = repo_with_patches("nix-patches-nixpkgs");
        lock(
            &repo,
            &format!("{PATCHED_PIN} pins.unstable.source = ./nixpkgs;"),
        );
        let is_patched = |arguments: &str| {
            evaluate_with(&repo, arguments, "sources.foot.outPath").map(|path| path.is_string())
        };

        assert_eq!(
            is_patched(r#"{ allFollows.nixpkgs = "unstable"; }"#),
            Ok(true)
        );
        let source = format!("{{ allFollows.nixpkgs = {}/nixpkgs; }}", repo.url());
        assert_eq!(is_patched(&source), Ok(true));

        let error = is_patched("{ }").unwrap_err();
        assert!(error.contains("set `allFollows.nixpkgs`"), "{error}");
        let unpatched = evaluate(&repo, "sources.unstable.outPath");
        assert!(unpatched.is_ok(), "{unpatched:?}");
    }

    #[test]
    fn a_changed_patch_file_is_an_error() {
        let repo = repo_with_patches("nix-patches-changed");
        let pins = format!("{PATCHED_PIN} pins.nixpkgs.source = ./nixpkgs;");
        lock(&repo, &pins);
        assert!(evaluate(&repo, "sources.foot.outPath").is_ok());

        fs::write(
            Path::new(repo.url()).join("second.diff"),
            diff("two", "four"),
        )
        .unwrap();
        let error = evaluate(&repo, "sources.foot.outPath").unwrap_err();
        assert!(
            error.contains("`./second.diff` was changed, run `pnix update`"),
            "{error}"
        );
    }

    #[test]
    fn dates_are_written_like_flakes_do() {
        let repo = TestRepo::new("nix-dates");
        write(&Path::new(repo.url()).join(".pnix")).unwrap();
        for (seconds, date) in [
            (0_i64, "19700101000000"),
            (951_782_399, "20000228235959"),
            (951_782_400, "20000229000000"),
            (1_735_689_599, "20241231235959"),
            (1_797_460_341, "20261216223221"),
            (4_107_542_400, "21000301000000"),
        ] {
            let expression = format!("import {}/.pnix/eval/date.nix {seconds}", repo.url());
            assert_eq!(evaluate(&repo, &expression), Ok(json!(date)), "{seconds}");
        }
    }

    #[test]
    fn a_missing_or_foreign_lock_says_what_to_do() {
        let repo = TestRepo::new("nix-lock");
        let project = Path::new(repo.url());
        write(&project.join(".pnix")).unwrap();
        let error = evaluate(&repo, "sources.foot").unwrap_err();
        assert!(error.contains("run `pnix update`"), "{error}");

        fs::write(project.join(LOCK), r#"{ "schema": 5, "pins": { } }"#).unwrap();
        let error = evaluate(&repo, "sources.foot").unwrap_err();
        assert!(error.contains("run `pnix init`"), "{error}");
    }
}
