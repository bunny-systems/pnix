use std::path::Path;
use std::{fs, io};

const OUR_HEADERS: [&str; 2] = ["# Written by pnix", "# pnix-managed."];

const FILES: [(&str, &str); 12] = [
    ("default.nix", include_str!("../nix/default.nix")),
    ("eval/date.nix", include_str!("../nix/eval/date.nix")),
    ("eval/fetch.nix", include_str!("../nix/eval/fetch.nix")),
    ("eval/flake.nix", include_str!("../nix/eval/flake.nix")),
    (
        "eval/flake-input.nix",
        include_str!("../nix/eval/flake-input.nix"),
    ),
    (
        "eval/flake-lock.nix",
        include_str!("../nix/eval/flake-lock.nix"),
    ),
    ("eval/follows.nix", include_str!("../nix/eval/follows.nix")),
    ("eval/lock.nix", include_str!("../nix/eval/lock.nix")),
    (
        "eval/override.nix",
        include_str!("../nix/eval/override.nix"),
    ),
    ("eval/patch.nix", include_str!("../nix/eval/patch.nix")),
    ("eval/project.nix", include_str!("../nix/eval/project.nix")),
    ("eval/source.nix", include_str!("../nix/eval/source.nix")),
];

// The only file that knows the format of the lock.
const READS_THE_LOCK: &str = "eval/lock.nix";

#[derive(Debug, PartialEq)]
pub(crate) enum State {
    Missing,
    DoesNotFit,
    Outdated,
    Current,
}

pub(crate) fn state(folder: &Path) -> State {
    let is_current = |(name, content): &(&str, &str)| {
        fs::read_to_string(folder.join(name)).is_ok_and(|found| found == *content)
    };
    if !folder.join("default.nix").exists() {
        State::Missing
    } else if FILES.iter().all(is_current) {
        State::Current
    } else if FILES
        .iter()
        .filter(|(name, _)| *name == READS_THE_LOCK)
        .all(is_current)
    {
        State::Outdated
    } else {
        State::DoesNotFit
    }
}

pub(crate) fn write(folder: &Path) -> Result<(), String> {
    fs::create_dir_all(folder.join("eval"))
        .map_err(|error| format!("could not create `{}`: {error}", folder.display()))?;
    for (name, content) in FILES {
        let file = folder.join(name);
        fs::write(&file, content)
            .map_err(|error| format!("could not write `{}`: {error}", file.display()))?;
    }
    remove_old_files(&folder.join("eval"))
        .map_err(|error| format!("could not clean up `{}`: {error}", folder.display()))
}

