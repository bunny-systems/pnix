use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::Sender;

use crate::check::{Problem, check, pin_and_files};
use crate::collect::Collected;
use crate::declaration::Declaration;
use crate::layout::{paths_outside, surprises};
use crate::lock::{Created, Held, Lock, LockEntry, Note, declaration_in};
use crate::nix::hash_file;
use crate::parallel::in_parallel;
use crate::patch::LockedPatch;
use crate::pin::Pin;
use crate::select::Selection;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    Update,
    Force,
    Stay,
    Look,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Update {
    pub(crate) lock: Lock,
    pub(crate) outcomes: BTreeMap<String, Outcome>,
    pub(crate) not_fixed: BTreeMap<String, String>,
    pub(crate) notes: BTreeMap<String, Vec<Note>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Outcome {
    New,
    Updated,
    DeclarationChanged,
    Unchanged,
    Frozen,
    Removed,
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub(crate) enum Progress {
    Planned(Vec<String>),
    LookingUp(String),
    Downloading(String),
    Done(String),
}

struct Task<'a> {
    pin: Pin,
    declaration: &'a Declaration,
    old: Option<&'a LockEntry>,
    step: Step,
}

pub(crate) fn update(
    collected: &[Collected],
    old: &Lock,
    project: &Path,
    selection: &Selection,
    action: Action,
    progress: &Sender<Progress>,
) -> Result<Update, Vec<Problem>> {
    let tasks = plan(collected, old, project, selection, action)?;
    let names = tasks.iter().map(|task| task.pin.name.clone()).collect();
    tell(progress, Progress::Planned(names));

    let (mut pins, mut outcomes) = match selection {
        Selection::Everything => (BTreeMap::new(), all_removed(old)),
        Selection::Only(_) => (old.pins.clone(), BTreeMap::new()),
    };
    let mut not_fixed = BTreeMap::new();
    let mut notes = BTreeMap::new();
    for done in in_parallel(&tasks, |task| task.run(project, action, progress)) {
        pins.extend(done.entry.map(|entry| (done.name.clone(), entry)));
        outcomes.insert(done.name.clone(), done.outcome);
        notes.insert(done.name, done.notes);
        not_fixed.extend(done.not_fixed);
    }
    Ok(Update {
        lock: Lock::new(pins),
        outcomes,
        not_fixed,
        notes,
    })
}

// Nobody has to listen.
pub(crate) fn tell(progress: &Sender<Progress>, news: Progress) {
    let _ = progress.send(news);
}

// What is still declared replaces its outcome.
fn all_removed(old: &Lock) -> BTreeMap<String, Outcome> {
    old.pins
        .keys()
        .map(|name| (name.clone(), Outcome::Removed))
        .collect()
}

fn plan<'a>(
    collected: &'a [Collected],
    old: &'a Lock,
    project: &Path,
    selection: &Selection,
    action: Action,
) -> Result<Vec<Task<'a>>, Vec<Problem>> {
    let mut tasks = Vec::new();
    let mut problems = Vec::new();
    let pins = check(collected)?;
    for pin in pins {
        let is_selected = selection.contains(&pin.name);
        let entries: Vec<&Collected> = collected
            .iter()
            .filter(|entry| entry.name == pin.name)
            .collect();
        let declaration = &entries[0].declaration;
        let old = old.pins.get(&pin.name);
        let action = if is_selected { action } else { Action::Update };
        match next_step(&pin.name, declaration, old, project, action) {
            Ok(step) => {
                let step = if is_selected {
                    Some(step)
                } else {
                    old.and_then(|old| apply_options(declaration, old))
                };
                tasks.extend(step.map(|step| Task {
                    pin,
                    declaration,
                    old,
                    step,
                }));
            }
            Err(details) => problems.push(Problem {
                headline: pin_and_files(&pin.name, &entries),
                details,
            }),
        }
    }

    if problems.is_empty() {
        Ok(tasks)
    } else {
        Err(problems)
    }
}

struct Done {
    name: String,
    entry: Option<LockEntry>,
    outcome: Outcome,
    not_fixed: BTreeMap<String, String>,
    notes: Vec<Note>,
}

