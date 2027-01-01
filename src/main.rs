mod apply;
mod check;
mod cli;
mod collect;
mod declaration;
mod discover;
mod download;
mod found;
mod hosts;
mod keep;
mod lock;
mod nix;
mod nix_files;
mod output;
mod parallel;
mod patch;
mod pin;
mod program;
mod pull_request;
mod redirect;
mod release;
mod remote;
mod report;
mod select;
mod source_type;
mod temp_folder;
#[cfg(test)]
mod test_repo;
#[cfg(test)]
mod test_server;
mod update;
mod version;

use std::process::ExitCode;

fn main() -> ExitCode {
    cli::run()
}
