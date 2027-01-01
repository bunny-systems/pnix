use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) fetcher: Fetcher,
    pub(crate) commit: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) newer_prerelease: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Fetcher {
    FetchTarball {
        url: String,
    },
    #[serde(rename = "fetchurl")]
    FetchUrl {
        url: String,
    },
    FetchGit {
        url: String,
        #[serde(rename = "rev")]
        commit: String,
        submodules: bool,
    },
    Path {
        path: PathBuf,
    },
}
