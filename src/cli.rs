use std::collections::BTreeSet;
use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use climax::pound::Parse;
use climax::pound::complete::{Candidate, Partial};

use crate::check::Problem;
use crate::collect::collect;
use crate::keep::keep_sources;
use crate::lock::Lock;
use crate::mirror::download_from;
use crate::nix_files::{self, State};
use crate::output::{print_line, print_problems, print_sections, print_warning, show_progress};
use crate::report::{sections, summary};
use crate::select::{Selection, select};
use crate::stop::clean_up_when_stopped;
use crate::typo::closest;
use crate::update::{Action, Outcome, Progress, tell, update};

const FOLDER: &str = ".pnix";
const LOCK: &str = "pins.lock.json";
const NEXT_STEPS: &str = r#"
next:
  1. declare a pin:   pins.nixpkgs.source = "https://github.com/NixOS/nixpkgs";
  2. run:             pnix update
  3. use it:          sources = import ./.pnix { allFollows.nixpkgs = "nixpkgs"; };"#;

/// Pins for Nix, declared in Nix.
#[derive(Parse)]
#[pound(name = "pnix")]
enum Command {
    /// Puts the Nix files that load the pins into the project.
    Init,
    /// Looks up the newest version of every pin and writes it to the lock.
    Update {
        /// Pins or groups, all of them if there is none.
        #[pound(complete = pin_and_group_names)]
        pins: Vec<String>,
        /// Leaves out a pin or a group, can be repeated.
        #[pound(long, value_name = "PIN", complete = pin_and_group_names)]
        exclude: Vec<String>,
        /// Updates the named pins even if they are frozen.
        #[pound(long)]
        force: bool,
        /// Applies changed declarations without looking for newer versions.
        #[pound(long)]
        stay: bool,
        /// Shows a link to the changes of every updated pin.
        #[pound(long)]
        links: bool,
    },
    /// Shows what `pnix update` would change, without changing anything.
    Look {
        /// Pins or groups, all of them if there is none.
        #[pound(complete = pin_and_group_names)]
        pins: Vec<String>,
        /// Leaves out a pin or a group, can be repeated.
        #[pound(long, value_name = "PIN", complete = pin_and_group_names)]
        exclude: Vec<String>,
        /// Shows a link to the changes of every outdated pin.
        #[pound(long)]
        links: bool,
    },
    /// Downloads a pin from another server, if its own one is not reachable.
    Download {
        /// The pin, as it is in the lock.
        #[pound(complete = pin_names)]
        pin: String,
        /// A repo or an archive with the same content.
        #[pound(long, value_name = "URL")]
        from: String,
    },
}

pub(crate) fn run() -> ExitCode {
    let mut result = Ok(ExitCode::SUCCESS);
    let parsed = climax::run(|_, command: Command| {
        if let Err(error) = clean_up_when_stopped() {
            print_warning(&error);
        }
        result = match command {
            Command::Init => init(),
            Command::Update {
                pins,
                exclude,
                force,
                stay,
                links,
            } => match (force, stay) {
                (false, false) => check_pins(&pins, &exclude, links, Action::Update),
                (true, false) => check_pins(&pins, &exclude, links, Action::Force),
                (false, true) => check_pins(&pins, &exclude, links, Action::Stay),
                (true, true) => Err(one_problem(
                    "`--force` and `--stay` contradict each other, use only one".to_owned(),
                )),
            },
            Command::Look {
                pins,
                exclude,
                links,
            } => check_pins(&pins, &exclude, links, Action::Look),
            Command::Download { pin, from } => download_pin(&pin, &from),
        };
        Ok(())
    });
    if let Err(error) = parsed {
        result = Err(vec![message(error.to_string())]);
    }
    result.unwrap_or_else(|problems| {
        print_problems(&problems);
        ExitCode::FAILURE
    })
}

fn init() -> Result<ExitCode, Vec<Problem>> {
    let here = current_folder()?;
    let folder = find_project(&here).unwrap_or(here.clone()).join(FOLDER);
    let before = nix_files::state(&folder);
    nix_files::write(&folder).map_err(one_problem)?;

    let shown = folder.strip_prefix(&here).unwrap_or(&folder).display();
    match before {
        State::Missing => {
            print_line(&format!("created `{shown}`"));
            print_line(NEXT_STEPS);
        }
        State::DoesNotFit | State::Outdated => print_line(&format!("updated `{shown}`")),
        State::Current => print_line(&format!("`{shown}` is already up to date")),
    }
    Ok(ExitCode::SUCCESS)
}

