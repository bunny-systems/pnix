use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Declaration {
    pub(crate) source: Option<String>,
    pub(crate) r#type: Option<String>,
    pub(crate) groups: Option<Vec<String>>,

    pub(crate) branch: Option<String>,
    pub(crate) commit: Option<String>,
    pub(crate) tag: Option<String>,
    pub(crate) version: Option<String>,

    pub(crate) prerelease: Option<bool>,
    pub(crate) frozen: Option<bool>,
    pub(crate) submodules: Option<bool>,
    pub(crate) flake: Option<bool>,
    pub(crate) dir: Option<String>,

    pub(crate) follows: Option<BTreeMap<String, String>>,
    pub(crate) exclude_follows: Option<Vec<String>>,
    pub(crate) patches: Option<Vec<String>>,

    #[serde(flatten)]
    pub(crate) unknown: BTreeMap<String, Value>,
}
