#[derive(Debug, PartialEq)]
pub(crate) struct VersionPick {
    range: Range,
    prerelease: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Range {
    Any,
    Caret(Version),
    Tilde(Version),
    AtLeast(Version),
    Above(Version),
    AtMost(Version),
    Below(Version),
}

#[derive(Debug, PartialEq)]
pub(crate) struct Version(Vec<u64>);
