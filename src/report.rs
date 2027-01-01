use std::collections::BTreeMap;
use std::time::Duration;

use crate::hosts::compare_url;
use crate::lock::{Lock, LockEntry, Locked};
use crate::patch::LockedPatch;
use crate::pull_request::PullRequest;
use crate::update::{Outcome, Update};

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tone {
    Plain,
    Old,
    New,
    Frozen,
    Failed,
    Warning,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Part {
    pub(crate) tone: Tone,
    pub(crate) text: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) state: Vec<Part>,
    pub(crate) age: Option<String>,
    pub(crate) details: Vec<Vec<Part>>,
}

pub(crate) fn rows(update: &Update, old: &Lock, links: bool) -> Vec<Row> {
    update
        .outcomes
        .iter()
        .map(|(name, outcome)| {
            let entries = Entries {
                old: old.pins.get(name),
                new: update.lock.pins.get(name),
                not_fixed: &update.not_fixed,
            };
            entries.row(name, outcome, links)
        })
        .collect()
}

pub(crate) fn summary(outcomes: &BTreeMap<String, Outcome>, took: Duration) -> String {
    let count = |is_counted: fn(&Outcome) -> bool, word: &str| {
        let count = outcomes
            .values()
            .filter(|outcome| is_counted(outcome))
            .count();
        (count > 0).then(|| format!("{count} {word}"))
    };
    let counts: Vec<String> = [
        count(|outcome| matches!(outcome, Outcome::Updated), "updated"),
        count(|outcome| matches!(outcome, Outcome::New), "new"),
        count(
            |outcome| matches!(outcome, Outcome::DeclarationChanged),
            "declared differently",
        ),
        count(|outcome| matches!(outcome, Outcome::Unchanged), "unchanged"),
        count(|outcome| matches!(outcome, Outcome::Frozen), "frozen"),
        count(|outcome| matches!(outcome, Outcome::Removed), "removed"),
        count(|outcome| matches!(outcome, Outcome::Failed(_)), "failed"),
    ]
    .into_iter()
    .flatten()
    .collect();

    format!(
        "{}: {}, {:.1}s",
        amount(outcomes.len(), "pin"),
        counts.join(", "),
        took.as_secs_f64()
    )
}

pub(crate) fn amount(count: usize, word: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {word}{ending}")
}

struct Entries<'a> {
    old: Option<&'a LockEntry>,
    new: Option<&'a LockEntry>,
    not_fixed: &'a BTreeMap<String, String>,
}

