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

pub(crate) fn check_unknown_fields(declaration: &Declaration, problems: &mut Vec<String>) {
    for field in declaration.unknown.keys() {
        match field.as_str() {
            "ref" => problems.push("unknown field `ref`, use `branch` or `tag`".to_owned()),
            "rev" => problems.push("unknown field `rev`, use `commit`".to_owned()),
            "release" => problems.push("unknown field `release`, use `version`".to_owned()),
            "url" => problems.push("unknown field `url`, use `source`".to_owned()),
            "path" => problems.push("unknown field `path`, use `source`".to_owned()),
            "channel" => problems.push("unknown field `channel`, use `source`".to_owned()),
            "excludeFollow" => problems
                .push("unknown field `excludeFollow`, did you mean `excludeFollows`?".to_owned()),
            _ => problems.push(format!("unknown field `{field}`")),
        }
    }
}
