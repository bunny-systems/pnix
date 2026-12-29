pub(crate) fn is_full_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_commits_have_40_or_64_hex_digits() {
        assert!(is_full_commit(&"a1".repeat(20)));
        assert!(is_full_commit(&"a1".repeat(32)));
    }

    #[test]
    fn anything_else_is_not_a_full_commit() {
        assert!(!is_full_commit(""));
        assert!(!is_full_commit("5c2a91f"));
        assert!(!is_full_commit(&"a".repeat(41)));
        assert!(!is_full_commit(&"g".repeat(40)));
    }
}