impl Task<'_> {
    fn run(&self, project: &Path, action: Action, progress: &Sender<Progress>) -> Done {
        let name = || self.pin.name.clone();
        let mut not_fixed = BTreeMap::new();
        let mut notes: Vec<Note> = paths_outside(self.declaration, project)
            .into_iter()
            .map(Note::Warning)
            .collect();
        let (entry, outcome) = match (&self.step, self.old) {
            (Step::Keep(entry, outcome), old) => {
                if old.is_some_and(|old| old.declaration != entry.declaration) {
                    let surprises = surprises(&self.pin.name, old, entry, project);
                    notes.extend(surprises.into_iter().map(Note::Warning));
                }
                (Some((**entry).clone()), outcome.clone())
            }
            (Step::LookUp(held), old) => {
                tell(progress, Progress::LookingUp(name()));
                let on_download = || tell(progress, Progress::Downloading(name()));
                let (pin, declaration) = (&self.pin, self.declaration);
                let created = match action {
                    Action::Update | Action::Force | Action::Stay => {
                        LockEntry::create(pin, declaration, old, project, *held, on_download)
                    }
                    Action::Look => LockEntry::preview(pin, declaration, old, project),
                };
                match created {
                    Ok(Created {
                        entry,
                        not_fixed: reasons,
                        notes: lookup_notes,
                    }) => {
                        not_fixed = reasons;
                        notes.extend(lookup_notes);
                        let surprises = surprises(&self.pin.name, old, &entry, project);
                        notes.extend(surprises.into_iter().map(Note::Warning));
                        let outcome = outcome(old, &entry);
                        (Some(entry), outcome)
                    }
                    Err(error) => {
                        let old = old.map(|old| with_options(declaration, old));
                        (old, Outcome::Failed(error))
                    }
                }
            }
        };
        tell(progress, Progress::Done(name()));
        Done {
            name: name(),
            entry,
            outcome,
            not_fixed,
            notes,
        }
    }
}

fn outcome(old: Option<&LockEntry>, new: &LockEntry) -> Outcome {
    match old {
        None => Outcome::New,
        Some(old) if old.locked != new.locked => Outcome::Updated,
        Some(old) if old.declaration != new.declaration => Outcome::DeclarationChanged,
        Some(_) => Outcome::Unchanged,
    }
}

fn changed_patch_files<'a>(
    patches: &'a [LockedPatch],
    project: &Path,
) -> impl Iterator<Item = &'a str> {
    patches.iter().filter_map(move |patch| match patch {
        LockedPatch::File { path, hash, .. } => {
            let is_same = hash_file(&project.join(path)).is_ok_and(|now| now == *hash);
            (!is_same).then_some(path.as_str())
        }
        LockedPatch::Url { .. } => None,
    })
}

fn with_options(declaration: &Declaration, old: &LockEntry) -> LockEntry {
    LockEntry {
        declaration: old.declaration.with_options_of(declaration),
        locked: old.locked.clone(),
    }
}

fn apply_options(declaration: &Declaration, old: &LockEntry) -> Option<Step> {
    let entry = with_options(declaration, old);
    (entry != *old).then(|| Step::Keep(Box::new(entry), Outcome::DeclarationChanged))
}

#[derive(Debug, PartialEq)]
enum Step {
    LookUp(Held),
    Keep(Box<LockEntry>, Outcome),
}

