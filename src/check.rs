use std::collections::{BTreeMap, BTreeSet};

use crate::collect::Collected;
use crate::declaration::Declaration;
use crate::pin::Pin;

#[derive(Debug, PartialEq)]
pub(crate) struct Problem {
    pub(crate) headline: String,
    pub(crate) details: Vec<String>,
}

type ByName<'a> = BTreeMap<&'a str, Vec<&'a Collected>>;

pub(crate) fn check(collected: &[Collected]) -> Result<Vec<Pin>, Vec<Problem>> {
    let mut by_name = ByName::new();
    for entry in collected {
        by_name.entry(&entry.name).or_default().push(entry);
    }

    let mut pins = Vec::new();
    let mut problems = Vec::new();
    for (name, entries) in &by_name {
        match check_name(name, entries, &by_name) {
            Ok(pin) => pins.push(pin),
            Err(problem) => problems.push(problem),
        }
    }
    problems.extend(check_groups(collected, &by_name));

    if problems.is_empty() {
        Ok(pins)
    } else {
        Err(problems)
    }
}

fn check_name(name: &str, entries: &[&Collected], by_name: &ByName) -> Result<Pin, Problem> {
    let declaration = &entries[0].declaration;

    let different: BTreeSet<String> = entries
        .iter()
        .flat_map(|entry| entry.declaration.different_fields(declaration))
        .collect();
    if !different.is_empty() {
        let different: Vec<String> = different.into_iter().collect();
        let mut details: Vec<String> = entries.iter().map(|entry| entry.location()).collect();
        details.push(format!("they differ in `{}`", different.join("`, `")));
        details.push("make them the same, or give one of them a different name".to_owned());
        return Err(Problem {
            headline: format!("pin `{name}` is declared differently"),
            details,
        });
    }

    let missing_pins = check_follows(declaration, by_name);
    match Pin::check(name, declaration) {
        Ok(pin) if missing_pins.is_empty() => Ok(pin),
        result => {
            let mut details = result.err().unwrap_or_default();
            details.extend(missing_pins);
            Err(Problem {
                headline: pin_and_files(name, entries),
                details,
            })
        }
    }
}

pub(crate) fn pin_and_files(name: &str, entries: &[&Collected]) -> String {
    let files: Vec<String> = entries.iter().map(|entry| entry.location()).collect();
    format!("pin `{name}` in {}", files.join(", "))
}

fn check_follows(declaration: &Declaration, by_name: &ByName) -> Vec<String> {
    declaration
        .follows
        .iter()
        .flatten()
        .filter(|(_, pin)| !by_name.contains_key(pin.as_str()))
        .map(|(input, pin)| format!("`follows.{input}` names `{pin}`, which is not a pin"))
        .collect()
}

