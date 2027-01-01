#[derive(Debug, PartialEq)]
pub(crate) struct VersionPick {
    text: String,
    range: Range,
    prerelease: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Newest<Commit> {
    pub(crate) version: String,
    pub(crate) commit: Commit,
    pub(crate) newer_prerelease: Option<String>,
}

impl VersionPick {
    pub(crate) fn check(
        range_input: &str,
        prerelease: bool,
        problems: &mut Vec<String>,
    ) -> Option<VersionPick> {
        if let Some(range) = Range::parse(range_input) {
            return Some(VersionPick {
                text: range_input.to_owned(),
                range,
                prerelease,
            });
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

    pub(crate) fn newest<'a, Commit>(
        &self,
        tags: impl Iterator<Item = (&'a str, Commit)>,
    ) -> Result<Newest<Commit>, String> {
        let mut matching: Vec<_> = tags
            .filter_map(|(text, commit)| Some((TaggedVersion::parse(text)?, text, commit)))
            .filter(|(tagged, ..)| self.range.contains(&tagged.version))
            .collect();
        matching.sort_by(|(left, ..), (right, ..)| left.cmp(right));

        let position = matching
            .iter()
            .rposition(|(tagged, ..)| self.prerelease || tagged.stage == Stage::Finished)
            .ok_or_else(|| format!("no tag matches `{}`", self.text))?;
        let newer_prerelease = matching[position + 1..]
            .last()
            .map(|(_, text, _)| (*text).to_owned());
        let (_, text, commit) = matching.swap_remove(position);
        Ok(Newest {
            version: text.to_owned(),
            commit,
            newer_prerelease,
        })
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Range {
    Any,
    Between { from: Version, below: Version },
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
            return Range::up_to(version, next_breaking);
        }
        if let Some(version) = text.strip_prefix("~") {
            return Range::up_to(version, next_minor);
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

    fn up_to(from: &str, limit: fn(&[u64]) -> Version) -> Option<Range> {
        let numbers = parse_numbers(from)?;
        Some(Range::Between {
            below: limit(&numbers),
            from: Version::new(numbers),
        })
    }

    fn contains(&self, version: &Version) -> bool {
        match self {
            Range::Any => true,
            Range::Between { from, below } => version >= from && version < below,
            Range::AtLeast(limit) => version >= limit,
            Range::Above(limit) => version > limit,
            Range::AtMost(limit) => version <= limit,
            Range::Below(limit) => version < limit,
        }
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version(Vec<u64>);

impl Version {
    fn parse(text: &str) -> Option<Version> {
        parse_numbers(text).map(Version::new)
    }

    fn new(mut numbers: Vec<u64>) -> Version {
        while numbers.last() == Some(&0) {
            numbers.pop();
        }
        Version(numbers)
    }
}

fn parse_numbers(text: &str) -> Option<Vec<u64>> {
    if !text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return None;
    }
    text.split('.').map(|number| number.parse().ok()).collect()
}

fn next_breaking(numbers: &[u64]) -> Version {
    let first_above_zero = numbers.iter().position(|number| *number > 0);
    raised_at(first_above_zero.unwrap_or(numbers.len() - 1), numbers)
}

fn next_minor(numbers: &[u64]) -> Version {
    raised_at(1.min(numbers.len() - 1), numbers)
}

fn raised_at(position: usize, numbers: &[u64]) -> Version {
    let mut numbers = numbers[..=position].to_vec();
    numbers[position] = numbers[position].saturating_add(1);
    Version::new(numbers)
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TaggedVersion {
    version: Version,
    stage: Stage,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Prerelease(Vec<WordOrNumber>),
    Finished,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum WordOrNumber {
    Number(u64),
    Word(String),
}

fn words_and_numbers(prerelease: &str) -> Vec<WordOrNumber> {
    prerelease
        .split(|c: char| !c.is_alphanumeric())
        .flat_map(|part| {
            part.as_bytes()
                .chunk_by(|left, right| left.is_ascii_digit() == right.is_ascii_digit())
        })
        .map(|piece| {
            let piece = String::from_utf8_lossy(piece);
            match piece.parse() {
                Ok(number) => WordOrNumber::Number(number),
                Err(_) => WordOrNumber::Word(piece.to_lowercase()),
            }
        })
        .collect()
}

impl TaggedVersion {
    fn parse(text: &str) -> Option<TaggedVersion> {
        let end_of_numbers = text
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(text.len());
        let (numbers, attached) = text.split_at(end_of_numbers);
        let version = Version::parse(numbers.trim_end_matches('.'))?;

        let attached = words_and_numbers(attached);
        let stage = if attached.is_empty() {
            Stage::Finished
        } else {
            Stage::Prerelease(attached)
        };
        Some(TaggedVersion { version, stage })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_range_is_read() {
        let ranges = [
            ("*", Range::Any),
            (
                "^1.2.3",
                Range::Between {
                    from: Version(vec![1, 2, 3]),
                    below: Version(vec![2]),
                },
            ),
            (
                "~1.3.2",
                Range::Between {
                    from: Version(vec![1, 3, 2]),
                    below: Version(vec![1, 4]),
                },
            ),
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
                    text: "^1.2".to_owned(),
                    range: Range::Between {
                        from: Version(vec![1, 2]),
                        below: Version(vec![2])
                    },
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

    #[test]
    fn a_range_contains_the_versions_between_its_limits() {
        for (range, inside, outside) in [
            ("*", vec!["0", "0.0.1", "99.1"], vec![]),
            (
                "^1.2.3",
                vec!["1.2.3", "1.2.3.1", "1.10"],
                vec!["1.2.2", "2", "2.0.0"],
            ),
            ("^1", vec!["1", "1.0.0", "1.9"], vec!["0.9", "2"]),
            (
                "^0.2.3",
                vec!["0.2.3", "0.2.10"],
                vec!["0.2.2", "0.3", "1.0"],
            ),
            ("^0.0.19", vec!["0.0.19"], vec!["0.0.18", "0.0.20", "0.1"]),
            ("^0.0", vec!["0", "0.0.7"], vec!["0.1"]),
            ("^0", vec!["0.0.1", "0.9"], vec!["1"]),
            ("~1.2.3", vec!["1.2.3", "1.2.9"], vec!["1.2.2", "1.3"]),
            ("~1.2", vec!["1.2", "1.2.9"], vec!["1.1", "1.3"]),
            ("~1", vec!["1", "1.9"], vec!["0.9", "2"]),
            (">=1.2", vec!["1.2", "1.2.0", "3"], vec!["1.1.9"]),
            (">1.2", vec!["1.2.1", "3"], vec!["1.2", "1.2.0"]),
            ("<=1.2", vec!["1.1", "1.2", "1.2.0"], vec!["1.2.1"]),
            ("<1.2", vec!["1.1.9"], vec!["1.2", "1.2.0"]),
        ] {
            let contains = |version| {
                Range::parse(range)
                    .unwrap()
                    .contains(&Version::parse(version).unwrap())
            };
            for version in inside {
                assert!(contains(version), "{range} should contain {version}");
            }
            for version in outside {
                assert!(!contains(version), "{range} should not contain {version}");
            }
        }
    }

    #[test]
    fn versions_are_compared_by_number() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("1.10") > version("1.9"));
        assert!(version("1.2.3.1") > version("1.2.3"));
        assert_eq!(version("1.2"), version("1.2.0"));
    }

    #[test]
    fn a_tag_is_a_version_with_an_optional_prerelease() {
        for (text, numbers, finished) in [
            ("1.2.3", vec![1, 2, 3], true),
            ("5", vec![5], true),
            ("1.4.0-rc1", vec![1, 4, 0], false),
            ("1.4.0rc1", vec![1, 4, 0], false),
            ("1.4.0-beta.4", vec![1, 4, 0], false),
            ("1.4.rc1", vec![1, 4], false),
        ] {
            let tagged = TaggedVersion::parse(text).unwrap();
            assert_eq!(tagged.version, Version::new(numbers), "{text}");
            assert_eq!(tagged.stage == Stage::Finished, finished, "{text}");
        }
    }

    #[test]
    fn a_tag_without_a_number_at_the_start_is_not_a_version() {
        for text in ["", "latest", "nixos-24.05", "v1.2.3", ".5", "1..2"] {
            assert_eq!(TaggedVersion::parse(text), None, "{text}");
        }
    }

    #[test]
    fn tags_are_ordered_from_old_to_new() {
        let oldest_first = [
            "1.3.0",
            "1.4.0-alpha",
            "1.4.0-beta",
            "1.4.0-beta.4",
            "1.4.0-RC1",
            "1.4.0-rc2",
            "1.4.0-rc.10",
            "1.4.0",
            "1.10.0-rc1",
            "1.10.0",
        ];
        for pair in oldest_first.windows(2) {
            let [older, newer] = [pair[0], pair[1]].map(|text| TaggedVersion::parse(text).unwrap());
            assert!(
                older < newer,
                "{} should be older than {}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn the_spelling_of_a_prerelease_does_not_matter() {
        let parse = |text| TaggedVersion::parse(text).unwrap();
        assert_eq!(parse("1.4.0-rc1"), parse("1.4rc.1"));
        assert_ne!(parse("1.4.0-rc1"), parse("1.4.0"));
    }

    #[test]
    fn the_newest_version_in_the_range_is_picked() {
        let tags = [
            "1.2.0",
            "1.10.0",
            "1.9.0",
            "1.11.0-rc1",
            "2.0.0-rc1",
            "0.9",
            "latest",
        ];
        for (range, prerelease, newest) in [
            ("^1.2", false, Some("1.10.0")),
            ("^1.2", true, Some("1.11.0-rc1")),
            ("*", false, Some("1.10.0")),
            ("*", true, Some("2.0.0-rc1")),
            ("<1", false, Some("0.9")),
            (">=2", false, None),
            ("^3", true, None),
        ] {
            let version_pick = VersionPick {
                text: range.to_owned(),
                range: Range::parse(range).unwrap(),
                prerelease,
            };
            let picked = version_pick.newest(tags.into_iter().map(|tag| (tag, ())));
            assert_eq!(
                picked.ok().map(|newest| newest.version).as_deref(),
                newest,
                "{range} {prerelease}"
            );
        }
    }

    #[test]
    fn a_newer_prerelease_is_mentioned() {
        for (range, prerelease, expected) in [
            ("^1", false, Some("1.1.1-rc2")),
            ("*", false, Some("2.0.0-beta")),
            ("^1", true, None),
            ("~1.0", false, None),
        ] {
            let pick = VersionPick {
                text: range.to_owned(),
                range: Range::parse(range).unwrap(),
                prerelease,
            };
            let tags = [
                "1.0.0-rc1",
                "1.0.0",
                "1.1.0",
                "1.1.1-rc1",
                "1.1.1-rc2",
                "2.0.0-beta",
            ];
            let newest = pick.newest(tags.into_iter().map(|tag| (tag, ()))).unwrap();
            assert_eq!(newest.newer_prerelease.as_deref(), expected, "{range}");
        }
    }
}
