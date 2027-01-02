use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::program::{Answer, run, run_with_warnings};
use crate::remote::on_its_own;

pub(crate) fn evaluate(
    expression: &str,
    arguments: &[(&str, &OsStr)],
    options: &[(&str, &str)],
) -> Result<String, Vec<String>> {
    evaluate_with_warnings(expression, arguments, options).map(|answer| answer.text)
}

pub(crate) fn evaluate_with_warnings(
    expression: &str,
    arguments: &[(&str, &OsStr)],
    options: &[(&str, &str)],
) -> Result<Answer, Vec<String>> {
    let mut command = Command::new("nix-instantiate");
    command.args(["--eval", "--strict", "--json", "--read-write-mode"]);
    for (name, value) in options {
        command.args(["--option", name, value]);
    }
    command.args(["--expr", expression]);
    for (name, value) in arguments {
        command.args(["--argstr", name]).arg(value);
    }

    on_its_own(&mut command);
    run_with_warnings(&mut command).map_err(|stderr| last_error(&stderr))
}

pub(crate) fn hash_file(file: &Path) -> Result<String, String> {
    // The only form that `builtins.hashFile` can be compared with.
    hash(file, &["--flat", "--base16"]).map(|hash| format!("sha256:{hash}"))
}

pub(crate) fn hash_download(file: &Path) -> Result<String, String> {
    hash(file, &["--flat", "--sri"])
}

pub(crate) fn hash_folder(folder: &Path) -> Result<String, String> {
    hash(folder, &["--sri"])
}

// The path Nix would build the same content at, if the folder is called `source`.
pub(crate) fn store_folder(folder: &Path) -> Result<(), String> {
    run(nix_store(&["--add-fixed", "--recursive", "sha256"]).arg(folder)).map(|_| ())
}

pub(crate) fn store_path(hash: &str) -> Result<PathBuf, String> {
    let arguments = [
        "--print-fixed-path",
        "--recursive",
        "sha256",
        hash,
        "source",
    ];
    run(&mut nix_store(&arguments)).map(|path| PathBuf::from(path.trim()))
}

pub(crate) fn link_and_keep(link: &Path, stored: &Path) -> Result<(), String> {
    run(nix_store(&["--realise", "--add-root"])
        .arg(link)
        .arg(stored))
    .map(|_| ())
}

fn nix_store(arguments: &[&str]) -> Command {
    let mut command = Command::new("nix-store");
    command.args(arguments);
    command
}

fn hash(path: &Path, arguments: &[&str]) -> Result<String, String> {
    let hash = run(Command::new("nix-hash")
        .args(["--type", "sha256"])
        .args(arguments)
        .arg(path))?;
    Ok(hash.trim().to_owned())
}

// Nix adds the whole page that a server sends with an error.
pub(crate) fn without_page(message: &str) -> &str {
    message
        .rsplit_once("response body:")
        .map_or(message, |(reason, _)| reason)
        .trim_end()
}

fn last_error(stderr: &str) -> Vec<String> {
    let stderr = without_page(stderr);
    let message = stderr
        .rsplit_once("error: ")
        .map_or(stderr, |(_, message)| message);
    message
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_of_a_server_is_not_part_of_the_error() {
        let stderr = "error:\n  … while calling\n\nerror: unable to download 'x': HTTP error 404\n\n       response body:\n\n       <html>error: gone</html>";
        assert_eq!(
            last_error(stderr),
            ["unable to download 'x': HTTP error 404"]
        );
    }

    #[test]
    fn nix_cannot_ask_questions() {
        let variable = |name: &str| evaluate(&format!("builtins.getEnv \"{name}\""), &[], &[]);
        assert_eq!(variable("GIT_TERMINAL_PROMPT").unwrap().trim(), "\"0\"");
        assert_eq!(variable("GIT_ASKPASS").unwrap().trim(), "\"\"");
    }
}
