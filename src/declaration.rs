use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::typo::closest;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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

impl Declaration {
    pub(crate) fn declared_fields(&self) -> Vec<&'static str> {
        [
            ("branch", self.branch.is_some()),
            ("commit", self.commit.is_some()),
            ("tag", self.tag.is_some()),
            ("version", self.version.is_some()),
            ("prerelease", self.prerelease.is_some()),
            ("frozen", self.frozen.is_some()),
            ("submodules", self.submodules.is_some()),
            ("flake", self.flake.is_some()),
            ("dir", self.dir.is_some()),
            ("follows", self.follows.is_some()),
            ("excludeFollows", self.exclude_follows.is_some()),
            ("patches", self.patches.is_some()),
        ]
        .into_iter()
        .filter(|(_, is_set)| *is_set)
        .map(|(name, _)| name)
        .collect()
    }

    fn fields(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        }
    }

    pub(crate) fn different_fields(&self, other: &Declaration) -> Vec<String> {
        let (fields, others) = (self.fields(), other.fields());
        let is_different = |field: &&String| fields.get(*field) != others.get(*field);
        let mut different: Vec<String> = fields
            .keys()
            .chain(others.keys())
            .filter(is_different)
            .cloned()
            .collect();
        different.sort_unstable();
        different.dedup();
        different
    }

    pub(crate) fn changed_download(&self, old: &Declaration) -> Vec<&'static str> {
        let is_set = |field: Option<bool>| field.unwrap_or_default();
        [
            ("source", self.source != old.source),
            ("type", self.r#type != old.r#type),
            ("branch", self.branch != old.branch),
            ("commit", self.commit != old.commit),
            ("tag", self.tag != old.tag),
            ("version", self.version != old.version),
            (
                "prerelease",
                is_set(self.prerelease) != is_set(old.prerelease),
            ),
            (
                "submodules",
                is_set(self.submodules) != is_set(old.submodules),
            ),
            ("patches", self.patches != old.patches),
        ]
        .into_iter()
        .filter(|(_, has_changed)| *has_changed)
        .map(|(name, _)| name)
        .collect()
    }

    // Everything that does not change what is downloaded.
    pub(crate) fn with_options_of(&self, new: &Declaration) -> Declaration {
        Declaration {
            groups: new.groups.clone(),
            frozen: new.frozen,
            flake: new.flake,
            dir: new.dir.clone(),
            follows: new.follows.clone(),
            exclude_follows: new.exclude_follows.clone(),
            ..self.clone()
        }
    }

    pub(crate) fn check_field_combinations(&self, problems: &mut Vec<String>) {
        if self.prerelease.is_some() && self.version.is_none() {
            problems.push("`prerelease` needs `version`".to_owned());
        }
    }

    pub(crate) fn has_other_name_for_source(&self) -> bool {
        ["url", "path", "channel"]
            .iter()
            .any(|&name| self.unknown.contains_key(name))
    }

    pub(crate) fn check_unknown_fields(&self, problems: &mut Vec<String>) {
        for field in self.unknown.keys() {
            match field.as_str() {
                "ref" => problems.push("unknown field `ref`, use `branch` or `tag`".to_owned()),
                "rev" => problems.push("unknown field `rev`, use `commit`".to_owned()),
                "release" => problems.push("unknown field `release`, use `version`".to_owned()),
                "url" => problems.push("unknown field `url`, use `source`".to_owned()),
                "path" => problems.push("unknown field `path`, use `source`".to_owned()),
                "channel" => problems.push("unknown field `channel`, use `source`".to_owned()),
                _ => {
                    let fields = Declaration::default().fields();
                    let meant = closest(field, fields.keys().map(String::as_str))
                        .map_or(String::new(), |known| format!(", did you mean `{known}`?"));
                    problems.push(format!("unknown field `{field}`{meant}"));
                }
            }
        }
    }
}
