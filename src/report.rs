use std::collections::BTreeMap;
use std::time::Duration;

use crate::hosts::compare_url;
use crate::lock::{Lock, LockEntry, Locked, Note};
use crate::patch::LockedPatch;
use crate::pull_request::PullRequest;
use crate::update::{Action, Outcome, Update};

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

// In the order they are shown, so that failures are next to the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    Updated,
    Outdated,
    New,
    DeclaredDifferently,
    Removed,
    Unchanged,
    UpToDate,
    Frozen,
    Failed,
}

impl Group {
    fn of(outcome: &Outcome, action: Action) -> Group {
        match (outcome, action) {
            (Outcome::New, _) => Group::New,
            (Outcome::Updated, Action::Update | Action::Force | Action::Stay) => Group::Updated,
            (Outcome::Updated, Action::Look) => Group::Outdated,
            (Outcome::DeclarationChanged, _) => Group::DeclaredDifferently,
            (Outcome::Unchanged, Action::Update | Action::Force | Action::Stay) => Group::Unchanged,
            (Outcome::Unchanged, Action::Look) => Group::UpToDate,
            (Outcome::Frozen, _) => Group::Frozen,
            (Outcome::Removed, _) => Group::Removed,
            (Outcome::Failed(_), _) => Group::Failed,
        }
    }

