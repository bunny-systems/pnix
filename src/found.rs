use std::path::PathBuf;

#[derive(Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) fetcher: Fetcher,
    pub(crate) commit: Option<String>,
    pub(crate) version: Option<String>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Fetcher {
    FetchTarball {
        url: String,
    },
    FetchUrl {
        url: String,
    },
    FetchGit {
        url: String,
        commit: String,
        submodules: bool,
    },
    Path {
        path: PathBuf,
    },
}
