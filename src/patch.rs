use std::path::PathBuf;

use crate::source_type::{is_local_path, is_web_url, quoted_path};

#[derive(Debug, PartialEq)]
pub(crate) enum Patch {
    Url(String),
    File(PathBuf),
}

impl Patch {
    pub(crate) fn check(text: &str, problems: &mut Vec<String>) -> Option<Patch> {
        if is_local_path(text) {
            Some(Patch::File(PathBuf::from(text)))
        } else if is_web_url(text) {
            Some(Patch::Url(text.to_string()))
        } else if let Some(problem) = quoted_path(text) {
            problems.push(problem);
            None
        } else {
            problems.push(format!(
                "`{text}` is not a patch, use a url or a path like `./fix.patch`"
            ));
            None
        }
    }
}
