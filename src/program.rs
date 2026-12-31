use std::process::Command;

pub(crate) fn run(command: &mut Command) -> Result<String, String> {
    let output = command
        .output()
        .map_err(|error| not_started(command, &error))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

pub(crate) fn not_started(command: &Command, error: &std::io::Error) -> String {
    let program = command.get_program().display();
    format!("could not run `{program}`: {error}")
}
