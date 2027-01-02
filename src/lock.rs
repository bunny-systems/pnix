use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::apply::{Patched, build_patched};
use crate::declaration::Declaration;
use crate::download::{Downloaded, YEAR_2000, download};
use crate::found::{Fetcher, Found};
use crate::patch::{LockedPatch, ReadyPatch};
use crate::pin::Pin;
use crate::source_type::SourceType;
use crate::upload_date::upload_date;

const FORMAT: u32 = 1;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lock {
    format: u32,
    pub(crate) pins: BTreeMap<String, LockEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct LockEntry {
    pub(crate) declaration: Declaration,
    pub(crate) locked: Locked,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Locked {
    pub(crate) fetch: Fetch,
    pub(crate) commit: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) date: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) patches: Vec<LockedPatch>,
    pub(crate) patched_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Fetch {
    #[serde(flatten)]
    pub(crate) fetcher: Fetcher,
    pub(crate) hash: Option<String>,
}

impl Lock {
    pub(crate) fn new(pins: BTreeMap<String, LockEntry>) -> Lock {
        Lock {
            format: FORMAT,
            pins,
        }
    }

    pub(crate) fn read(file: &Path) -> Result<Lock, String> {
        match fs::read_to_string(file) {
            Ok(text) => Lock::parse(&text).map_err(|error| format!("`{}` {error}", file.display())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Lock::new(BTreeMap::new())),
            Err(error) => Err(format!("could not read `{}`: {error}", file.display())),
        }
    }

    pub(crate) fn write(&self, file: &Path) -> Result<(), String> {
        let unfinished = file.with_extension("unfinished");
        fs::write(&unfinished, self.to_text()?)
            .and_then(|()| fs::rename(&unfinished, file))
            .map_err(|error| format!("could not write `{}`: {error}", file.display()))
    }

    fn parse(text: &str) -> Result<Lock, String> {
        #[derive(Deserialize)]
        struct OnlyFormat {
            format: Option<u32>,
        }

        if let Some(index) = text
            .lines()
            .position(|line| line.trim_start().starts_with("<<<<<<< "))
        {
            return Err(format!(
                "has a merge conflict in line {}, keep one side and run `pnix update`",
                index + 1
            ));
        }

        let damaged = |error: serde_json::Error| {
            format!("is damaged, restore it or delete it and run `pnix update`: {error}")
        };
        let OnlyFormat { format } = serde_json::from_str(text).map_err(damaged)?;
        if format != Some(FORMAT) {
            return Err(
                "was written by another version of pnix, delete it and run `pnix update`"
                    .to_owned(),
            );
        }
        serde_json::from_str(text).map_err(damaged)
    }

    fn to_text(&self) -> Result<String, String> {
        serde_json::to_value(self)
            .and_then(|lock| serde_json::to_string_pretty(&without_nulls(lock)))
            .map(|text| text + "\n")
            .map_err(|error| format!("could not build the lock: {error}"))
    }
}

pub(crate) struct Created {
    pub(crate) entry: LockEntry,
    // Why a patch has no fixed url, by its url.
    pub(crate) not_fixed: BTreeMap<String, String>,
    pub(crate) notes: Vec<Note>,
}

// What stays as it is in the lock, even if there is something newer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Held {
    Nothing,
    Tag,
    Source,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Note {
    Info(String),
    Warning(String),
}

impl LockEntry {
    pub(crate) fn create(
        pin: &Pin,
        declaration: &Declaration,
        old: Option<&LockEntry>,
        project: &Path,
        held: Held,
        on_download: impl Fn(),
    ) -> Result<Created, String> {
        let (found, notes) = look_up(pin, declaration, old, project, held)?;
        let Found {
            fetcher,
            commit,
            version,
            ..
        } = found;
        let stored_fetcher = fetcher_in(project, &fetcher);
        let same_commit = old
            .map(|old| &old.locked)
            .filter(|_| commit.is_some() || held == Held::Source)
            .filter(|old| old.fetch.fetcher == stored_fetcher);
        if same_commit.is_none() || !pin.patches.is_empty() {
            on_download();
        }
        let (hash, date, path) = match same_commit {
            Some(old) => (old.fetch.hash.clone(), old.date, None),
            None => match download(&fetcher)? {
                Some(downloaded) => {
                    let date = date_of(
                        &downloaded,
                        &fetcher,
                        commit.as_ref(),
                        old.map(|old| &old.locked),
                    );
                    (Some(downloaded.hash), date, Some(downloaded.path))
                }
                None => (None, None, None),
            },
        };
        let fetch = Fetch {
            fetcher: stored_fetcher,
            hash,
        };

        let old_patches = old.map_or(&[][..], |old| &old.locked.patches);
        let ready: Vec<ReadyPatch> = pin
            .patches
            .iter()
            .map(|patch| patch.lock(old_patches, project))
            .collect::<Result<_, _>>()?;
        let patches: Vec<LockedPatch> = ready.iter().map(|patch| patch.locked.clone()).collect();
        let same = old
            .map(|old| &old.locked)
            .filter(|old| has_same_content(old, &fetch, &patches));
        let (patches, patched_hash) = match same {
            _ if patches.is_empty() => (patches, None),
            Some(old) => (old.patches.clone(), old.patched_hash.clone()),
            None => {
                let source = match path {
                    Some(path) => path,
                    None => locked_source(&fetcher, fetch.hash.as_ref())?,
                };
                let Patched { hash, merged } = build_patched(&source, &ready)?;
                let patches = patches
                    .into_iter()
                    .enumerate()
                    .map(|(index, patch)| patch.with_merged(merged.contains(&index)))
                    .collect();
                (patches, hash)
            }
        };

        let entry = LockEntry {
            declaration: declaration_in(project, declaration),
            locked: Locked {
                fetch,
                commit,
                version,
                date,
                patches,
                patched_hash,
            },
        };
        let not_fixed = ready
            .into_iter()
            .filter_map(|patch| Some((patch.locked.name().to_owned(), patch.not_fixed?)))
            .collect();
        Ok(Created {
            entry,
            not_fixed,
            notes,
        })
    }
}

// Some servers give another upload date for every download, so the same content keeps its date.
fn date_of(
    downloaded: &Downloaded,
    fetcher: &Fetcher,
    commit: Option<&String>,
    old: Option<&Locked>,
) -> Option<i64> {
    let old_date = || {
        old.filter(|old| old.fetch.hash.as_ref() == Some(&downloaded.hash))?
            .date
    };
    let upload_date = || match fetcher {
        Fetcher::FetchTarball { url } if commit.is_none() => {
            upload_date(url).filter(|date| *date >= YEAR_2000)
        }
        Fetcher::FetchTarball { .. }
        | Fetcher::FetchUrl { .. }
        | Fetcher::FetchGit { .. }
        | Fetcher::Path { .. } => None,
    };
    downloaded.date.or_else(old_date).or_else(upload_date)
}

impl LockEntry {
    // What `create` would lock, as far as it is known without downloading new sources.
    pub(crate) fn preview(
        pin: &Pin,
        declaration: &Declaration,
        old: Option<&LockEntry>,
        project: &Path,
    ) -> Result<Created, String> {
        let (found, notes) = look_up(pin, declaration, old, project, Held::Tag)?;
        let Found {
            fetcher,
            commit,
            version,
            ..
        } = found;
        let old = old.map(|old| &old.locked);
        let stored_fetcher = fetcher_in(project, &fetcher);
        let (hash, date) = match old.filter(|old| old.fetch.fetcher == stored_fetcher) {
            None => (None, None),
            Some(old) if commit.is_some() => (old.fetch.hash.clone(), old.date),
            // The same url can have other content.
            Some(_) => match download(&fetcher)? {
                Some(downloaded) => {
                    let date = date_of(&downloaded, &fetcher, None, old);
                    (Some(downloaded.hash), date)
                }
                None => (None, None),
            },
        };
        let fetch = Fetch {
            fetcher: stored_fetcher,
            hash,
        };

        let old_patches = old.map_or(&[][..], |old| &old.patches);
        let mut patches = Vec::new();
        let mut not_fixed = BTreeMap::new();
        for patch in &pin.patches {
            if let Some(same) = patch.cannot_change(old_patches) {
                patches.push(same);
                continue;
            }
            let ready = patch.lock(old_patches, project)?;
            not_fixed.extend(
                ready
                    .not_fixed
                    .map(|reason| (ready.locked.name().to_owned(), reason)),
            );
            patches.push(ready.locked);
        }
        let (patches, patched_hash) =
            match old.filter(|old| has_same_content(old, &fetch, &patches)) {
                Some(old) => (old.patches.clone(), old.patched_hash.clone()),
                None => (patches, None),
            };

        let entry = LockEntry {
            declaration: declaration_in(project, declaration),
            locked: Locked {
                fetch,
                commit,
                version,
                date,
                patches,
                patched_hash,
            },
        };
        Ok(Created {
            entry,
            not_fixed,
            notes,
        })
    }
}

fn has_same_content(old: &Locked, fetch: &Fetch, patches: &[LockedPatch]) -> bool {
    let is_same = |(old, new): (&LockedPatch, &LockedPatch)| old.is_same(new);
    old.fetch == *fetch
        && old.patches.len() == patches.len()
        && old.patches.iter().zip(patches).all(is_same)
}

fn look_up(
    pin: &Pin,
    declaration: &Declaration,
    old: Option<&LockEntry>,
    project: &Path,
    held: Held,
) -> Result<(Found, Vec<Note>), String> {
    if let (Held::Source, Some(old)) = (held, old) {
        return Ok((locked_before(pin, &old.locked), Vec::new()));
    }
    let found = pin.source_type.look_up()?;
    if let Some(version) = found.newer_prerelease {
        let note = Note::Info(format!("newer prerelease: {version}"));
        let found = Found {
            newer_prerelease: None,
            ..found
        };
        return Ok((found, vec![note]));
    }

    // A tag is one exact version, so whoever moves it changes what everybody else has locked.
    let locked_commit = old
        .filter(|old| {
            let declared = declaration_in(project, declaration);
            declared.tag.is_some()
                && declared.tag == old.declaration.tag
                && declared.source == old.declaration.source
        })
        .and_then(|old| old.locked.commit.as_ref())
        .filter(|locked| held == Held::Tag && found.commit.as_ref() != Some(locked));
    match (locked_commit, &pin.source_type) {
        (Some(locked), SourceType::Git(git)) => {
            let note = Note::Warning(format!(
                "the tag was moved to another commit, `pnix update {} --force` follows it",
                pin.name
            ));
            let found = Found {
                fetcher: git.fetcher(locked),
                commit: Some(locked.clone()),
                ..found
            };
            Ok((found, vec![note]))
        }
        _ => Ok((found, Vec::new())),
    }
}

fn locked_before(pin: &Pin, locked: &Locked) -> Found {
    let fetcher = match (&pin.source_type, &locked.commit) {
        (SourceType::Git(git), Some(commit)) => git.fetcher(commit),
        (
            SourceType::Git(_) | SourceType::Archive(_) | SourceType::File(_) | SourceType::Path(_),
            _,
        ) => locked.fetch.fetcher.clone(),
    };
    Found {
        fetcher,
        commit: locked.commit.clone(),
        version: locked.version.clone(),
        newer_prerelease: None,
    }
}

fn locked_source(fetcher: &Fetcher, hash: Option<&String>) -> Result<PathBuf, String> {
    let downloaded = download(fetcher)?.ok_or_else(|| "there is no source to patch".to_owned())?;
    if Some(&downloaded.hash) == hash {
        Ok(downloaded.path)
    } else {
        Err("its url has other content than the lock".to_owned())
    }
}

pub(crate) fn declaration_in(project: &Path, declaration: &Declaration) -> Declaration {
    let shorten = |text: &String| path_in(project, text);
    Declaration {
        source: declaration.source.as_ref().map(shorten),
        patches: declaration
            .patches
            .as_ref()
            .map(|patches| patches.iter().map(shorten).collect()),
        ..declaration.clone()
    }
}

fn fetcher_in(project: &Path, fetcher: &Fetcher) -> Fetcher {
    match fetcher {
        Fetcher::FetchGit {
            url,
            commit,
            submodules,
        } => Fetcher::FetchGit {
            url: path_in(project, url),
            commit: commit.clone(),
            submodules: *submodules,
        },
        Fetcher::Path { path } => Fetcher::Path {
            path: path_in(project, &path.to_string_lossy()).into(),
        },
        Fetcher::FetchTarball { .. } | Fetcher::FetchUrl { .. } => fetcher.clone(),
    }
}

pub(crate) fn path_in(project: &Path, text: &str) -> String {
    match Path::new(text).strip_prefix(project) {
        Ok(inside) => format!("./{}", inside.display()),
        Err(_) => text.to_owned(),
    }
}

fn without_nulls(value: Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .into_iter()
            .filter(|(_, value)| !value.is_null())
            .map(|(name, value)| (name, without_nulls(value)))
            .collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            value
        }
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;
    use crate::check::check;
    use crate::collect::collect;
    use crate::test_repo::TestRepo;
    use crate::test_server::TestServer;

    const RIVER: &str = r#"{
  "format": 1,
  "pins": {
    "river": {
      "declaration": {
        "branch": "main",
        "source": "https://codeberg.org/river/river"
      },
      "locked": {
        "commit": "fb9a580",
        "date": 1797460341,
        "fetch": {
          "hash": "sha256-abc",
          "kind": "fetchTarball",
          "url": "https://codeberg.org/river/river/archive/fb9a580.tar.gz"
        }
      }
    }
  }
}
"#;

    fn river() -> Lock {
        let entry = LockEntry {
            declaration: serde_json::from_str(
                r#"{ "source": "https://codeberg.org/river/river", "branch": "main" }"#,
            )
            .unwrap(),
            locked: Locked {
                fetch: Fetch {
                    fetcher: Fetcher::FetchTarball {
                        url: "https://codeberg.org/river/river/archive/fb9a580.tar.gz".to_owned(),
                    },
                    hash: Some("sha256-abc".to_owned()),
                },
                commit: Some("fb9a580".to_owned()),
                version: None,
                date: Some(1_797_460_341),
                patches: vec![],
                patched_hash: None,
            },
        };
        Lock::new(BTreeMap::from([("river".to_owned(), entry)]))
    }

    #[test]
    fn the_upload_date_is_the_last_choice() {
        const ARCHIVE: i64 = 1_700_000_000;
        const LOCKED: i64 = 1_600_000_000;
        const UPLOAD: i64 = 1_798_820_997;

        let server = TestServer::new(&[]);
        let url = server.url("/foo.tar.gz");
        let archive = Fetcher::FetchTarball { url: url.clone() };
        let file = Fetcher::FetchUrl { url };
        let commit = "fb9a580".to_owned();
        let mut old = river().pins["river"].locked.clone();
        old.date = Some(LOCKED);

        let date = |date, hash: &str, fetcher, commit| {
            let downloaded = Downloaded {
                path: PathBuf::new(),
                hash: hash.to_owned(),
                date,
            };
            date_of(&downloaded, fetcher, commit, Some(&old))
        };
        assert_eq!(
            date(Some(ARCHIVE), "sha256-abc", &archive, None),
            Some(ARCHIVE)
        );
        assert_eq!(date(None, "sha256-abc", &archive, None), Some(LOCKED));
        assert_eq!(date(None, "sha256-new", &archive, None), Some(UPLOAD));
        assert_eq!(date(None, "sha256-new", &archive, Some(&commit)), None);
        assert_eq!(date(None, "sha256-new", &file, None), None);
    }

    #[test]
    fn only_what_is_known_is_written() {
        assert_eq!(river().to_text().unwrap(), RIVER);
    }

    #[test]
    fn a_declared_pin_becomes_a_lock_entry() {
        let repo = TestRepo::new("lock-entry");
        let project = Path::new(repo.url());
        let diff = "--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-one\n+two\n";
        fs::write(project.join("fix.patch"), diff).unwrap();
        fs::create_dir_all(project.join("modules/foot")).unwrap();
        fs::write(project.join("foot"), "one\n").unwrap();
        repo.git(&["add", "foot"]);
        repo.git(&["commit", "--quiet", "--message=foot"]);
        repo.git(&["tag", "v1.1"]);
        fs::write(
            project.join("pins.nix"),
            r#"{
                pins.release = { source = ./.; type = "git"; version = "^1"; patches = [ ./fix.patch ]; };
                pins.folder.source = ./modules/foot;
                pins.outside.source = /bin;
            }"#,
        )
        .unwrap();

        let collected = collect(project).unwrap().collected;
        let pins = check(&collected).unwrap();
        let entry = |name: &str| {
            let pin = pins.iter().find(|pin| pin.name == name).unwrap();
            let declared = collected.iter().find(|entry| entry.name == name).unwrap();
            LockEntry::create(pin, &declared.declaration, None, project, Held::Tag, || ())
                .unwrap()
                .entry
        };

        let release = entry("release");
        assert_eq!(release.declaration.source.as_deref(), Some("./"));
        assert_eq!(
            release.declaration.patches,
            Some(vec!["./fix.patch".to_owned()])
        );
        assert_eq!(
            release.locked.fetch.fetcher,
            Fetcher::FetchGit {
                url: "./".to_owned(),
                commit: repo.commit(),
                submodules: false,
            }
        );
        assert_eq!(release.locked.commit, Some(repo.commit()));
        assert_eq!(release.locked.version.as_deref(), Some("1.1"));
        assert!(release.locked.patched_hash.is_some());
        assert_ne!(release.locked.patched_hash, release.locked.fetch.hash);
        assert!(release.locked.fetch.hash.is_some());
        assert!(release.locked.date.is_some());
        assert!(matches!(
            &release.locked.patches[..],
            [LockedPatch::File { path, .. }] if path == "./fix.patch"
        ));

        for (name, path) in [("folder", "./modules/foot"), ("outside", "/bin")] {
            let LockEntry {
                declaration,
                locked,
            } = entry(name);
            assert_eq!(declaration.source.as_deref(), Some(path));
            assert_eq!(
                locked,
                Locked {
                    fetch: Fetch {
                        fetcher: Fetcher::Path { path: path.into() },
                        hash: None,
                    },
                    commit: None,
                    version: None,
                    date: None,
                    patches: vec![],
                    patched_hash: None,
                }
            );
        }
    }

    #[test]
    fn a_written_lock_is_read_back_the_same() {
        let folder = env::temp_dir().join(format!("pnix-lock-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("pins.lock.json");

        assert_eq!(Lock::read(&file), Ok(Lock::new(BTreeMap::new())));
        river().write(&file).unwrap();
        assert_eq!(Lock::read(&file), Ok(river()));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_fetcher_is_named_like_its_nix_function() {
        let url = || "https://example.org/foot".to_owned();
        for (fetcher, text) in [
            (
                Fetcher::FetchTarball { url: url() },
                r#"{"kind":"fetchTarball","url":"https://example.org/foot"}"#,
            ),
            (
                Fetcher::FetchUrl { url: url() },
                r#"{"kind":"fetchurl","url":"https://example.org/foot"}"#,
            ),
            (
                Fetcher::FetchGit {
                    url: url(),
                    commit: "fb9a580".to_owned(),
                    submodules: true,
                },
                r#"{"kind":"fetchGit","url":"https://example.org/foot","rev":"fb9a580","submodules":true}"#,
            ),
            (
                Fetcher::Path {
                    path: "./foot".into(),
                },
                r#"{"kind":"path","path":"./foot"}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&fetcher).unwrap(), text);
            assert_eq!(serde_json::from_str::<Fetcher>(text).unwrap(), fetcher);
        }
    }

    #[test]
    fn a_broken_lock_says_where() {
        let broken = RIVER.replace("\"pins\": {", "<<<<<<< main\n  \"pins\": {");
        let error = Lock::parse(&broken).unwrap_err();
        assert!(error.contains("merge conflict in line 3"), "{error}");
        let cut_off = Lock::parse(&RIVER[..RIVER.len() / 2]).unwrap_err();
        assert!(cut_off.starts_with("is damaged"), "{cut_off}");
    }

    #[test]
    fn a_lock_in_another_format_is_an_error() {
        for text in [
            r#"{ "schema": 5, "pins": { "river": { "type": "forgejo" } } }"#,
            r#"{ "format": 2, "pins": {} }"#,
        ] {
            assert_eq!(
                Lock::parse(text),
                Err(
                    "was written by another version of pnix, delete it and run `pnix update`"
                        .to_owned()
                )
            );
        }
    }
}