fn check_pins(
    pins: &[String],
    exclude: &[String],
    links: bool,
    action: Action,
) -> Result<ExitCode, Vec<Problem>> {
    let start = Instant::now();
    if action == Action::Force && pins.is_empty() {
        let text = "`--force` needs the name of a pin or a group";
        return Err(one_problem(text.to_owned()));
    }
    let project = current_project()?;
    check_nix_files(&project.join(FOLDER))?;

    let collection = collect(&project)?;
    for file in &collection.unreadable_files {
        print_warning(&format!(
            "`{}` seems to declare pins, but they cannot be read",
            file.display()
        ));
    }
    let selection = select(&collection.collected, pins, exclude)
        .map_err(|unknown| unknown.into_iter().map(message).collect::<Vec<_>>())?;

    let file = project.join(FOLDER).join(LOCK);
    let old = Lock::read(&file).map_err(one_problem)?;
    let (update, warnings) = thread::scope(|scope| {
        let (sender, progress) = mpsc::channel();
        scope.spawn(move || show_progress(&progress, start));
        let update = update(
            &collection.collected,
            &old,
            &project,
            &selection,
            action,
            &sender,
        )?;
        if action == Action::Look {
            return Ok((update, Vec::new()));
        }
        if update.lock != old {
            update.lock.write(&file).map_err(one_problem)?;
        }
        let warnings = keep(&update.lock, &project, &selection);
        Ok::<_, Vec<Problem>>((update, warnings))
    })?;

    print_sections(
        &sections(&update, &old, action, links),
        &summary(update.outcomes.len(), start.elapsed(), action),
    );
    print_keep_warnings(&warnings);
    let has_failed = |outcome: &Outcome| matches!(outcome, Outcome::Failed(_));
    Ok(if update.outcomes.values().any(has_failed) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn download_pin(name: &str, mirror: &str) -> Result<ExitCode, Vec<Problem>> {
    let start = Instant::now();
    let project = current_project()?;
    let lock = Lock::read(&project.join(FOLDER).join(LOCK)).map_err(one_problem)?;
    let entry = lock.pins.get(name).ok_or_else(|| {
        let meant = closest(name, lock.pins.keys().map(String::as_str))
            .map_or(String::new(), |known| format!(", did you mean `{known}`?"));
        one_problem(format!("there is no pin `{name}` in the lock{meant}"))
    })?;

    let warnings = thread::scope(|scope| {
        let (sender, progress) = mpsc::channel();
        scope.spawn(move || show_progress(&progress, start));
        tell(&sender, Progress::Planned(vec![name.to_owned()]));
        tell(&sender, Progress::Downloading(name.to_owned()));
        download_from(mirror, &entry.locked)?;
        let only_this = Selection::Only([name.to_owned()].into());
        Ok(keep(&lock, &project, &only_this))
    })
    .map_err(|error: String| {
        let details = error.lines().map(str::to_owned).collect();
        vec![Problem {
            headline: format!("pin `{name}` was not downloaded"),
            details,
        }]
    })?;

    print_line(&format!(
        "downloaded `{name}` from {mirror}, it is the same as in the lock"
    ));
    print_keep_warnings(&warnings);
    Ok(ExitCode::SUCCESS)
}

fn keep(lock: &Lock, project: &Path, selection: &Selection) -> Vec<String> {
    match state_folder() {
        Some(state) => keep_sources(lock, project, &state, selection),
        None => vec!["`HOME` is not set".to_owned()],
    }
}

fn print_keep_warnings(warnings: &[String]) {
    for warning in warnings {
        print_warning(&format!("not kept from garbage collection: {warning}"));
    }
}

fn current_project() -> Result<PathBuf, Vec<Problem>> {
    find_project(&current_folder()?)
        .ok_or_else(|| one_problem("there is no `.pnix` here, run `pnix init` first".to_owned()))
}

fn check_nix_files(folder: &Path) -> Result<(), Vec<Problem>> {
    match nix_files::state(folder) {
        State::Current => Ok(()),
        State::Outdated => {
            print_warning("`.pnix` is from another version of pnix, run `pnix init` to update it");
            Ok(())
        }
        State::DoesNotFit | State::Missing => Err(one_problem(
            "`.pnix` does not fit this version of pnix, run `pnix init` first".to_owned(),
        )),
    }
}

// The declarations would have to be evaluated first, which is too slow here.
fn locked_pins() -> Option<Lock> {
    let project = find_project(&env::current_dir().ok()?)?;
    Lock::read(&project.join(FOLDER).join(LOCK)).ok()
}

fn pin_names(_: &Partial<'_, '_>, _: &str) -> Vec<Candidate> {
    let pins = locked_pins().map(|lock| lock.pins).unwrap_or_default();
    pins.into_iter()
        .map(|(name, entry)| {
            Candidate::new(name).help(entry.declaration.source.unwrap_or_default())
        })
        .collect()
}

fn pin_and_group_names(line: &Partial<'_, '_>, typed: &str) -> Vec<Candidate> {
    let pins = locked_pins().map(|lock| lock.pins).unwrap_or_default();
    let groups: BTreeSet<String> = pins
        .into_values()
        .flat_map(|entry| entry.declaration.groups.unwrap_or_default())
        .collect();
    let groups = groups
        .into_iter()
        .map(|group| Candidate::new(group).help("group"));
    pin_names(line, typed).into_iter().chain(groups).collect()
}

fn find_project(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|folder| folder.join(FOLDER).is_dir())
        .map(Path::to_owned)
}

fn current_folder() -> Result<PathBuf, Vec<Problem>> {
    env::current_dir()
        .map_err(|error| one_problem(format!("could not find the current folder: {error}")))
}

fn state_folder() -> Option<PathBuf> {
    let absolute = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute("XDG_STATE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/state")))
        .map(|state| state.join("pnix"))
}

fn message(headline: String) -> Problem {
    Problem {
        headline,
        details: Vec::new(),
    }
}

fn one_problem(headline: String) -> Vec<Problem> {
    vec![message(headline)]
}
