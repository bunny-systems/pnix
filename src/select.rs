use std::collections::BTreeSet;
use std::iter;

use crate::collect::Collected;

const MOST_TYPOS: usize = 2;

#[derive(Debug, PartialEq)]
pub(crate) enum Selection {
    Everything,
    Only(BTreeSet<String>),
}

impl Selection {
    pub(crate) fn contains(&self, name: &str) -> bool {
        match self {
            Selection::Everything => true,
            Selection::Only(names) => names.contains(name),
        }
    }
}

pub(crate) fn select(
    collected: &[Collected],
    wanted: &[String],
    excluded: &[String],
) -> Result<Selection, Vec<String>> {
    if wanted.is_empty() && excluded.is_empty() {
        return Ok(Selection::Everything);
    }

    let unknown: Vec<String> = wanted
        .iter()
        .chain(excluded)
        .filter(|name| !collected.iter().any(|entry| is_called(entry, name)))
        .map(|name| unknown_name(collected, name))
        .collect();
    if !unknown.is_empty() {
        return Err(unknown);
    }

    let is_named =
        |entry: &Collected, names: &[String]| names.iter().any(|name| is_called(entry, name));
    let names: BTreeSet<String> = collected
        .iter()
        .filter(|entry| wanted.is_empty() || is_named(entry, wanted))
        .filter(|entry| !is_named(entry, excluded))
        .map(|entry| entry.name.clone())
        .collect();
    if names.is_empty() {
        return Err(vec!["`--exclude` leaves no pin".to_owned()]);
    }
    Ok(Selection::Only(names))
}

fn is_called(entry: &Collected, name: &str) -> bool {
    entry.name == name || groups(entry).any(|group| group == name)
}

fn groups(entry: &Collected) -> impl Iterator<Item = &String> {
    entry.declaration.groups.iter().flatten()
}

fn unknown_name(collected: &[Collected], name: &str) -> String {
    let closest = collected
        .iter()
        .flat_map(|entry| iter::once(&entry.name).chain(groups(entry)))
        .map(|known| (typos(name, known), known))
        .min()
        .filter(|(typos, _)| *typos <= MOST_TYPOS);
    match closest {
        Some((_, known)) => format!("no pin or group `{name}`, did you mean `{known}`?"),
        None => format!("no pin or group `{name}`"),
    }
}

// How many characters have to be added, removed or replaced.
fn typos(from: &str, to: &str) -> usize {
    let to: Vec<char> = to.chars().collect();
    let mut row: Vec<usize> = (0..=to.len()).collect();
    for (removed, from) in (1..).zip(from.chars()) {
        let mut diagonal = row[0];
        row[0] = removed;
        for (column, to) in (1..).zip(&to) {
            let replaced = diagonal + usize::from(from != *to);
            diagonal = row[column];
            row[column] = replaced.min(row[column] + 1).min(row[column - 1] + 1);
        }
    }
    row[to.len()]
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn collected() -> Vec<Collected> {
        [
            ("nixpkgs", r#"{}"#),
            ("hjem", r#"{}"#),
            ("unzip", r#"{ "groups": ["opencloud"] }"#),
            ("calendar", r#"{ "groups": ["opencloud", "apps"] }"#),
        ]
        .map(|(name, declaration)| Collected {
            name: name.to_owned(),
            file: PathBuf::from("pins.nix"),
            line: None,
            declaration: serde_json::from_str(declaration).unwrap(),
        })
        .into()
    }

    fn selected(wanted: &[&str], excluded: &[&str]) -> Result<Selection, Vec<String>> {
        let owned = |names: &[&str]| {
            names
                .iter()
                .map(|&name| name.to_owned())
                .collect::<Vec<_>>()
        };
        select(&collected(), &owned(wanted), &owned(excluded))
    }

    fn only(names: &[&str]) -> Result<Selection, Vec<String>> {
        Ok(Selection::Only(
            names.iter().map(|&name| name.to_owned()).collect(),
        ))
    }

    #[test]
    fn pins_and_groups_are_chosen_by_name() {
        assert_eq!(selected(&[], &[]), Ok(Selection::Everything));
        assert_eq!(selected(&["hjem"], &[]), only(&["hjem"]));
        assert_eq!(
            selected(&["hjem", "opencloud"], &[]),
            only(&["hjem", "unzip", "calendar"])
        );
        assert_eq!(selected(&["opencloud"], &["unzip"]), only(&["calendar"]));
        assert_eq!(selected(&[], &["opencloud"]), only(&["nixpkgs", "hjem"]));
    }

    #[test]
    fn a_wrong_choice_is_an_error() {
        let error = |message: &str| Err(vec![message.to_owned()]);
        assert_eq!(
            selected(&["hjme"], &[]),
            error("no pin or group `hjme`, did you mean `hjem`?")
        );
        assert_eq!(
            selected(&[], &["opncloud"]),
            error("no pin or group `opncloud`, did you mean `opencloud`?")
        );
        assert_eq!(
            selected(&["something"], &[]),
            error("no pin or group `something`")
        );
        assert_eq!(
            selected(&["unzip"], &["opencloud"]),
            error("`--exclude` leaves no pin")
        );
    }
}