    pub(crate) fn title(self) -> Part {
        match self {
            Group::Updated => part(Tone::New, "Updated"),
            Group::Outdated => part(Tone::New, "Outdated"),
            Group::New => part(Tone::New, "New"),
            Group::DeclaredDifferently => plain("Declared differently"),
            Group::Removed => plain("Removed"),
            Group::Unchanged => part(Tone::Old, "Unchanged"),
            Group::UpToDate => part(Tone::Old, "Up to date"),
            Group::Frozen => part(Tone::Frozen, "Frozen"),
            Group::Failed => part(Tone::Failed, "Failed"),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) version: Option<Part>,
    pub(crate) next_version: Option<Part>,
    pub(crate) age: Option<String>,
    pub(crate) note: Option<Part>,
    pub(crate) details: Vec<Vec<Part>>,
}

pub(crate) fn sections(
    update: &Update,
    old: &Lock,
    action: Action,
    links: bool,
) -> BTreeMap<Group, Vec<Row>> {
    let mut sections: BTreeMap<Group, Vec<Row>> = BTreeMap::new();
    for (name, outcome) in &update.outcomes {
        let entries = Entries {
            old: old.pins.get(name),
            new: update.lock.pins.get(name),
            not_fixed: &update.not_fixed,
            notes: update.notes.get(name).map_or(&[], Vec::as_slice),
        };
        sections
            .entry(Group::of(outcome, action))
            .or_default()
            .push(entries.row(name, outcome, links));
    }
    sections
}

pub(crate) fn summary(pins: usize, took: Duration, action: Action) -> String {
    let ending = match action {
        Action::Update | Action::Force | Action::Stay => "",
        Action::Look => ", nothing was changed",
    };
    format!(
        "{} in {:.1}s{ending}",
        amount(pins, "pin"),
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
    notes: &'a [Note],
}

impl Entries<'_> {
    fn changed_fields(&self) -> Option<String> {
        let fields = self
            .new?
            .declaration
            .different_fields(&self.old?.declaration);
        (!fields.is_empty()).then(|| format!("`{}` changed", fields.join("`, `")))
    }

    fn row(&self, name: &str, outcome: &Outcome, links: bool) -> Row {
        let now = self.new.or(self.old).and_then(|entry| label(&entry.locked));
        let version = |tone: Tone| now.clone().map(|now| part(tone, now));
        let mut row = Row {
            name: name.to_owned(),
            version: version(Tone::Plain),
            next_version: None,
            age: None,
            note: None,
            details: Vec::new(),
        };
        match outcome {
            Outcome::New => {
                row.version = version(Tone::New);
                let day = self.new.and_then(|entry| entry.locked.date).map(day);
                row.age = day.filter(|day| now.as_ref() != Some(day));
            }
            Outcome::Updated => {
                self.show_change(&mut row);
                row.details.extend(self.changed_patches());
                if links {
                    row.details.extend(self.link());
                }
                if self.time_between().is_some_and(|seconds| seconds < 0) {
                    row.details.push(warning("older than before"));
                }
            }
            Outcome::DeclarationChanged => row.note = self.changed_fields().map(plain),
            Outcome::Unchanged => {}
            Outcome::Frozen => row.version = version(Tone::Frozen),
            Outcome::Removed => row.version = version(Tone::Old),
            Outcome::Failed(error) => {
                let mut lines = error.lines();
                row.note = lines.next().map(plain);
                row.details.extend(lines.map(|line| vec![plain(line)]));
            }
        }
        if !matches!(outcome, Outcome::Failed(_)) {
            row.details.extend(self.merged_patches());
            row.details.extend(self.moving_patches());
        }
        row.details.extend(self.notes.iter().map(|note| match note {
            Note::Info(text) => vec![plain(text)],
            Note::Warning(text) => warning(text),
        }));
        row
    }

    fn show_change(&self, row: &mut Row) {
        let (Some(old), Some(new_entry)) = (self.old, self.new) else {
            return;
        };
        let age = self.time_between().map(age);
        let from = label(&old.locked);
        if let Some(to) = label(&new_entry.locked).filter(|to| from.as_ref() != Some(to)) {
            let from = from.unwrap_or_else(|| "unknown".to_owned());
            row.version = Some(part(Tone::Old, from));
            row.next_version = Some(new(to));
            row.age = age;
            return;
        }
        row.version = from.map(plain);

        let (old, now) = (&old.locked, &new_entry.locked);
        let what = match (&old.fetch.hash, &now.fetch.hash) {
            _ if old.fetch == now.fetch => "patches changed",
            (Some(old), Some(now)) if old == now => "same content, downloaded in another way",
            (_, Some(_)) => "content changed",
            (_, None) if now.commit.is_some() => "downloaded in another way",
            (_, None) => "source changed",
        };
        let age = age.map_or(String::new(), |age| format!(", {age}"));
        row.note = Some(new(format!("{what}{age}")));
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
            .filter(|&index| {
                !old.get(index)
                    .is_some_and(|old| old.is_same(&patches[index]))
            })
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

    fn merged_patches(&self) -> Vec<Vec<Part>> {
        let Some(entry) = self.new else {
            return Vec::new();
        };
        let declared = entry.declaration.patches.iter().flatten();
        (1..)
            .zip(declared.zip(&entry.locked.patches))
            .filter(|(_, (_, locked))| locked.is_merged())
            .map(|(number, (declared, _))| {
                warning(&format!(
                    "patch {number} is already in the source, remove it: {declared}"
                ))
            })
            .collect()
    }

    fn moving_patches(&self) -> Vec<Vec<Part>> {
        let Some(entry) = self.new else {
            return Vec::new();
        };
        let declared = entry.declaration.patches.iter().flatten();
        (1..)
            .zip(declared.zip(&entry.locked.patches))
            .filter(|(_, (declared, locked))| !locked.is_merged() && can_move(declared, locked))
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
        shown_after(Action::Update, outcome, old, new, links)
    }

    fn shown_after(
        action: Action,
        outcome: Outcome,
        old: Option<Value>,
        new: Option<Value>,
        links: bool,
    ) -> Vec<String> {
        let as_lock = |pin: Option<Value>| lock(pin.map_or(json!({}), |pin| json!({ "foo": pin })));
        let update = Update {
            lock: as_lock(new),
            outcomes: BTreeMap::from([("foo".to_owned(), outcome)]),
            not_fixed: BTreeMap::from([(NOT_FIXED.to_owned(), "no answer".to_owned())]),
            notes: BTreeMap::new(),
        };
        let text = |parts: &[Part]| {
            parts
                .iter()
                .map(|part| part.text.as_str())
                .collect::<String>()
        };
        let (group, row) = sections(&update, &as_lock(old), action, links)
            .into_iter()
            .map(|(group, mut rows)| (group, rows.remove(0)))
            .next()
            .unwrap();
        let columns = [
            Some(group.title().text),
            row.version.map(|part| part.text),
            row.next_version.map(|part| format!("→ {}", part.text)),
            row.age,
            row.note.map(|part| part.text),
        ];
        let mut lines = vec![
            columns
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" | "),
        ];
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
            ["Updated | 08188e7 | → 5c2a91f | +3 days"]
        );
        assert_eq!(
            updated(-5 * HOUR, json!({}), false),
            [
                "Updated | 08188e7 | → 5c2a91f | -5h",
                "warning: older than before"
            ]
        );
        assert_eq!(
            updated(DAY, json!({}), true),
            [
                "Updated | 08188e7 | → 5c2a91f | +1 day",
                "https://github.com/foo/bar/compare/08188e722768...5c2a91f33333"
            ]
        );
        let without_hash = |more: Value| {
            let mut new = pin(OLD, 0, more);
            new["locked"]["fetch"] = json!({ "kind": "fetchTarball", "url": "other" });
            shown(Outcome::Updated, Some(old.clone()), Some(new), false)
        };
        assert_eq!(
            without_hash(json!({})),
            ["Updated | 08188e7 | downloaded in another way"]
        );
        assert_eq!(
            without_hash(json!({ "commit": null, "date": null })),
            ["Updated | 08188e7 | source changed"]
        );
        let same_hash = json!({ "commit": OLD, "fetch": {
            "kind": "fetchGit", "url": "", "rev": OLD, "submodules": false, "hash": OLD,
        } });
        assert_eq!(
            updated(0, same_hash, false),
            ["Updated | 08188e7 | same content, downloaded in another way"]
        );
        assert_eq!(
            updated(0, json!({ "version": "2.0" }), false),
            ["Updated | 08188e7 | → 2.0"]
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
            [
                "Updated | 08188e7 | patches changed",
                "patch 1 changed (pull/12)"
            ]
        );
        assert_eq!(
            updated(json!({}), fixed("c")),
            [
                "Updated | 08188e7 | patches changed",
                "patch 1 added (pull/12)"
            ]
        );
        assert_eq!(
            updated(fixed("b"), json!({})),
            ["Updated | 08188e7 | patches changed", "patch 1 removed"]
        );
    }