fn next_step(
    name: &str,
    declaration: &Declaration,
    old: Option<&LockEntry>,
    project: &Path,
    action: Action,
) -> Result<Step, Vec<String>> {
    let frozen = declaration.frozen.unwrap_or_default();
    let look_up = match action {
        Action::Force => return Ok(Step::LookUp(Held::Nothing)),
        Action::Update | Action::Look if !frozen => return Ok(Step::LookUp(Held::Tag)),
        Action::Update | Action::Look | Action::Stay => Step::LookUp(Held::Tag),
    };
    let Some(old) = old else {
        return Ok(look_up);
    };

    let declaration = declaration_in(project, declaration);
    let mut changed = declaration.changed_download(&old.declaration);
    let has_same_source = changed.iter().all(|field| *field == "patches");
    if !changed.contains(&"patches") {
        changed.extend(changed_patch_files(&old.locked.patches, project));
    }
    if changed.is_empty() {
        let entry = LockEntry {
            declaration,
            locked: old.locked.clone(),
        };
        let outcome = if frozen {
            Outcome::Frozen
        } else {
            outcome(Some(old), &entry)
        };
        Ok(Step::Keep(Box::new(entry), outcome))
    } else if frozen {
        Err(vec![
            format!("is frozen, but `{}` changed", changed.join("`, `")),
            format!("undo the change, or run `pnix update {name} --force`"),
        ])
    } else if has_same_source {
        Ok(Step::LookUp(Held::Source))
    } else {
        Ok(look_up)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;

    use super::*;
    use crate::collect::collect;
    use crate::found::Fetcher;
    use crate::lock::{Fetch, Locked};
    use crate::test_repo::TestRepo;

    fn run(repo: &TestRepo, pins: &str, old: &Lock, force: bool) -> Result<Update, Vec<Problem>> {
        let project = Path::new(repo.url());
        fs::write(project.join("pins.nix"), format!("{{ {pins} }}")).unwrap();
        let collected = collect(project).unwrap().collected;
        update(
            &collected,
            old,
            project,
            &Selection::Everything,
            if force { Action::Force } else { Action::Update },
            &mpsc::channel().0,
        )
    }

    fn outcomes(update: &Update) -> Vec<(&str, &Outcome)> {
        update
            .outcomes
            .iter()
            .map(|(name, outcome)| (name.as_str(), outcome))
            .collect()
    }

    fn commit_of(update: &Update, name: &str) -> String {
        update.lock.pins[name].locked.commit.clone().unwrap()
    }

    fn empty_lock() -> Lock {
        Lock::new(BTreeMap::new())
    }

    const SELF: &str = r#"pins.foot = { source = ./.; type = "git"; };"#;

    #[test]
    fn every_change_of_a_pin_has_its_outcome() {
        let repo = TestRepo::new("update-outcomes");
        let first = run(&repo, SELF, &empty_lock(), false).unwrap();
        assert_eq!(outcomes(&first), [("foot", &Outcome::New)]);
        assert_eq!(commit_of(&first, "foot"), repo.commit());

        let same = run(&repo, SELF, &first.lock, false).unwrap();
        assert_eq!(outcomes(&same), [("foot", &Outcome::Unchanged)]);
        assert_eq!(same.lock, first.lock);

        let grouped = r#"pins.foot = { source = ./.; type = "git"; groups = [ "terminal" ]; };"#;
        let declared = run(&repo, grouped, &same.lock, false).unwrap();
        assert_eq!(
            outcomes(&declared),
            [("foot", &Outcome::DeclarationChanged)]
        );

        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);
        let newer = run(&repo, SELF, &declared.lock, false).unwrap();
        assert_eq!(outcomes(&newer), [("foot", &Outcome::Updated)]);
        assert_eq!(commit_of(&newer, "foot"), repo.commit());

        let removed = run(&repo, "pins = { };", &newer.lock, false).unwrap();
        assert_eq!(outcomes(&removed), [("foot", &Outcome::Removed)]);
        assert_eq!(removed.lock, empty_lock());
    }

    #[test]
    fn looking_finds_the_same_as_an_update_without_downloading() {
        let repo = TestRepo::new("update-look");
        let project = Path::new(repo.url());
        let pins = r#"
            pins.foot = { source = ./.; type = "git"; };
            pins.held = { source = ./.; type = "git"; frozen = true; };
            pins.patched = { source = ./.; type = "git"; tag = "v1.0"; patches = [ ./fix.patch ]; };
        "#;
        let write = |line: &str| {
            let diff = format!("--- /dev/null\n+++ b/foot\n@@ -0,0 +1 @@\n+{line}\n");
            fs::write(project.join("fix.patch"), diff).unwrap();
        };
        let look = |old: &Lock| {
            let (sender, progress) = mpsc::channel();
            let collected = collect(project).unwrap().collected;
            let everything = Selection::Everything;
            let look = update(&collected, old, project, &everything, Action::Look, &sender);
            drop(sender);
            let is_download = |news: Progress| matches!(news, Progress::Downloading(_));
            assert!(!progress.iter().any(is_download));
            look.unwrap()
        };

        write("one");
        let first = run(&repo, pins, &empty_lock(), false).unwrap();
        let same = look(&first.lock);
        assert_eq!(same.lock, first.lock);

        write("two");
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);
        let drifted = look(&first.lock);
        assert_eq!(
            outcomes(&drifted),
            [
                ("foot", &Outcome::Updated),
                ("held", &Outcome::Frozen),
                ("patched", &Outcome::Updated),
            ]
        );
        assert_eq!(commit_of(&drifted, "foot"), repo.commit());
        assert_eq!(drifted.lock.pins["foot"].locked.fetch.hash, None);

        let new = look(&empty_lock());
        assert!(
            new.outcomes
                .values()
                .all(|outcome| *outcome == Outcome::New)
        );
    }

    #[test]
    fn a_moved_tag_is_only_followed_with_force() {
        let repo = TestRepo::new("update-moved-tag");
        let pins = r#"pins.foot = { source = ./.; type = "git"; tag = "v1.0"; };"#;
        let old_commit = repo.commit();
        let first = run(&repo, pins, &empty_lock(), false).unwrap();

        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);
        repo.git(&["tag", "--force", "--annotate", "--message=moved", "v1.0"]);
        let held = run(&repo, pins, &first.lock, false).unwrap();
        assert_eq!(outcomes(&held), [("foot", &Outcome::Unchanged)]);
        assert_eq!(commit_of(&held, "foot"), old_commit);
        assert!(matches!(&held.notes["foot"][..], [Note::Warning(text)] if text.contains("moved")));

        let forced = run(&repo, pins, &held.lock, true).unwrap();
        assert_eq!(commit_of(&forced, "foot"), repo.commit());
    }

    #[test]
    fn a_changed_frozen_pin_is_a_problem_even_if_it_is_not_selected() {
        let repo = TestRepo::new("update-frozen-unselected");
        let pins = |branch: &str| {
            format!(
                r#"{SELF} pins.held = {{ source = ./.; type = "git"; frozen = true; {branch} }};"#
            )
        };
        let first = run(&repo, &pins(""), &empty_lock(), false).unwrap();

        let project = Path::new(repo.url());
        let changed = pins(r#"branch = "main";"#);
        fs::write(project.join("pins.nix"), format!("{{ {changed} }}")).unwrap();
        let collected = collect(project).unwrap().collected;
        let only_foot = Selection::Only(["foot".to_owned()].into());
        for action in [Action::Update, Action::Force, Action::Stay, Action::Look] {
            let sender = mpsc::channel().0;
            let problems = update(
                &collected,
                &first.lock,
                project,
                &only_foot,
                action,
                &sender,
            )
            .unwrap_err();
            assert_eq!(problems[0].details[0], "is frozen, but `branch` changed");
        }
    }

    fn run_as(repo: &TestRepo, pins: &str, old: &Lock, only: &str, action: Action) -> Update {
        let project = Path::new(repo.url());
        fs::write(project.join("pins.nix"), format!("{{ {pins} }}")).unwrap();
        let collected = collect(project).unwrap().collected;
        let selection = match only {
            "" => Selection::Everything,
            name => Selection::Only([name.to_owned()].into()),
        };
        let sender = mpsc::channel().0;
        update(&collected, old, project, &selection, action, &sender).unwrap()
    }

    #[test]
    fn options_apply_to_every_pin_without_moving_it() {
        let repo = TestRepo::new("update-options");
        let pins = |more: &str| {
            format!(r#"{SELF} pins.other = {{ source = ./.; type = "git"; {more} }};"#)
        };
        let old_commit = repo.commit();
        let first = run(&repo, &pins(""), &empty_lock(), false).unwrap();
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);

        let changed = pins(r#"branch = "main"; flake = false; follows.a = "foot";"#);
        let second = run_as(&repo, &changed, &first.lock, "foot", Action::Update);
        assert_eq!(
            outcomes(&second),
            [
                ("foot", &Outcome::Updated),
                ("other", &Outcome::DeclarationChanged)
            ]
        );
        let other = &second.lock.pins["other"];
        assert_eq!(other.declaration.flake, Some(false));
        assert_eq!(other.declaration.follows.as_ref().unwrap()["a"], "foot");
        assert_eq!(other.declaration.branch, None);
        assert_eq!(other.locked, first.lock.pins["other"].locked);
        assert!(!second.notes["other"].is_empty());

        let broken = pins(r#"branch = "nope"; flake = false;"#);
        let failed = run_as(&repo, &broken, &first.lock, "", Action::Update);
        assert!(matches!(failed.outcomes["other"], Outcome::Failed(_)));
        assert_eq!(failed.lock.pins["other"].declaration.flake, Some(false));
        assert_eq!(commit_of(&failed, "other"), old_commit);
    }

    #[test]
    fn staying_only_looks_up_what_the_lock_does_not_have() {
        let repo = TestRepo::new("update-stay");
        let stay = |pins: &str, old: &Lock| run_as(&repo, pins, old, "", Action::Stay);
        let old_commit = repo.commit();
        let first = run(&repo, SELF, &empty_lock(), false).unwrap();
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);

        let same = stay(SELF, &first.lock);
        assert_eq!(outcomes(&same), [("foot", &Outcome::Unchanged)]);
        assert_eq!(same.lock, first.lock);

        let grouped = r#"pins.foot = { source = ./.; type = "git"; groups = [ "a" ]; };"#;
        let declared = stay(grouped, &first.lock);
        assert_eq!(
            outcomes(&declared),
            [("foot", &Outcome::DeclarationChanged)]
        );
        assert_eq!(commit_of(&declared, "foot"), old_commit);

        let diff = "--- /dev/null\n+++ b/new\n@@ -0,0 +1 @@\n+new\n";
        fs::write(Path::new(repo.url()).join("fix.patch"), diff).unwrap();
        let patched = r#"pins.foot = { source = ./.; type = "git"; patches = [ ./fix.patch ]; };"#;
        let patched = stay(patched, &first.lock);
        assert_eq!(outcomes(&patched), [("foot", &Outcome::Updated)]);
        assert_eq!(commit_of(&patched, "foot"), old_commit);
        assert!(patched.lock.pins["foot"].locked.patched_hash.is_some());

        let moved = r#"
            pins.foot = { source = ./.; type = "git"; branch = "main"; };
            pins.new = { source = ./.; type = "git"; };
        "#;
        let moved = stay(moved, &first.lock);
        assert_eq!(
            outcomes(&moved),
            [("foot", &Outcome::Updated), ("new", &Outcome::New)]
        );
        assert_eq!(commit_of(&moved, "foot"), repo.commit());
    }

    #[test]
    fn staying_does_not_patch_other_content_than_the_lock_has() {
        let repo = TestRepo::new("update-stay-archive");
        let project = Path::new(repo.url());
        let publish = |content: &str| {
            fs::write(project.join("foot"), content).unwrap();
            repo.git(&["add", "foot"]);
            repo.git(&["commit", "--quiet", "--message=foot"]);
            repo.git(&["archive", "--prefix=a/", "--output=a.tar.gz", "HEAD"]);
        };
        let pins = |more: &str| {
            format!(
                r#"pins.foot = {{ source = "file://{}/a.tar.gz"; type = "archive"; {more} }};"#,
                repo.url()
            )
        };
        let diff = "--- /dev/null\n+++ b/new\n@@ -0,0 +1 @@\n+new\n";
        fs::write(project.join("fix.patch"), diff).unwrap();
        let patched = pins("patches = [ ./fix.patch ];");

        publish("one\n");
        let first = run(&repo, &pins(""), &empty_lock(), false).unwrap();
        let fits = run_as(&repo, &patched, &first.lock, "", Action::Stay);
        assert_eq!(outcomes(&fits), [("foot", &Outcome::Updated)]);

        publish("two\n");
        let changed = run_as(&repo, &patched, &first.lock, "", Action::Stay);
        let expected = "its url has other content than the lock".to_owned();
        assert_eq!(outcomes(&changed), [("foot", &Outcome::Failed(expected))]);
    }

    #[test]
    fn what_is_not_selected_stays_as_it_is() {
        let repo = TestRepo::new("update-selected");
        let three = ["foot", "other", "gone"]
            .map(|name| format!(r#"pins.{name} = {{ source = ./.; type = "git"; }};"#));
        let first = run(&repo, &three.concat(), &empty_lock(), false).unwrap();
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);

        let project = Path::new(repo.url());
        fs::write(
            project.join("pins.nix"),
            format!("{{ {} {} }}", three[0], three[1]),
        )
        .unwrap();
        let collected = collect(project).unwrap().collected;
        let only_foot = Selection::Only(["foot".to_owned()].into());
        let second = {
            let (sender, progress) = mpsc::channel();
            let update = update(
                &collected,
                &first.lock,
                project,
                &only_foot,
                Action::Update,
                &sender,
            );
            drop(sender);
            let foot = || "foot".to_owned();
            assert_eq!(
                progress.iter().collect::<Vec<_>>(),
                [
                    Progress::Planned(vec![foot()]),
                    Progress::LookingUp(foot()),
                    Progress::Downloading(foot()),
                    Progress::Done(foot()),
                ]
            );
            update.unwrap()
        };

        assert_eq!(outcomes(&second), [("foot", &Outcome::Updated)]);
        assert_eq!(commit_of(&second, "foot"), repo.commit());
        for name in ["other", "gone"] {
            assert_eq!(second.lock.pins[name], first.lock.pins[name]);
        }
    }

    #[test]
    fn a_failed_pin_keeps_its_old_state_and_the_others_continue() {
        let repo = TestRepo::new("update-failed");
        let first = run(&repo, SELF, &empty_lock(), false).unwrap();
        let broken = r#"
            pins.foot = { source = ./.; type = "git"; branch = "nope"; };
            pins.new = { source = ./.; type = "git"; tag = "nope"; };
            pins.fine = { source = ./.; type = "git"; };
        "#;
        let second = run(&repo, broken, &first.lock, false).unwrap();
        assert_eq!(
            outcomes(&second),
            [
                ("fine", &Outcome::New),
                (
                    "foot",
                    &Outcome::Failed("there is no branch `nope`".to_owned())
                ),
                ("new", &Outcome::Failed("there is no tag `nope`".to_owned())),
            ]
        );
        assert_eq!(second.lock.pins["foot"], first.lock.pins["foot"]);
        assert!(!second.lock.pins.contains_key("new"));
    }

    #[test]
    fn a_frozen_pin_only_moves_with_force() {
        let repo = TestRepo::new("update-frozen");
        let old_commit = repo.commit();
        let first = run(&repo, SELF, &empty_lock(), false).unwrap();
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);

        let frozen = r#"pins.foot = { source = ./.; type = "git"; frozen = true; };"#;
        let held = run(&repo, frozen, &first.lock, false).unwrap();
        assert_eq!(outcomes(&held), [("foot", &Outcome::Frozen)]);
        assert_eq!(commit_of(&held, "foot"), old_commit);
        assert_eq!(held.lock.pins["foot"].declaration.frozen, Some(true));

        let forced = run(&repo, frozen, &held.lock, true).unwrap();
        assert_eq!(outcomes(&forced), [("foot", &Outcome::Updated)]);
        assert_eq!(commit_of(&forced, "foot"), repo.commit());
    }

    #[test]
    fn a_frozen_pin_notices_changes_of_its_patch_files() {
        let repo = TestRepo::new("update-frozen-patch");
        let project = Path::new(repo.url());
        let write = |line: &str| {
            let diff = format!("--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-one\n+{line}\n");
            fs::write(project.join("fix.patch"), diff).unwrap();
        };
        fs::write(project.join("foot"), "one\n").unwrap();
        repo.git(&["add", "foot"]);
        repo.git(&["commit", "--quiet", "--message=foot"]);
        write("two");

        let frozen = r#"pins.foot = {
            source = ./.; type = "git"; patches = [ ./fix.patch ]; frozen = true;
        };"#;
        let first = run(&repo, frozen, &empty_lock(), false).unwrap();
        let held = run(&repo, frozen, &first.lock, false).unwrap();
        assert_eq!(outcomes(&held), [("foot", &Outcome::Frozen)]);

        write("three");
        let edited = run(&repo, frozen, &first.lock, false).unwrap_err();
        assert_eq!(edited[0].details[0], "is frozen, but `./fix.patch` changed");
        let forced = run(&repo, frozen, &first.lock, true).unwrap();
        assert_eq!(outcomes(&forced), [("foot", &Outcome::Updated)]);

        fs::remove_file(project.join("fix.patch")).unwrap();
        let deleted = run(&repo, frozen, &first.lock, false).unwrap_err();
        assert_eq!(deleted[0].details, edited[0].details);
    }

    #[test]
    fn a_problem_with_a_frozen_pin_says_where_it_is() {
        let repo = TestRepo::new("update-problem");
        let first = run(&repo, SELF, &empty_lock(), false).unwrap();
        let changed =
            r#"pins.foot = { source = ./.; type = "git"; branch = "main"; frozen = true; };"#;
        let problems = run(&repo, changed, &first.lock, false).unwrap_err();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].headline, "pin `foot` in pins.nix:1");
        assert_eq!(problems[0].details[0], "is frozen, but `branch` changed");
    }

    #[test]
    fn the_same_commit_is_not_downloaded_again() {
        let repo = TestRepo::new("update-same-commit");
        let mut old = run(&repo, SELF, &empty_lock(), false).unwrap().lock;
        let marked = Some("sha256-from-the-lock".to_owned());
        old.pins.get_mut("foot").unwrap().locked.fetch.hash = marked.clone();

        let same = run(&repo, SELF, &old, false).unwrap().lock;
        assert_eq!(same.pins["foot"].locked.fetch.hash, marked);

        repo.git(&["commit", "--quiet", "--allow-empty", "--message=two"]);
        let newer = run(&repo, SELF, &old, false).unwrap().lock;
        assert_ne!(newer.pins["foot"].locked.fetch.hash, marked);
    }

    #[test]
    fn a_merged_patch_does_not_hold_back_its_pin() {
        let repo = TestRepo::new("update-merged-patch");
        let project = Path::new(repo.url());
        let commit = |content: &str| {
            fs::write(project.join("foot"), content).unwrap();
            repo.git(&["add", "foot"]);
            repo.git(&["commit", "--quiet", "--message=foot"]);
        };
        let diff = "--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-one\n+two\n";
        fs::write(project.join("fix.patch"), diff).unwrap();
        commit("one\n");

        let pins = r#"pins.foot = { source = ./.; type = "git"; patches = [ ./fix.patch ]; };"#;
        let mut lock = empty_lock();
        for (content, expected, is_merged) in [
            (None, Outcome::New, false),
            (Some("two\n"), Outcome::Updated, true),
            (None, Outcome::Unchanged, true),
            (Some("one\n"), Outcome::Updated, false),
        ] {
            if let Some(content) = content {
                commit(content);
            }
            let update = run(&repo, pins, &lock, false).unwrap();
            let locked = &update.lock.pins["foot"].locked;
            assert_eq!(outcomes(&update), [("foot", &expected)]);
            assert_eq!(locked.patches[0].is_merged(), is_merged);
            assert_eq!(locked.patched_hash.is_none(), is_merged);
            lock = update.lock;
            let look = run_as(&repo, pins, &lock, "", Action::Look);
            assert_eq!(outcomes(&look), [("foot", &Outcome::Unchanged)]);
            assert_eq!(look.lock, lock);
        }
    }

    #[test]
    fn a_patched_source_is_only_built_again_when_something_changed() {
        let repo = TestRepo::new("update-patches");
        let project = Path::new(repo.url());
        let write = |file: &str, content: &str| fs::write(project.join(file), content).unwrap();
        let diff = |to: &str| format!("--- a/foot\n+++ b/foot\n@@ -1 +1 @@\n-one\n+{to}\n");
        write("foot", "one\n");
        repo.git(&["add", "foot"]);
        repo.git(&["commit", "--quiet", "--message=foot"]);
        write("fix.patch", &diff("two"));

        let patched = r#"pins.foot = { source = ./.; type = "git"; patches = [ ./fix.patch ]; };"#;
        let mut old = run(&repo, patched, &empty_lock(), false).unwrap().lock;
        let marked = Some("sha256-from-the-lock".to_owned());
        old.pins.get_mut("foot").unwrap().locked.patched_hash = marked.clone();
        let hash_after = |old: &Lock| {
            let update = run(&repo, patched, old, false).unwrap();
            update.lock.pins["foot"].locked.patched_hash.clone()
        };
        assert_eq!(hash_after(&old), marked);

        write("fix.patch", &diff("three"));
        assert_ne!(hash_after(&old), marked);

        write("fix.patch", &diff("two"));
        repo.git(&["commit", "--quiet", "--allow-empty", "--message=newer"]);
        assert_ne!(hash_after(&old), marked);

        write("foot", "changed\n");
        repo.git(&["commit", "--quiet", "--all", "--message=unfit"]);
        let failed = run(&repo, patched, &old, false).unwrap();
        assert_eq!(failed.lock, old);
        assert!(matches!(
            &failed.outcomes["foot"],
            Outcome::Failed(error) if error.contains("`./fix.patch` does not fit")
        ));
    }

    fn kept(old: Option<&str>, new: &str, force: bool) -> Result<bool, Vec<String>> {
        let old = old.map(|old| LockEntry {
            declaration: serde_json::from_str(old).unwrap(),
            locked: Locked {
                fetch: Fetch {
                    fetcher: Fetcher::FetchTarball {
                        url: "https://example.org/foot.tar.gz".to_owned(),
                    },
                    hash: None,
                },
                commit: None,
                version: None,
                date: None,
                patches: vec![],
                patched_hash: None,
            },
        });
        let new = serde_json::from_str(new).unwrap();
        let action = if force { Action::Force } else { Action::Update };
        next_step("foot", &new, old.as_ref(), Path::new("/project"), action)
            .map(|step| matches!(step, Step::Keep(..)))
    }

    const MAIN: &str = r#"{ "source": "https://codeberg.org/dnkl/foot", "branch": "main" }"#;
    const FROZEN: &str =
        r#"{ "source": "https://codeberg.org/dnkl/foot", "branch": "main", "frozen": true }"#;
    const FROZEN_ON_DEV: &str = r#"{ "source": "https://codeberg.org/dnkl/foot", "branch": "dev", "submodules": true, "frozen": true }"#;

    #[test]
    fn a_pin_that_is_not_frozen_is_looked_up() {
        assert_eq!(kept(Some(MAIN), MAIN, false), Ok(false));
        assert_eq!(kept(Some(FROZEN), MAIN, false), Ok(false));
    }

    #[test]
    fn a_new_frozen_pin_is_looked_up_once() {
        assert_eq!(kept(None, FROZEN, false), Ok(false));
        assert_eq!(kept(Some(MAIN), FROZEN, false), Ok(true));
        assert_eq!(kept(Some(FROZEN), FROZEN, false), Ok(true));
    }

    #[test]
    fn a_frozen_pin_can_change_what_does_not_affect_the_download() {
        let new = r#"{
            "source": "https://codeberg.org/dnkl/foot",
            "branch": "main",
            "frozen": true,
            "submodules": false,
            "flake": false,
            "dir": "nix",
            "groups": ["terminal"],
            "follows": { "nixpkgs": "nixpkgs" },
            "excludeFollows": ["utils"]
        }"#;
        assert_eq!(kept(Some(FROZEN), new, false), Ok(true));
    }

    #[test]
    fn a_changed_download_of_a_frozen_pin_is_a_problem() {
        assert_eq!(
            kept(Some(FROZEN), FROZEN_ON_DEV, false),
            Err(vec![
                "is frozen, but `branch`, `submodules` changed".to_owned(),
                "undo the change, or run `pnix update foot --force`".to_owned(),
            ])
        );
    }

    #[test]
    fn force_looks_up_a_frozen_pin() {
        assert_eq!(kept(Some(FROZEN), FROZEN, true), Ok(false));
        assert_eq!(kept(Some(FROZEN), FROZEN_ON_DEV, true), Ok(false));
    }

    #[test]
    fn local_paths_are_compared_as_the_lock_stores_them() {
        let old = r#"{ "source": "./foot", "type": "git", "patches": ["./fix.patch"] }"#;
        let same = r#"{ "source": "/project/foot", "type": "git", "patches": ["/project/fix.patch"], "frozen": true }"#;
        assert_eq!(kept(Some(old), same, false), Ok(true));
    }

    #[test]
    fn every_field_that_changes_the_download_is_compared() {
        for (field, value) in [
            ("source", r#""https://example.org/foot""#),
            ("type", r#""git""#),
            ("branch", r#""dev""#),
            ("commit", r#""fb9a580""#),
            ("tag", r#""1.0""#),
            ("version", r#""^1""#),
            ("prerelease", "true"),
            ("submodules", "true"),
            ("patches", r#"["/fix.patch"]"#),
        ] {
            let new = format!(r#"{{ "frozen": true, "{field}": {value} }}"#);
            let problem = kept(Some("{}"), &new, false).unwrap_err();
            assert_eq!(problem[0], format!("is frozen, but `{field}` changed"));
        }
    }
}
