#![expect(dead_code)]

mod check;
mod collect;
mod declaration;
mod discover;
mod download;
mod found;
mod hosts;
mod nix;
mod patch;
mod pin;
mod release;
mod remote;
mod source_type;
#[cfg(test)]
mod test_repo;
mod version;

fn main() {
    println!("Hello, world!");
}
