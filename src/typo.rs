const MOST_TYPOS: usize = 2;

pub(crate) fn closest<'a>(word: &str, known: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    known
        .map(|known| (typos(word, known), known))
        .min()
        .filter(|(typos, _)| *typos <= MOST_TYPOS)
        .map(|(_, known)| known)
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
