use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

pub(crate) fn evaluate(
    expression: &str,
    arguments: &[(&str, &OsStr)],
    options: &[(&str, &str)],
) -> Result<String, Vec<String>> {
    let mut command = Command::new("nix-instantiate");
    command.args(["--eval", "--strict", "--json", "--read-write-mode"]);
    for (name, value) in options {
        command.args(["--option", name, value]);
    }
    command.args(["--expr", expression]);
    for (name, value) in arguments {
        command.args(["--argstr", name]).arg(value);
    }

    run(&mut command)
}

pub(crate) fn hash_file(file: &Path) -> Result<String, String> {
    let mut command = Command::new("nix-hash");
    command
        .args(["--type", "sha256", "--flat", "--sri"])
        .arg(file);
    run(&mut command)
        .map(|hash| hash.trim().to_owned())
        .map_err(|error| error.join("\n"))
}

fn run(command: &mut Command) -> Result<String, Vec<String>> {
    let output = command.output().map_err(|error| {
        let program = command.get_program().display();
        vec![format!("could not run `{program}`: {error}")]
    })?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(last_error(&String::from_utf8_lossy(&output.stderr)))
    }
}

fn last_error(stderr: &str) -> Vec<String> {
    let message = stderr
        .rsplit_once("error: ")
        .map_or(stderr, |(_, message)| message);
    message
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}