impl Entries<'_> {
    fn row(&self, name: &str, outcome: &Outcome, links: bool) -> Row {
        let now = self.new.and_then(|entry| label(&entry.locked));
        let mut row = Row {
            name: name.to_owned(),
            state: Vec::new(),
            age: None,
            details: Vec::new(),
        };
        match outcome {
            Outcome::New => {
                row.state = vec![match now {
                    Some(now) => new(format!("new at {now}")),
                    None => new("new"),
                }];
                row.age = self.new.and_then(|entry| entry.locked.date).map(day);
            }
            Outcome::Updated => {
                row.state = self.change();
                row.age = self.time_between().map(age);
                row.details.extend(self.changed_patches());
                if links {
                    row.details.extend(self.link());
                }
                if self.time_between().is_some_and(|seconds| seconds < 0) {
                    row.details.push(warning("older than before"));
                }
            }
            Outcome::DeclarationChanged => row.state = vec![plain("declaration changed")],
            Outcome::Unchanged => {
                row.state = vec![plain(with_label(now, "no change"))];
            }
            Outcome::Frozen => {
                row.state = vec![part(
                    Tone::Frozen,
                    now.map_or("frozen".to_owned(), |now| format!("frozen at {now}")),
                )];
            }
            Outcome::Removed => row.state = vec![plain("removed, no longer declared")],
            Outcome::Failed(error) => {
                let mut lines = error.lines();
                let stays = match (self.old, now) {
                    (None, _) => String::new(),
                    (Some(_), None) => ", stays as it is".to_owned(),
                    (Some(_), Some(now)) => format!(", stays at {now}"),
                };
                row.state = vec![
                    part(Tone::Failed, "failed"),
                    plain(format!("{stays}: {}", lines.next().unwrap_or_default())),
                ];
                row.details.extend(lines.map(|line| vec![plain(line)]));
            }
        }
        if !matches!(outcome, Outcome::Failed(_)) {
            row.details.extend(self.moving_patches());
        }
        row
    }

    fn change(&self) -> Vec<Part> {
        let (Some(old), Some(new_entry)) = (self.old, self.new) else {
            return Vec::new();
        };
        let (from, to) = (label(&old.locked), label(&new_entry.locked));
        if from != to {
            return vec![
                part(Tone::Old, from.unwrap_or_else(|| "unknown".to_owned())),
                plain(" → "),
                new(to.unwrap_or_else(|| "unknown".to_owned())),
            ];
        }
        vec![new(if old.locked.fetch == new_entry.locked.fetch {
            "patches changed"
        } else if old.locked.fetch.hash == new_entry.locked.fetch.hash {
            "same content, downloaded in another way"
        } else {
            "content changed"
        })]
    }

    fn time_between(&self) -> Option<i64> {
        let date = |entry: Option<&LockEntry>| entry?.locked.date;
        Some(date(self.new)? - date(self.old)?).filter(|seconds| *seconds != 0)
    }

    fn changed_patches(&self) -> Vec<Vec<Part>> {
        let (Some(old), Some(new)) = (self.old, self.new) else {
            return Vec::new();
        };
        let (old, patches) = (&old.locked.patches, &new.locked.patches);
        let declared = new.declaration.patches.as_deref().unwrap_or_default();

        let changed = (0..patches.len())
            .filter(|&index| old.get(index) != Some(&patches[index]))
            .map(|index| {
                let word = if index < old.len() {
                    "changed"
                } else {
                    "added"
                };
                let name = declared.get(index).map(|patch| short_name(patch));
                let name = name.map_or(String::new(), |name| format!(" ({name})"));
                vec![plain(format!("patch {} {word}{name}", index + 1))]
            });
        let removed = (patches.len()..old.len())
            .map(|index| vec![plain(format!("patch {} removed", index + 1))]);
        changed.chain(removed).collect()
    }

    fn moving_patches(&self) -> Vec<Vec<Part>> {
        let Some(entry) = self.new else {
            return Vec::new();
        };
        let declared = entry.declaration.patches.iter().flatten();
        (1..)
            .zip(declared.zip(&entry.locked.patches))
            .filter(|(_, (declared, locked))| can_move(declared, locked))
            .flat_map(|(number, (_, locked))| {
                let url = locked.name();
                let reason = self.not_fixed.get(url).into_iter();
                let moving = format!("patch {number} has no fixed url and can change: {url}");
                std::iter::once(warning(&moving)).chain(
                    reason
                        .flat_map(|reason| reason.lines())
                        .map(|line| vec![plain(line)]),
                )
            })
            .collect()
    }

    fn link(&self) -> Option<Vec<Part>> {
        let new = self.new?;
        let source = new.declaration.source.as_deref()?;
        let (from, to) = (
            self.old?.locked.commit.as_deref()?,
            new.locked.commit.as_deref()?,
        );
        let url = compare_url(source, shortened(from, 12), shortened(to, 12));
        let url = url.filter(|_| from != to)?;
        Some(vec![part(Tone::Old, url)])
    }
}

fn can_move(declared: &str, locked: &LockedPatch) -> bool {
    match locked {
        LockedPatch::Url { url, .. } => {
            PullRequest::parse(declared).is_some_and(|request| !request.is_fixed_url(url))
        }
        LockedPatch::File { .. } => false,
    }
}

// What a user recognises: the version, otherwise the commit, otherwise the day.
fn label(locked: &Locked) -> Option<String> {
    let commit = locked.commit.as_deref();
    let commit = commit.map(|commit| shortened(commit, 7).to_owned());
    locked
        .version
        .clone()
        .or(commit)
        .or_else(|| locked.date.map(day))
}

fn shortened(commit: &str, length: usize) -> &str {
    commit.get(..length).unwrap_or(commit)
}

fn with_label(label: Option<String>, text: &str) -> String {
    label.map_or(text.to_owned(), |label| format!("{label} {text}"))
}

