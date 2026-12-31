use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use crate::program::run;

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

    run(&mut command).map_err(|stderr| last_error(&stderr))
}

pub(crate) fn hash_file(file: &Path) -> Result<String, String> {
    // The only form that `builtins.hashFile` can be compared with.
    hash(file, &["--flat", "--base16"]).map(|hash| format!("sha256:{hash}"))
}

pub(crate) fn hash_folder(folder: &Path) -> Result<String, String> {
    hash(folder, &["--sri"])
}

fn hash(path: &Path, arguments: &[&str]) -> Result<String, String> {
    let hash = run(Command::new("nix-hash")
        .args(["--type", "sha256"])
        .args(arguments)
        .arg(path))?;
    Ok(hash.trim().to_owned())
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
