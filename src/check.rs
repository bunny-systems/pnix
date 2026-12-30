use std::path::PathBuf;

use crate::declaration::Declaration;
use crate::pin::Pin;

#[derive(Debug, PartialEq)]
pub(crate) struct Collected {
    pub(crate) name: String,
    pub(crate) file: PathBuf,
    pub(crate) declaration: Declaration,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Problem {
    pub(crate) headline: String,
    pub(crate) details: Vec<String>,
}

pub(crate) fn check(collected: &[Collected]) -> Result<Vec<Pin>, Vec<Problem>> {
    let mut pins = Vec::new();
    let mut problems = Vec::new();

    for Collected {
        name,
        file,
        declaration,
    } in collected
    {
        match Pin::check(name, declaration) {
            Ok(pin) => pins.push(pin),
            Err(details) => problems.push(Problem {
                headline: format!("pin `{name}` in {}", file.display()),
                details,
            }),
        }
    }

    if problems.is_empty() {
        Ok(pins)
    } else {
        Err(problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collected(name: &str, file: &str, declaration: &str) -> Collected {
        Collected {
            name: name.to_owned(),
            file: file.into(),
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
        assert_eq!(names, ["nixpkgs", "foot"]);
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
}
