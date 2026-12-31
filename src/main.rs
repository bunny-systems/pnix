#![expect(dead_code)]

mod check;
mod collect;
mod declaration;
mod discover;
mod found;
mod hosts;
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
