use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) fn discover(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    search(root, &mut found)?;
    found.sort();
    Ok(found)
}

fn search(folder: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(folder).map_err(|error| name_path(folder, error))? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if entry.file_type()?.is_dir() {
            if !name.starts_with('.') && !is_other_project(&path) {
                search(&path, found)?;
            }
        } else if name.ends_with(".nix") && path.is_file() {
            let content = fs::read(&path).map_err(|error| name_path(&path, error))?;
            if declares_pins(&String::from_utf8_lossy(&content)) {
                found.push(path);
            }
        }
    }
    Ok(())
}

fn is_other_project(folder: &Path) -> bool {
    folder.join(".pnix").is_dir()
}

fn name_path(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn declares_pins(text: &str) -> bool {
    text.match_indices("pins").any(|(start, word)| {
        let before = &text[..start];
        let after = &text[start + word.len()..];

        if before.ends_with(|c: char| c.is_alphanumeric() || "_-./".contains(c)) {
            return false;
        }

        let is_assigned = after
            .strip_prefix('"')
            .unwrap_or(after)
            .trim_start()
            .starts_with(['.', '=']);
        let is_inherited = before
            .rsplit(';')
            .next()
            .is_some_and(|statement| statement.contains("inherit"));

        is_assigned || is_inherited
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declaration_is_found() {
        for text in [
            "{ pins.foo = { }; }",
            "{ pins = { }; }",
            "{ pins\n  = { }; }",
            r#"{ "pins".foo = { }; }"#,
            "{ inherit pins; }",
            "{ inherit (x) a pins b; }",
            "{ inherit (import ./x.nix { }) pins; }",
        ] {
            assert!(declares_pins(text), "{text}");
        }
    }

    #[test]
    fn other_uses_of_the_word_are_ignored() {
        for text in [
            "config.pins.foo",
            "./.tack/pins.toml",
            "{ spins = 1; }",
            "{ my-pins = 1; }",
            "{ inherit (x) a; b = [ pins ]; }",
            "[ python3Packages.foo pins ]",
        ] {
            assert!(!declares_pins(text), "{text}");
        }
    }

    #[test]
    fn only_nix_files_that_declare_pins_are_found() {
        let root = std::env::temp_dir().join(format!("pnix-discover-{}", std::process::id()));
        for (file, content) in [
            ("pins.nix", "{ pins.nixpkgs = { }; }"),
            ("aspects/deep/foot.nix", "{ pins.foot = { }; }"),
            ("aspects/plain.nix", "{ }"),
            ("notes.md", "pins.foo = { };"),
            (".pnix/default.nix", "{ pins.hidden = { }; }"),
            ("example/.pnix/default.nix", "{ }"),
            ("example/pins.nix", "{ pins.other = { }; }"),
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }

        let found = discover(&root);
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(
            found.unwrap(),
            [root.join("aspects/deep/foot.nix"), root.join("pins.nix")]
        );
    }

    #[test]
    fn an_error_names_the_folder() {
        let error = discover(Path::new("/does/not/exist")).unwrap_err();
        assert!(
            error.to_string().starts_with("/does/not/exist: "),
            "{error}"
        );
    }
}
