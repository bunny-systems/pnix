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

impl Range {
    fn parse(text: &str) -> Option<Range> {
        if text == "*" {
            return Some(Range::Any);
        }
        if let Some(version) = text.strip_prefix("^") {
            return Version::parse(version).map(Range::Caret);
        }
        if let Some(version) = text.strip_prefix("~") {
            return Version::parse(version).map(Range::Tilde);
        }
        if let Some(version) = text.strip_prefix(">=") {
            return Version::parse(version).map(Range::AtLeast);
        }
        if let Some(version) = text.strip_prefix(">") {
            return Version::parse(version).map(Range::Above);
        }
        if let Some(version) = text.strip_prefix("<=") {
            return Version::parse(version).map(Range::AtMost);
        }
        if let Some(version) = text.strip_prefix("<") {
            return Version::parse(version).map(Range::Below);
        }
        None
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Version(Vec<u64>);

impl Version {
    fn parse(text: &str) -> Option<Version> {
        if !text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            return None;
        }
        text.split('.')
            .map(|number| number.parse().ok())
            .collect::<Option<Vec<u64>>>()
            .map(Version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_range_is_read() {
        let ranges = [
            ("*", Range::Any),
            ("^1.2.3", Range::Caret(Version(vec![1, 2, 3]))),
            ("~1.3.2", Range::Tilde(Version(vec![1, 3, 2]))),
            (">=1.4.5", Range::AtLeast(Version(vec![1, 4, 5]))),
            (">1.5.2", Range::Above(Version(vec![1, 5, 2]))),
            ("<=1.6.3", Range::AtMost(Version(vec![1, 6, 3]))),
            ("<1.7.2", Range::Below(Version(vec![1, 7, 2]))),
        ];
        for (text, range) in ranges {
            assert_eq!(Range::parse(text), Some(range), "{text}");
        }
    }

    #[test]
    fn a_version_can_have_any_amount_of_numbers() {
        assert_eq!(Version::parse("5"), Some(Version(vec![5])));
        assert_eq!(Version::parse("1.2.3.1"), Some(Version(vec![1, 2, 3, 1])));
    }

    #[test]
    fn anything_else_is_not_a_range() {
        for text in ["", "1.2.3", "^", "^1.x", "^1..2", "^+1", "latest"] {
            assert_eq!(Range::parse(text), None, "{text}");
        }
    }
}
