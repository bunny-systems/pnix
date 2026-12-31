#![expect(dead_code)]

mod apply;
mod check;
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
mod parallel;
mod patch;
mod pin;
mod program;
mod pull_request;
mod redirect;
mod release;
mod remote;
mod source_type;
mod temp_folder;
#[cfg(test)]
mod test_repo;
#[cfg(test)]
mod test_server;
mod update;
mod version;

fn main() {
    println!("Hello, world!");
}