fn short_name(patch: &str) -> String {
    let without_ending = patch
        .strip_suffix(".diff")
        .or_else(|| patch.strip_suffix(".patch"));
    match (patch.contains("://"), without_ending) {
        (true, Some(url)) => {
            let parts: Vec<&str> = url.rsplitn(3, '/').take(2).collect();
            format!("{}/{}", parts[1], parts[0])
        }
        _ => patch.to_owned(),
    }
}

fn age(seconds: i64) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let seconds = seconds.abs();
    if seconds >= 2 * DAY {
        format!("{sign}{} days", seconds / DAY)
    } else if seconds >= DAY {
        format!("{sign}1 day")
    } else if seconds >= HOUR {
        format!("{sign}{}h", seconds / HOUR)
    } else {
        format!("{sign}{}min", seconds / MINUTE)
    }
}

// The years are counted from March, so that a leap day is the last one.
fn day(date: i64) -> String {
    const DAYS_IN_400_YEARS: i64 = 146_097;
    let days = date.div_euclid(DAY) + 719_468;
    let (era, day) = (
        days.div_euclid(DAYS_IN_400_YEARS),
        days.rem_euclid(DAYS_IN_400_YEARS),
    );
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let (month, next_year) = if month < 10 {
        (month + 3, 0)
    } else {
        (month - 9, 1)
    };
    format!("{}-{month:02}-{day:02}", year + era * 400 + next_year)
}

fn part(tone: Tone, text: impl Into<String>) -> Part {
    Part {
        tone,
        text: text.into(),
    }
}

fn plain(text: impl Into<String>) -> Part {
    part(Tone::Plain, text)
}

fn new(text: impl Into<String>) -> Part {
    part(Tone::New, text)
}

