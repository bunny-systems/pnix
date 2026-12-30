#[derive(Debug, PartialEq)]
pub(crate) struct VersionPick {
    range: Range,
    prerelease: bool,
}

impl VersionPick {
    pub(crate) fn check(
        range_input: &str,
        prerelease: bool,
        problems: &mut Vec<String>,
    ) -> Option<VersionPick> {
        if let Some(range) = Range::parse(range_input) {
            return Some(VersionPick { range, prerelease });
        }

        if Version::parse(range_input).is_some() {
            problems.push(format!(
                "use `tag` for one exact version, or `^{range_input}` for a range"
            ));
        } else {
            problems.push(format!(
                "`{range_input}` is not a range, use one like `^1.2`"
            ));
        }
        None
    }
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

    fn check(range: &str) -> (Option<VersionPick>, Vec<String>) {
        let mut problems = Vec::new();
        let version_pick = VersionPick::check(range, true, &mut problems);
        (version_pick, problems)
    }

    #[test]
    fn a_range_becomes_a_version_pick() {
        assert_eq!(
            check("^1.2"),
            (
                Some(VersionPick {
                    range: Range::Caret(Version(vec![1, 2])),
                    prerelease: true,
                }),
                vec![]
            )
        );
    }

    #[test]
    fn a_bare_version_points_to_tag() {
        assert_eq!(
            check("1.2.3"),
            (
                None,
                vec!["use `tag` for one exact version, or `^1.2.3` for a range".to_owned()]
            )
        );
    }

    #[test]
    fn an_unreadable_range_is_a_problem() {
        assert_eq!(
            check("^1.x"),
            (
                None,
                vec!["`^1.x` is not a range, use one like `^1.2`".to_owned()]
            )
        );
    }
}
