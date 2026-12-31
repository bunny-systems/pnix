use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::declaration::Declaration;
use crate::found::Fetcher;

const FORMAT: u32 = 1;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lock {
    format: u32,
    pub(crate) pins: BTreeMap<String, LockEntry>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct LockEntry {
    pub(crate) declaration: Declaration,
    pub(crate) locked: Locked,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Locked {
    pub(crate) fetch: Fetch,
    pub(crate) commit: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) date: Option<i64>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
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
            Ok(text) => {
                Lock::parse(&text).map_err(|error| format!("`{}`: {error}", file.display()))
            }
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

        let OnlyFormat { format } =
            serde_json::from_str(text).map_err(|error| error.to_string())?;
        if format != Some(FORMAT) {
            return Err("was written by another version of pnix".to_owned());
        }
        serde_json::from_str(text).map_err(|error| error.to_string())
    }

    fn to_text(&self) -> Result<String, String> {
        serde_json::to_value(self)
            .and_then(|lock| serde_json::to_string_pretty(&without_nulls(lock)))
            .map(|text| text + "\n")
            .map_err(|error| format!("could not build the lock: {error}"))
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
            },
        };
        Lock::new(BTreeMap::from([("river".to_owned(), entry)]))
    }

    #[test]
    fn only_what_is_known_is_written() {
        assert_eq!(river().to_text().unwrap(), RIVER);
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
        assert!(error.contains("line 3"), "{error}");
    }

    #[test]
    fn a_lock_in_another_format_is_an_error() {
        for text in [
            r#"{ "schema": 5, "pins": { "river": { "type": "forgejo" } } }"#,
            r#"{ "format": 2, "pins": {} }"#,
        ] {
            assert_eq!(
                Lock::parse(text),
                Err("was written by another version of pnix".to_owned())
            );
        }
    }
}
