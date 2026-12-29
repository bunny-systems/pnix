#[derive(Debug, PartialEq)]
pub(crate) enum Pick {
    DefaultBranch,
    Branch(String),
    Commit(String),
    Tag(String),
}
