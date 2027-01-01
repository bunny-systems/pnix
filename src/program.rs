use std::io::ErrorKind;
use std::process::{Command, Output};

use crate::stop::wait_if_stopped;

pub(crate) struct Answer {
    pub(crate) text: String,
    pub(crate) warnings: String,
}

pub(crate) fn run(command: &mut Command) -> Result<String, String> {
    run_with_warnings(command).map(|answer| answer.text)
}

pub(crate) fn run_with_warnings(command: &mut Command) -> Result<Answer, String> {
    let output = output_of(command)?;
    if output.status.success() {
        Ok(Answer {
            text: String::from_utf8_lossy(&output.stdout).into_owned(),
            warnings: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

pub(crate) fn output_of(command: &mut Command) -> Result<Output, String> {
    wait_if_stopped();
    let output = command.output();
    wait_if_stopped();
    output.map_err(|error| not_started(command, &error))
}

fn not_started(command: &Command, error: &std::io::Error) -> String {
    let program = command.get_program().display();
    if error.kind() == ErrorKind::NotFound {
        format!("needs the program `{program}`, which is not installed")
    } else {
        format!("could not run `{program}`: {error}")
    }
}
