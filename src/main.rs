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
mod layout;
mod lock;
mod mirror;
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
mod stop;
mod temp_folder;
#[cfg(test)]
mod test_repo;
#[cfg(test)]
mod test_server;
mod typo;
mod update;
mod upload_date;
mod version;

use std::process::ExitCode;

fn main() -> ExitCode {
    cli::run()
}