    #[test]
    fn a_merged_patch_can_be_removed() {
        let url = "https://github.com/foo/bar/pull/12.diff";
        let merged = json!({ "patches": [{ "url": url, "hash": url, "merged": true }] });
        let before = pin(OLD, 0, patch(url));
        assert_eq!(
            shown(
                Outcome::Updated,
                Some(before),
                Some(pin(NEW, 0, merged)),
                false
            ),
            [
                "Updated | 08188e7 | → 5c2a91f",
                "warning: patch 1 is already in the source, remove it: https://github.com/foo/bar/pull/12.diff"
            ]
        );
    }

    #[test]
    fn a_patch_without_a_fixed_url_is_a_warning() {
        let moving = patch("https://github.com/foo/bar/pull/12.diff");
        let pin = pin(OLD, 0, moving);
        assert_eq!(
            shown(Outcome::Unchanged, Some(pin.clone()), Some(pin), false),
            [
                "Unchanged | 08188e7",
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
        let grouped = || {
            let mut pin = pin(OLD, 0, json!({}));
            pin["declaration"]["groups"] = json!(["terminal"]);
            pin["declaration"]["flake"] = json!(false);
            Some(pin)
        };
        let pin = || Some(pin(OLD, 951_782_400, json!({})));
        let failed = || Outcome::Failed("no answer\nmore".to_owned());
        assert_eq!(
            shown(Outcome::New, None, pin(), false),
            ["New | 08188e7 | 2000-02-29"]
        );
        assert_eq!(
            shown(Outcome::Frozen, pin(), pin(), false),
            ["Frozen | 08188e7"]
        );
        assert_eq!(
            shown(Outcome::Removed, pin(), None, false),
            ["Removed | 08188e7"]
        );
        assert_eq!(
            shown(Outcome::DeclarationChanged, pin(), grouped(), false),
            ["Declared differently | 08188e7 | `flake`, `groups` changed"]
        );
        assert_eq!(
            shown(failed(), pin(), pin(), false),
            ["Failed | 08188e7 | no answer", "more"]
        );
        assert_eq!(
            shown(failed(), None, None, false),
            ["Failed | no answer", "more"]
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
    fn looking_has_its_own_titles() {
        let title = |outcome: Outcome| {
            let pin = || Some(pin(OLD, 0, json!({})));
            shown_after(Action::Look, outcome, pin(), pin(), false).remove(0)
        };
        assert!(title(Outcome::Updated).starts_with("Outdated | 08188e7"));
        assert_eq!(title(Outcome::Unchanged), "Up to date | 08188e7");
        assert_eq!(title(Outcome::Frozen), "Frozen | 08188e7");
    }
}
