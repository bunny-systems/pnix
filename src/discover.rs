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
}