fn remove_old_files(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let file = entry?.path();
        let is_used = FILES.iter().any(|(name, _)| file.ends_with(name));
        let is_ours = || {
            fs::read_to_string(&file)
                .is_ok_and(|text| OUR_HEADERS.iter().any(|header| text.starts_with(header)))
        };
        if !is_used && is_ours() {
            fs::remove_file(&file)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::temp_folder::TempFolder;
    use std::collections::BTreeMap;
    use std::process::Command;

    use serde_json::{Value, json};

    use std::sync::mpsc;

    use super::*;
    use crate::collect::collect;
    use crate::lock::Lock;
    use crate::nix;
    use crate::select::Selection;
    use crate::test_repo::TestRepo;
    use crate::test_server::TestServer;
    use crate::update::{Action, update};

    const LOCK: &str = ".pnix/pins.lock.json";

    fn lock(repo: &TestRepo, pins: &str) -> Lock {
        let project = Path::new(repo.url());
        fs::write(project.join("pins.nix"), format!("{{ {pins} }}")).unwrap();
        let collected = collect(project).unwrap().collected;
        let empty = Lock::new(BTreeMap::new());
        let lock = update(
            &collected,
            &empty,
            project,
            &Selection::Everything,
            Action::Update,
            &mpsc::channel().0,
        )
        .unwrap()
        .lock;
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
            Ok(json!(["outPath", "sources"]))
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
        flake = false;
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
    fn merged_patches_are_not_applied() {
        let repo = repo_with_patches("nix-patches-merged");
        let pins = format!("{PATCHED_PIN} pins.nixpkgs.source = ./nixpkgs;");
        let source = lock(&repo, &pins).pins["foot"].locked.fetch.hash.clone();

        fs::write(Path::new(repo.url()).join("foot"), "two\n").unwrap();
        repo.git(&["commit", "--quiet", "--all", "--message=merged"]);
        lock(&repo, &pins);
        let patches = "(builtins.fromJSON
            (builtins.unsafeDiscardStringContext sources.foot.outPath)).patches";
        assert_eq!(evaluate(&repo, patches), Ok(json!([diff("two", "three")])));

        let only_merged = pins.replace("./second.diff", "");
        let all_merged = lock(&repo, &only_merged).pins["foot"].locked.clone();
        assert_ne!(all_merged.fetch.hash, source);
        assert_eq!(
            evaluate(&repo, "builtins.readFile (sources.foot + \"/foot\")"),
            Ok(json!("two\n"))
        );
        assert_eq!(
            evaluate(&repo, "sources.foot.narHash"),
            Ok(json!(all_merged.fetch.hash))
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

    fn write_files(folder: &Path, files: &[(&str, &str)]) {
        for (name, content) in files {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
    }

    fn nar_hash(folder: &Path) -> String {
        nix::hash_folder(folder).unwrap()
    }

    // A flake that shows what it was called with.
    const FLAKE: &str = r#"{
        inputs.tool.url = "github:foo/tool";
        outputs = inputs: { version = "from the flake"; seen = inputs; };
    }"#;

    #[test]
    fn a_flake_has_its_outputs_and_what_is_known_about_the_source() {
        let repo = TestRepo::new("nix-flake");
        write_files(
            Path::new(repo.url()),
            &[
                ("flake.nix", FLAKE),
                ("nix/flake.nix", "{ outputs = _: { dir = true; }; }"),
                ("empty/notes", ""),
            ],
        );
        repo.git(&["add", "."]);
        repo.git(&["commit", "--quiet", "--message=flake"]);
        let commit = repo.commit();
        let pins = r#"
            pins.foot = { source = ./.; type = "git"; };
            pins.plain = { source = ./.; type = "git"; flake = false; };
            pins.dir = { source = ./.; type = "git"; dir = "nix"; };
            pins.plainDir = { source = ./.; type = "git"; dir = "nix"; flake = false; };
            pins.wrong = { source = ./empty; flake = true; };
        "#;
        lock(&repo, pins);

        assert_eq!(
            evaluate(
                &repo,
                r#"with sources; {
                    inherit (foot) rev version;
                    type = foot._type;
                    self = foot.seen.self.rev;
                    samePath = foot.outPath == plain.outPath;
                    plain = plain ? outputs;
                    dir = dir.dir;
                    plainDir = plainDir.outPath == dir.outPath;
                    dirPath = dir.outPath == "${plain}/nix" && dir.sourceInfo.outPath == plain.outPath;
                }"#
            ),
            Ok(json!({
                "rev": commit,
                "version": "from the flake",
                "type": "flake",
                "self": commit,
                "samePath": true,
                "plain": false,
                "dir": true,
                "plainDir": true,
                "dirPath": true,
            }))
        );

        let error = evaluate(&repo, "sources.wrong.outputs").unwrap_err();
        assert!(error.contains("`wrong` has no `flake.nix`"), "{error}");
        let error = evaluate(&repo, "sources.foot.inputs.tool.outPath").unwrap_err();
        assert!(
            error.contains("the input `tool` of `foot` is not in its `flake.lock`"),
            "{error}"
        );
    }

    #[test]
    fn the_inputs_of_a_flake_come_from_its_lock() {
        let repo = TestRepo::new("nix-flake-lock");
        let folder = Path::new(repo.url());
        let tool = TestRepo::new("nix-flake-lock-tool");
        write_files(
            Path::new(tool.url()),
            &[
                ("sub/flake.nix", FLAKE),
                ("sub/near/flake.nix", FLAKE),
                ("secret", "left out of archives"),
                (".gitattributes", "secret export-ignore"),
            ],
        );
        tool.git(&["add", "."]);
        tool.git(&["commit", "--quiet", "--message=tool"]);
        let commit = tool.commit();
        let checkout = TempFolder::new().unwrap();
        let clone = checkout.path().join("clone");
        tool.git(&["clone", "--quiet", tool.url(), &clone.to_string_lossy()]);
        fs::remove_dir_all(clone.join(".git")).unwrap();
        let clone_hash = nar_hash(&clone);
        fs::remove_file(clone.join("secret")).unwrap();
        let exported_hash = nar_hash(&clone);

        // Nix cannot download it here, so it has to be in the store already.
        let single = checkout.path().join("source");
        fs::write(&single, "one file").unwrap();
        nix::store_folder(&single).unwrap();
        let flake_lock = json!({
            "version": 7,
            "root": "top",
            "nodes": {
                "top": { "inputs": {
                    "tool": "tool", "file": "file", "same": ["tool"], "me": [],
                    "deep": ["tool", "near"], "odd": "odd",
                    "exported": "exported",
                } },
                "tool": {
                    "inputs": { "near": "near", "top": [], "tool": ["file"] },
                    "locked": {
                        "type": "git", "url": format!("file://{}", tool.url()), "rev": commit,
                        "revCount": 7, "dir": "sub", "lastModified": 86400, "narHash": clone_hash,
                    },
                },
                "near": {
                    "parent": ["tool"],
                    "inputs": {},
                    "locked": { "type": "path", "path": "./near" },
                },
                "file": {
                    "flake": false,
                    "locked": {
                        "type": "file", "url": "https://foot.invalid/file",
                        "narHash": nar_hash(&single),
                    },
                },
                "exported": {
                    "flake": false,
                    "locked": {
                        "type": "git", "url": format!("file://{}", tool.url()), "rev": commit,
                        "exportIgnore": true, "narHash": exported_hash,
                    },
                },
                "odd": { "locked": { "type": "mercurial", "narHash": "" } },
            },
        });
        write_files(
            folder,
            &[
                ("flake/flake.nix", FLAKE),
                ("flake/flake.lock", &flake_lock.to_string()),
            ],
        );
        lock(&repo, "pins.foot.source = ./flake;");

        assert_eq!(
            evaluate(
                &repo,
                r#"let inherit (sources.foot) inputs; in {
                    file = builtins.readFile inputs.file;
                    tool = { inherit (inputs.tool) rev revCount lastModifiedDate; };
                    toolPath = inputs.tool.outPath == "${inputs.tool.sourceInfo}/sub";
                    hasSecret = map (input: builtins.pathExists "${input}/secret") [
                      inputs.tool.sourceInfo
                      inputs.exported
                    ];
                    same = inputs.same.outPath == inputs.tool.outPath;
                    me = inputs.me.outPath == sources.foot.outPath && inputs.tool.inputs.top.seen ? file;
                    near = inputs.deep.outPath == "${inputs.tool}/./near" && inputs.deep._type == "flake";
                    follows = builtins.readFile inputs.tool.inputs.tool;
                }"#
            ),
            Ok(json!({
                "file": "one file",
                "tool": { "rev": commit, "revCount": 7, "lastModifiedDate": "19700102000000" },
                "toolPath": true,
                "hasSecret": [true, false],
                "same": true,
                "me": true,
                "near": true,
                "follows": "one file",
            }))
        );
        let error = evaluate(&repo, "sources.foot.inputs.odd.outPath").unwrap_err();
        assert!(
            error.contains("`foot/odd` has the type `mercurial`, which pnix cannot fetch"),
            "{error}"
        );
    }

    #[test]
    fn every_host_has_its_own_archive_url() {
        let repo = TestRepo::new("nix-flake-input");
        lock(&repo, "pins = { };");
        let url = |kind: &str, more: &str| {
            let expression = format!(
                r#"(import {}/.pnix/eval/flake-input.nix "foo" {{
                    type = "{kind}"; owner = "a%2Fb"; repo = "c"; rev = "d"; narHash = ""; {more}
                }}).fetch.url"#,
                repo.url()
            );
            evaluate(&repo, &expression).unwrap()
        };

        assert_eq!(
            url("gitlab", ""),
            "https://gitlab.com/a/b/c/-/archive/d/c-d.tar.gz"
        );
        assert_eq!(
            url("gitlab", r#"host = "gitlab.gnome.org";"#),
            "https://gitlab.gnome.org/a/b/c/-/archive/d/c-d.tar.gz"
        );
        assert_eq!(
            url("github", ""),
            "https://github.com/a%2Fb/c/archive/d.tar.gz"
        );
        assert_eq!(
            url("sourcehut", ""),
            "https://git.sr.ht/a%2Fb/c/archive/d.tar.gz"
        );
    }

    fn repo_with_flakes(test: &str) -> TestRepo {
        let repo = TestRepo::new(test);
        let node = |name: &str, inputs: Value| {
            json!({
                "inputs": inputs,
                "parent": [],
                "locked": { "type": "path", "path": format!("../{name}") },
            })
        };
        let flake_lock = json!({ "version": 7, "root": "root", "nodes": {
            "root": { "inputs": {
                "pkgs": "old", "tool": "tool", "alias": ["tool", "pkgs"], "inner": ["pkgs", "part"],
            } },
            "tool": node("tool", json!({ "pkgs": "old", "lib": ["pkgs"] })),
            "old": node("old", json!({ "part": "part" })),
            "part": node("old-part", json!({})),
        } });
        let flake = "{ outputs = _: { }; }";
        let new_lock = json!({ "version": 7, "root": "root", "nodes": {
            "root": { "inputs": { "part": "part" } },
            "part": node("new-part", json!({})),
        } });
        write_files(
            Path::new(repo.url()),
            &[
                ("foot/flake.nix", flake),
                ("foot/flake.lock", &flake_lock.to_string()),
                ("tool/flake.nix", flake),
                ("old/flake.nix", flake),
                ("old-part/flake.nix", flake),
                ("new-part/flake.nix", flake),
                ("new/flake.nix", flake),
                ("new/flake.lock", &new_lock.to_string()),
                ("other/flake.nix", flake),
                (
                    "unlocked/flake.nix",
                    "{ inputs.pkgs = { }; outputs = _: { }; }",
                ),
            ],
        );
        repo
    }

    const FLAKE_PINS: &str = r#"
        pins.new.source = ./new;
        pins.other.source = ./other;
        pins.unlocked.source = ./unlocked;
    "#;

    // The folder that each input of `foot` comes from.
    const PLACES: &str = r#"
        let
            folder = input: baseNameOf (toString input.outPath);
            inherit (sources.foot) inputs;
        in
        map folder [
            inputs.pkgs
            inputs.tool.inputs.pkgs
            inputs.tool.inputs.lib
            inputs.alias
            inputs.inner
        ]
    "#;

    #[test]
    fn follows_replaces_an_input_at_every_level() {
        let repo = repo_with_flakes("nix-follows");
        let places = |foot: &str, arguments: &str| {
            lock(
                &repo,
                &format!("{FLAKE_PINS} pins.foot = {{ source = ./foot; {foot} }};"),
            );
            evaluate_with(&repo, arguments, PLACES)
        };
        let old = json!(["old", "old", "old", "old", "old-part"]);
        let new = json!(["new", "new", "new", "new", "new-part"]);

        assert_eq!(places("", "{ }"), Ok(old.clone()));
        assert_eq!(
            places("", r#"{ allFollows.pkgs = "new"; }"#),
            Ok(new.clone())
        );
        assert_eq!(places(r#"follows.pkgs = "new";"#, "{ }"), Ok(new.clone()));
        assert_eq!(
            places(
                r#"follows.pkgs = "new";"#,
                r#"{ allFollows.pkgs = "other"; }"#
            ),
            Ok(new)
        );
        assert_eq!(
            places(
                r#"excludeFollows = [ "pkgs" ];"#,
                r#"{ allFollows.pkgs = "new"; }"#
            ),
            Ok(old)
        );
    }

    #[test]
    fn follows_takes_sources_and_names_of_pins() {
        let repo = repo_with_flakes("nix-follows-names");
        lock(&repo, &format!("{FLAKE_PINS} pins.foot.source = ./foot;"));
        let pkgs = |pin: &str, arguments: &str| {
            let expression = format!("baseNameOf (toString sources.{pin}.inputs.pkgs.outPath)");
            evaluate_with(&repo, arguments, &expression)
        };

        assert_eq!(
            pkgs("foot", "{ allFollows.pkgs.outPath = /some/where; }"),
            Ok(json!("where"))
        );
        assert_eq!(
            pkgs("unlocked", r#"{ allFollows.pkgs = "new"; }"#),
            Ok(json!("new"))
        );
        let error = pkgs("unlocked", "{ }").unwrap_err();
        assert!(error.contains("set it with `follows`"), "{error}");
        let error = pkgs("foot", r#"{ allFollows.pkgs = "nwe"; }"#).unwrap_err();
        assert!(
            error.contains("`allFollows.pkgs` names `nwe`, which is not a pin"),
            "{error}"
        );
    }

    #[test]
    fn an_input_that_follows_something_missing_is_an_error() {
        let repo = repo_with_flakes("nix-follows-missing");
        lock(&repo, &format!("{FLAKE_PINS} pins.foot.source = ./foot;"));
        let error = evaluate_with(
            &repo,
            r#"{ allFollows.pkgs = "other"; }"#,
            "sources.foot.inputs.inner.outPath",
        )
        .unwrap_err();
        assert!(
            error.contains("an input of `foot` follows `part`, which does not exist"),
            "{error}"
        );
    }

    // Nix reads the variable itself, so it needs its own process.
    fn with_variables(
        repo: &TestRepo,
        variables: &[(&str, &str)],
        expression: &str,
    ) -> (Result<Value, String>, String) {
        let output = Command::new("nix-instantiate")
            .args(["--eval", "--strict", "--json", "--read-write-mode"])
            .args(["--option", "experimental-features", ""])
            .arg("--expr")
            .arg(format!(
                "let sources = import {}/.pnix {{ }}; in {expression}",
                repo.url()
            ))
            .envs(variables.iter().copied())
            .output()
            .unwrap();
        let messages = String::from_utf8(output.stderr).unwrap();
        let result = serde_json::from_slice(&output.stdout).map_err(|_| messages.clone());
        (result, messages)
    }

    fn overridden(repo: &TestRepo, overrides: &str, expression: &str) -> Result<Value, String> {
        with_variables(repo, &[("PNIX_OVERRIDES", overrides)], expression).0
    }

    #[test]
    fn an_override_replaces_a_pin_for_one_run() {
        let repo = repo_with_flakes("nix-override");
        lock(
            &repo,
            &format!(r#"{FLAKE_PINS} pins.foot = {{ source = ./foot; follows.pkgs = "new"; }};"#),
        );
        let folder = format!("{}/other", repo.url());
        let place = "baseNameOf (toString sources.foot.inputs.pkgs.outPath)";

        let (result, messages) = with_variables(
            &repo,
            &[("PNIX_OVERRIDES", &format!("new={folder}"))],
            place,
        );
        assert_eq!(result, Ok(json!("other")));
        let line = format!("pnix: `new` is overridden for this run: {folder}");
        assert_eq!(messages.matches(&line).count(), 1, "{messages}");

        let home = [("PNIX_OVERRIDES", "new=~/other , "), ("HOME", repo.url())];
        assert_eq!(with_variables(&repo, &home, place).0, Ok(json!("other")));

        let (result, messages) = with_variables(&repo, &[], place);
        assert_eq!(result, Ok(json!("new")));
        assert!(!messages.contains("overridden"), "{messages}");
    }

    #[test]
    fn an_override_can_be_a_branch_or_a_commit() {
        let repo = repo_with_patches("nix-override-repo");
        let pins = format!("{PATCHED_PIN} pins.nixpkgs.source = ./nixpkgs;");
        lock(&repo, &pins);
        let first = repo.commit();
        repo.git(&["checkout", "--quiet", "-b", "mine"]);
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=mine"]);
        let mine = repo.commit();
        repo.git(&["checkout", "--quiet", "-"]);

        let commit = |reference: &str| {
            let overrides = format!("foot=file://{}{reference}", repo.url());
            overridden(&repo, &overrides, "sources.foot.rev")
        };
        assert_eq!(commit(""), Ok(json!(first)));
        assert_eq!(commit("#mine"), Ok(json!(mine)));
        assert_eq!(commit(&format!("#{mine}")), Ok(json!(mine)));

        let overrides = format!("foot={}", repo.url());
        let (result, messages) = with_variables(
            &repo,
            &[("PNIX_OVERRIDES", &overrides)],
            "builtins.attrNames sources.foot",
        );
        assert_eq!(result, Ok(json!(["outPath", "sources"])));
        assert!(
            messages.contains("its 2 patches are not applied"),
            "{messages}"
        );
    }

    #[test]
    fn a_wrong_override_is_an_error() {
        let repo = repo_with_flakes("nix-override-wrong");
        lock(&repo, FLAKE_PINS);
        let message = |overrides: &str| {
            let error = overridden(&repo, overrides, "sources.other.outPath").unwrap_err();
            let (_, message) = error.split_once("error: ").unwrap();
            message.rsplit("error: ").next().unwrap().trim().to_owned()
        };

        assert!(
            message("nwe=/tmp").contains("`nwe` is not a pin, the pins are: new, other, unlocked")
        );
        assert!(message("new").contains("`new` has to look like `pin=folder`"));
        assert!(message("new=other").contains("`other` has to be a folder that starts with"));
        assert!(message("new=/does/not/exist").contains("`/does/not/exist` does not exist"));

        let (result, _) = with_variables(
            &repo,
            &[("PNIX_OVERRIDE", "new=/tmp")],
            "sources.other.outPath",
        );
        let error = result.unwrap_err();
        assert!(
            error.contains("`PNIX_OVERRIDE` is set, but pnix reads `PNIX_OVERRIDES`"),
            "{error}"
        );
    }

    // `foo` is a project with its own pins, and a pin of `repo`.
    fn repo_with_a_project(test: &str) -> TestRepo {
        let repo = repo_with_flakes(test);
        let foo = Path::new(repo.url()).join("foo");
        write_files(
            &foo,
            &[
                ("pkgs/name", "theirs"),
                ("lib/name", "theirs"),
                ("app/flake.nix", "{ inputs.pkgs = { }; outputs = _: { }; }"),
                (
                    "pins.nix",
                    "{ pins.pkgs.source = ./pkgs; pins.lib.source = ./lib; pins.app.source = ./app; }",
                ),
            ],
        );
        lock_in(&foo);
        // Otherwise they are pins of `repo` too.
        fs::remove_file(foo.join("pins.nix")).unwrap();
        repo
    }

    fn lock_in(project: &Path) {
        let collected = collect(project).unwrap().collected;
        let empty = Lock::new(BTreeMap::new());
        let update = update(
            &collected,
            &empty,
            project,
            &Selection::Everything,
            Action::Update,
            &mpsc::channel().0,
        )
        .unwrap();
        write(&project.join(".pnix")).unwrap();
        update.lock.write(&project.join(LOCK)).unwrap();
    }

    #[test]
    fn follows_applies_to_the_pins_of_a_project() {
        let repo = repo_with_a_project("nix-project");
        let places = |foo: &str, arguments: &str| {
            let pins = format!("{FLAKE_PINS} pins.foo = {{ source = ./foo; {foo} }};");
            lock(&repo, &pins);
            evaluate_with(
                &repo,
                arguments,
                r#"
                    let
                        folder = source: baseNameOf (toString source.outPath);
                        inherit (sources.foo.sources) pkgs lib app;
                    in
                    map folder [ pkgs lib app.inputs.pkgs ]
                "#,
            )
        };
        let ours = json!(["new", "lib", "new"]);

        assert_eq!(
            places("", r#"{ allFollows.pkgs = "new"; }"#),
            Ok(ours.clone())
        );
        assert_eq!(
            places(
                r#"follows.pkgs = "new";"#,
                r#"{ allFollows = { pkgs = "other"; unknown = "other"; }; }"#
            ),
            Ok(ours)
        );
        assert_eq!(
            places(
                r#"follows.pkgs = "new"; excludeFollows = [ "lib" ];"#,
                r#"{ allFollows.lib = "other"; }"#
            ),
            Ok(json!(["new", "lib", "new"]))
        );
        let error = places("", "{ }").unwrap_err();
        assert!(error.contains("the input `pkgs` of `app`"), "{error}");
    }

    #[test]
    fn an_override_does_not_reach_the_pins_of_a_project() {
        let repo = repo_with_a_project("nix-project-override");
        lock(&repo, &format!("{FLAKE_PINS} pins.foo.source = ./foo;"));
        let overrides = format!("new={}/other", repo.url());
        let expression = r#"builtins.readFile "${sources.foo.sources.pkgs}/name""#;
        assert_eq!(
            overridden(&repo, &overrides, expression),
            Ok(json!("theirs"))
        );
    }

    #[test]
    fn a_project_without_a_fitting_pnix_is_an_error() {
        let repo = repo_with_a_project("nix-project-wrong");
        let foo = Path::new(repo.url()).join("foo");
        lock(
            &repo,
            "pins.foo.source = ./foo; pins.plain.source = ./foo/lib;",
        );
        let error = |pin: &str| {
            let expression = format!("builtins.attrNames sources.{pin}.sources");
            evaluate(&repo, &expression).unwrap_err()
        };

        assert!(error("plain").contains("`plain` has no `.pnix`"));
        for old in ["{ allFollow ? { } }: { }", "{ }"] {
            fs::write(foo.join(".pnix/default.nix"), old).unwrap();
            assert!(error("foo").contains("`foo` uses another version of pnix"));
        }
        let wrong = evaluate_with(&repo, "{ replace.bar = ./.; }", "sources.foo.outPath");
        assert!(wrong.unwrap_err().contains("`replace.bar` is not a pin"));
    }

    #[test]
    fn init_only_replaces_its_own_files() {
        let temp = TempFolder::new().unwrap();
        let folder = temp.path().join(".pnix");
        assert_eq!(state(&folder), State::Missing);
        write(&folder).unwrap();
        assert_eq!(state(&folder), State::Current);

        let eval = folder.join("eval");
        fs::write(
            eval.join("resolve.nix"),
            "# pnix-managed. delete this line\n{ }",
        )
        .unwrap();
        fs::write(eval.join("mine.nix"), "{ }").unwrap();
        fs::write(eval.join("date.nix"), "changed").unwrap();
        assert_eq!(state(&folder), State::Outdated);
        fs::write(eval.join("lock.nix"), "changed").unwrap();
        assert_eq!(state(&folder), State::DoesNotFit);

        write(&folder).unwrap();
        assert_eq!(state(&folder), State::Current);
        assert!(!eval.join("resolve.nix").exists());
        assert!(eval.join("mine.nix").exists());
    }

    #[test]
    fn every_file_says_who_wrote_it() {
        for (name, content) in FILES {
            assert!(content.starts_with(OUR_HEADERS[0]), "{name}");
        }
    }
}