fn check_groups(collected: &[Collected], by_name: &ByName) -> Vec<Problem> {
    let groups: BTreeSet<&String> = collected
        .iter()
        .flat_map(|entry| entry.declaration.groups.iter().flatten())
        .collect();

    groups
        .into_iter()
        .filter(|group| by_name.contains_key(group.as_str()))
        .map(|group| Problem {
            headline: format!("`{group}` is both a pin and a group, rename one of them"),
            details: Vec::new(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collected(name: &str, file: &str, declaration: &str) -> Collected {
        Collected {
            name: name.to_owned(),
            file: file.into(),
            line: None,
            declaration: serde_json::from_str(declaration).unwrap(),
        }
    }

    #[test]
    fn declarations_without_problems_become_pins() {
        let pins = check(&[
            collected(
                "nixpkgs",
                "pins.nix",
                r#"{ "source": "https://github.com/NixOS/nixpkgs" }"#,
            ),
            collected(
                "foot",
                "aspects/foot.nix",
                r#"{ "source": "https://codeberg.org/dnkl/foot" }"#,
            ),
        ])
        .unwrap();
        let names: Vec<&str> = pins.iter().map(|pin| pin.name.as_str()).collect();
        assert_eq!(names, ["foot", "nixpkgs"]);
    }

    #[test]
    fn problems_are_grouped_by_pin() {
        assert_eq!(
            check(&[
                collected(
                    "foot",
                    "aspects/foot.nix",
                    r#"{ "ref": "main", "prerelease": true }"#
                ),
                collected(
                    "nixpkgs",
                    "pins.nix",
                    r#"{ "source": "https://github.com/NixOS/nixpkgs" }"#
                ),
                collected("niri", "aspects/niri.nix", "{}"),
            ]),
            Err(vec![
                Problem {
                    headline: "pin `foot` in aspects/foot.nix".to_owned(),
                    details: vec![
                        "unknown field `ref`, use `branch` or `tag`".to_owned(),
                        "`prerelease` needs `version`".to_owned(),
                        "`source` is missing".to_owned(),
                    ],
                },
                Problem {
                    headline: "pin `niri` in aspects/niri.nix".to_owned(),
                    details: vec!["`source` is missing".to_owned()],
                },
            ])
        );
    }

    #[test]
    fn identical_declarations_are_one_pin() {
        let niri = r#"{ "source": "https://github.com/YaLTeR/niri", "branch": "main" }"#;
        let pins = check(&[
            collected("niri", "aspects/niri.nix", niri),
            collected("niri", "aspects/waybar.nix", niri),
        ])
        .unwrap();
        assert_eq!(pins.len(), 1);
    }

    #[test]
    fn different_declarations_with_the_same_name_are_a_problem() {
        let main = r#"{ "source": "https://github.com/YaLTeR/niri", "branch": "main" }"#;
        let other = r#"{ "source": "https://github.com/YaLTeR/niri", "branch": "other" }"#;
        assert_eq!(
            check(&[
                collected("niri", "aspects/niri.nix", main),
                collected("niri", "aspects/waybar.nix", other),
            ]),
            Err(vec![Problem {
                headline: "pin `niri` is declared differently".to_owned(),
                details: vec![
                    "aspects/niri.nix".to_owned(),
                    "aspects/waybar.nix".to_owned(),
                    "they differ in `branch`".to_owned(),
                    "make them the same, or give one of them a different name".to_owned(),
                ],
            }])
        );
    }

    #[test]
    fn a_problem_in_identical_declarations_names_every_file() {
        assert_eq!(
            check(&[
                collected("niri", "aspects/niri.nix", "{}"),
                collected("niri", "aspects/waybar.nix", "{}"),
            ]),
            Err(vec![Problem {
                headline: "pin `niri` in aspects/niri.nix, aspects/waybar.nix".to_owned(),
                details: vec!["`source` is missing".to_owned()],
            }])
        );
    }

    const NIXPKGS: &str = r#"{ "source": "https://github.com/NixOS/nixpkgs" }"#;

    #[test]
    fn follows_has_to_name_a_pin() {
        let niri = |pin| {
            format!(
                r#"{{ "source": "https://github.com/YaLTeR/niri", "follows": {{ "nixpkgs": "{pin}" }} }}"#
            )
        };
        assert!(
            check(&[
                collected("niri", "aspects/niri.nix", &niri("nixpkgs")),
                collected("nixpkgs", "pins.nix", NIXPKGS),
            ])
            .is_ok()
        );
        assert_eq!(
            check(&[
                collected("niri", "aspects/niri.nix", &niri("nixpgks")),
                collected("nixpkgs", "pins.nix", NIXPKGS),
            ]),
            Err(vec![Problem {
                headline: "pin `niri` in aspects/niri.nix".to_owned(),
                details: vec!["`follows.nixpkgs` names `nixpgks`, which is not a pin".to_owned()],
            }])
        );
    }

    #[test]
    fn following_a_pin_with_a_problem_is_not_a_second_problem() {
        assert_eq!(
            check(&[
                collected(
                    "niri",
                    "aspects/niri.nix",
                    r#"{ "ref": "main", "follows": { "nixpkgs": "nixpkgs", "a": "b" } }"#,
                ),
                collected("nixpkgs", "pins.nix", "{}"),
            ]),
            Err(vec![
                Problem {
                    headline: "pin `niri` in aspects/niri.nix".to_owned(),
                    details: vec![
                        "unknown field `ref`, use `branch` or `tag`".to_owned(),
                        "`source` is missing".to_owned(),
                        "`follows.a` names `b`, which is not a pin".to_owned(),
                    ],
                },
                Problem {
                    headline: "pin `nixpkgs` in pins.nix".to_owned(),
                    details: vec!["`source` is missing".to_owned()],
                },
            ])
        );
    }

    #[test]
    fn a_name_is_either_a_pin_or_a_group() {
        let grouped = r#"{ "source": "https://github.com/hyprwm/hyprlock", "groups": ["nixpkgs", "desktop"] }"#;
        assert_eq!(
            check(&[
                collected("hyprlock", "aspects/hyprlock.nix", grouped),
                collected("hypridle", "aspects/hypridle.nix", grouped),
                collected("nixpkgs", "pins.nix", NIXPKGS),
            ]),
            Err(vec![Problem {
                headline: "`nixpkgs` is both a pin and a group, rename one of them".to_owned(),
                details: vec![],
            }])
        );
    }
}
