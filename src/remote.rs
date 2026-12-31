use std::collections::BTreeMap;

fn parse_refs(output: &str) -> BTreeMap<String, String> {
    let mut refs = BTreeMap::new();

    for line in output.lines() {
        if let Some((commit, name)) = line.split_once('\t') {
            let name = name.strip_suffix("^{}").unwrap_or(name);
            refs.insert(name.to_owned(), commit.to_owned());
        }
    }

    refs
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn refs(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, commit)| ((*name).to_owned(), (*commit).to_owned()))
            .collect()
    }

    #[test]
    fn every_line_is_a_name_and_its_commit() {
        let output = format!("{A}\tHEAD\n{A}\trefs/heads/main\n{B}\trefs/tags/v1.0\n");
        assert_eq!(
            parse_refs(&output),
            refs(&[("HEAD", A), ("refs/heads/main", A), ("refs/tags/v1.0", B)])
        );
    }

    #[test]
    fn an_annotated_tag_is_the_commit_it_points_to() {
        let output = format!("{A}\trefs/tags/v1.0\n{B}\trefs/tags/v1.0^{{}}\n");
        assert_eq!(parse_refs(&output), refs(&[("refs/tags/v1.0", B)]));
    }

    #[test]
    fn a_line_without_a_tab_is_ignored() {
        let output = format!("warning: redirecting\n\n{A}\tHEAD\n");
        assert_eq!(parse_refs(&output), refs(&[("HEAD", A)]));
    }

    #[test]
    fn no_output_is_no_refs() {
        assert_eq!(parse_refs(""), BTreeMap::new());
    }
}
