#![expect(dead_code)]

mod check;
mod collect;
mod declaration;
mod discover;
mod download;
mod found;
mod hosts;
mod lock;
mod nix;
mod patch;
mod pin;
mod redirect;
mod release;
mod remote;
mod source_type;
#[cfg(test)]
mod test_repo;
#[cfg(test)]
mod test_server;
mod update;
mod version;

fn main() {
    println!("Hello, world!");
}
