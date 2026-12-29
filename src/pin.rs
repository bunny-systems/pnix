use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::version::VersionPick;

#[derive(Debug, PartialEq)]
pub(crate) struct Pin {
    pub(crate) name: String,
    pub(crate) groups: Vec<String>,
    pub(crate) source_type: SourceType,
    pub(crate) frozen: bool,
    pub(crate) patches: Vec<Patch>,
    pub(crate) flake_options: FlakeOptions,
}

#[derive(Debug, PartialEq)]
pub(crate) enum SourceType {
    Git(Git),
    Archive(Archive),
    File(File),
    Path(PathBuf),
}

#[derive(Debug, PartialEq)]
pub(crate) struct Git {
    pub(crate) source: String,
    pub(crate) pick: Pick,
    pub(crate) submodules: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Archive {
    pub(crate) source: String,
    pub(crate) version: Option<VersionPick>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct File {
    pub(crate) source: String,
    pub(crate) version: Option<VersionPick>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Pick {
    DefaultBranch,
    Branch(String),
    Commit(String),
    Tag(String),
}

#[derive(Debug, PartialEq)]
pub(crate) enum Patch {
    Url(String),
    File(PathBuf),
}

#[derive(Debug, PartialEq)]
pub(crate) struct FlakeOptions {
    pub(crate) flake: Option<bool>,
    pub(crate) dir: Option<String>,
    pub(crate) follows: BTreeMap<String, String>,
    pub(crate) exclude_follows: Vec<String>,
}
