use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use climax::pound::Parse;

use crate::check::Problem;
use crate::collect::collect;
use crate::keep::keep_sources;
use crate::lock::Lock;
use crate::nix_files::{self, State};
use crate::output::{print_line, print_problems, print_sections, print_warning, show_progress};
use crate::report::{sections, summary};
use crate::select::select;
use crate::update::{Action, Outcome, update};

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
        pins: Vec<String>,
        /// Leaves out a pin or a group, can be repeated.
        #[pound(long, value_name = "PIN")]
        exclude: Vec<String>,
        /// Updates the named pins even if they are frozen.
        #[pound(long)]
        force: bool,
        /// Shows a link to the changes of every updated pin.
        #[pound(long)]
        links: bool,
    },
    /// Shows what `pnix update` would change, without changing anything.
    Look {
        /// Pins or groups, all of them if there is none.
        pins: Vec<String>,
        /// Leaves out a pin or a group, can be repeated.
        #[pound(long, value_name = "PIN")]
        exclude: Vec<String>,
        /// Shows a link to the changes of every outdated pin.
        #[pound(long)]
        links: bool,
    },
}

pub(crate) fn run() -> ExitCode {
    let mut result = Ok(ExitCode::SUCCESS);
    let parsed = climax::run(|_, command: Command| {
        result = match command {
            Command::Init => init(),
            Command::Update {
                pins,
                exclude,
                force,
                links,
            } => check_pins(&pins, &exclude, links, Action::Update { force }),
            Command::Look {
                pins,
                exclude,
                links,
            } => check_pins(&pins, &exclude, links, Action::Look),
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
    if action == (Action::Update { force: true }) && pins.is_empty() {
        let text = "`--force` needs the name of a pin or a group";
        return Err(one_problem(text.to_owned()));
    }
    let project = find_project(&current_folder()?)
        .ok_or_else(|| one_problem("there is no `.pnix` here, run `pnix init` first".to_owned()))?;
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
        let warnings = match state_folder() {
            Some(state) => keep_sources(&update.lock, &project, &state, &selection),
            None => vec!["`HOME` is not set".to_owned()],
        };
        Ok::<_, Vec<Problem>>((update, warnings))
    })?;

    print_sections(
        &sections(&update, &old, action, links),
        &summary(update.outcomes.len(), start.elapsed(), action),
    );
    for warning in warnings {
        print_warning(&format!("not kept from garbage collection: {warning}"));
    }
    let has_failed = |outcome: &Outcome| matches!(outcome, Outcome::Failed(_));
    Ok(if update.outcomes.values().any(has_failed) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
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