fn warning(text: &str) -> Vec<Part> {
    vec![part(Tone::Warning, "warning:"), plain(format!(" {text}"))]
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn lock(pins: Value) -> Lock {
        Lock::new(serde_json::from_value(pins).unwrap())
    }

    fn pin(commit: &str, date: i64, more: Value) -> Value {
        let url = format!("https://github.com/foo/bar/archive/{commit}.tar.gz");
        let mut locked = json!({
            "fetch": { "kind": "fetchTarball", "url": url, "hash": commit },
            "commit": commit,
            "date": date,
            "patches": [],
        });
        for (name, value) in more.as_object().unwrap() {
            locked[name] = value.clone();
        }
        let declaration = json!({
            "source": "https://github.com/foo/bar",
            "patches": ["https://github.com/foo/bar/pull/12.diff"],
        });
        json!({ "declaration": declaration, "locked": locked })
    }

    fn patch(url: &str) -> Value {
        json!({ "patches": [{ "url": url, "hash": url }] })
    }

    // One line per row, every detail on its own line.
    fn shown(outcome: Outcome, old: Option<Value>, new: Option<Value>, links: bool) -> Vec<String> {
        let as_lock = |pin: Option<Value>| lock(pin.map_or(json!({}), |pin| json!({ "foo": pin })));
        let update = Update {
            lock: as_lock(new),
            outcomes: BTreeMap::from([("foo".to_owned(), outcome)]),
            not_fixed: BTreeMap::from([(NOT_FIXED.to_owned(), "no answer".to_owned())]),
        };
        let text = |parts: &[Part]| {
            parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>()
        };
        let row = rows(&update, &as_lock(old), links).remove(0);
        let age = row.age.map_or(String::new(), |age| format!(" | {age}"));
        let mut lines = vec![text(&row.state) + &age];
        lines.extend(row.details.iter().map(|detail| text(detail)));
        lines
    }

    const NOT_FIXED: &str = "https://github.com/foo/bar/pull/13.diff";
    const OLD: &str = "08188e722768aaaaaa";
    const NEW: &str = "5c2a91f33333bbbbbb";

    #[test]
    fn a_new_commit_shows_how_far_it_moved() {
        let old = pin(OLD, 0, json!({}));
        let updated = |date: i64, more: Value, links: bool| {
            let new = pin(NEW, date, more);
            shown(Outcome::Updated, Some(old.clone()), Some(new), links)
        };
        assert_eq!(
            updated(3 * DAY, json!({}), false),
            ["08188e7 → 5c2a91f | +3 days"]
        );
        assert_eq!(
            updated(-5 * HOUR, json!({}), false),
            ["08188e7 → 5c2a91f | -5h", "warning: older than before"]
        );
        assert_eq!(
            updated(DAY, json!({}), true),
            [
                "08188e7 → 5c2a91f | +1 day",
                "https://github.com/foo/bar/compare/08188e722768...5c2a91f33333"
            ]
        );
        let same_hash = json!({ "commit": OLD, "fetch": {
            "kind": "fetchGit", "url": "", "rev": OLD, "submodules": false, "hash": OLD,
        } });
        assert_eq!(
            updated(0, same_hash, false),
            ["same content, downloaded in another way"]
        );
        assert_eq!(
            updated(0, json!({ "version": "2.0" }), false),
            ["08188e7 → 2.0"]
        );
    }

    #[test]
    fn a_changed_patch_is_named() {
        let fixed = |end: &str| {
            patch(&format!(
                "https://github.com/foo/bar/compare/a...{end}.diff"
            ))
        };
        let updated = |from: Value, to: Value| {
            let (old, new) = (pin(OLD, 0, from), pin(OLD, 0, to));
            shown(Outcome::Updated, Some(old), Some(new), false)
        };
        assert_eq!(
            updated(fixed("b"), fixed("c")),
            ["patches changed", "patch 1 changed (pull/12)"]
        );
        assert_eq!(
            updated(json!({}), fixed("c")),
            ["patches changed", "patch 1 added (pull/12)"]
        );
        assert_eq!(
            updated(fixed("b"), json!({})),
            ["patches changed", "patch 1 removed"]
        );
    }

    #[test]
    fn a_patch_without_a_fixed_url_is_a_warning() {
        let moving = patch("https://github.com/foo/bar/pull/12.diff");
        let pin = pin(OLD, 0, moving);
        assert_eq!(
            shown(Outcome::Unchanged, Some(pin.clone()), Some(pin), false),
            [
                "08188e7 no change",
                "warning: patch 1 has no fixed url and can change: https://github.com/foo/bar/pull/12.diff"
            ]
        );

        let failed = self::pin(OLD, 0, patch(NOT_FIXED));
        assert_eq!(
            shown(Outcome::New, None, Some(failed), false)[1..],
            [
                "warning: patch 1 has no fixed url and can change: https://github.com/foo/bar/pull/13.diff",
                "no answer"
            ]
        );
    }

    #[test]
    fn every_other_outcome_has_its_own_words() {
        let pin = || Some(pin(OLD, 951_782_400, json!({})));
        let failed = || Outcome::Failed("no answer\nmore".to_owned());
        assert_eq!(
            shown(Outcome::New, None, pin(), false),
            ["new at 08188e7 | 2000-02-29"]
        );
        assert_eq!(
            shown(Outcome::Frozen, pin(), pin(), false),
            ["frozen at 08188e7"]
        );
        assert_eq!(
            shown(Outcome::Removed, pin(), None, false),
            ["removed, no longer declared"]
        );
        assert_eq!(
            shown(Outcome::DeclarationChanged, pin(), pin(), false),
            ["declaration changed"]
        );
        assert_eq!(
            shown(failed(), pin(), pin(), false),
            ["failed, stays at 08188e7: no answer", "more"]
        );
        assert_eq!(
            shown(failed(), None, None, false),
            ["failed: no answer", "more"]
        );
    }

    #[test]
    fn the_day_is_the_same_as_in_a_calendar() {
        let days = [
            (0, "1970-01-01"),
            (951_782_399, "2000-02-28"),
            (951_868_800, "2000-03-01"),
            (1_798_761_599, "2026-12-31"),
            (4_107_542_400, "2100-03-01"),
        ];
        for (date, expected) in days {
            assert_eq!(day(date), expected);
        }
    }

    #[test]
    fn the_summary_only_names_what_happened() {
        let outcomes = BTreeMap::from([
            ("a".to_owned(), Outcome::Updated),
            ("b".to_owned(), Outcome::Updated),
            ("c".to_owned(), Outcome::Failed(String::new())),
        ]);
        assert_eq!(
            summary(&outcomes, Duration::from_millis(3140)),
            "3 pins: 2 updated, 1 failed, 3.1s"
        );
    }
}
