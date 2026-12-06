//! Names of the open tree that a doubtful word may be.

/// Names (surnames, given names, places) to compare doubtful words with,
/// usually those of the open tree.
#[derive(Debug, Clone, Default)]
pub struct Lexicon {
    /// (folded form, name as written).
    names: Vec<(String, String)>,
}

impl Lexicon {
    /// Keeps the single words of at least 4 letters, once each, in the given
    /// order (put the likeliest names first: [`Lexicon::close`] keeps it).
    pub fn new(names: impl IntoIterator<Item = String>) -> Self {
        let mut seen = std::collections::HashSet::new();
        let names = names
            .into_iter()
            .flat_map(|name| name.split([' ', ',']).map(str::to_owned).collect::<Vec<_>>())
            .map(|name| name.trim_matches(|c: char| !c.is_alphabetic()).to_owned())
            .filter(|name| name.chars().count() >= 4)
            .filter(|name| seen.insert(name.clone()))
            .map(|name| (fold(&name), name))
            .collect();
        Self { names }
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The names that `word` may be a misreading of: at most one edit per four
    /// letters away, accents and case aside, in the lexicon's order. The word
    /// itself is not one of them.
    pub fn close(&self, word: &str) -> Vec<String> {
        let folded = fold(word);
        let limit = (folded.chars().count() / 4).max(1);
        self.names
            .iter()
            .filter(|(f, name)| name != word && distance(f, &folded) <= limit)
            .map(|(_, name)| name.clone())
            .collect()
    }
}

/// Lowercase without accents.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ÿ' => 'y',
            c => c,
        })
        .collect()
}

/// Levenshtein distance, in characters.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut previous = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let current = row[j];
            row[j] = (row[j] + 1).min(row[j - 1] + 1).min(previous + usize::from(a[i - 1] != b[j - 1]));
            previous = current;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_names_in_order() {
        let lexicon =
            Lexicon::new(["Dorme".into(), "Jean-Louis Dorme".into(), "Morel".into(), "Fontaine-Denis".into()]);
        assert_eq!(lexicon.close("Dorne"), ["Dorme"]);
        assert_eq!(lexicon.close("Fontaime-Denis"), ["Fontaine-Denis"]);
        assert!(lexicon.close("Dorme").is_empty());
        assert!(lexicon.close("Guyot").is_empty());
    }

    #[test]
    fn accents_and_case_aside() {
        let lexicon = Lexicon::new(["Sézanne".into()]);
        assert_eq!(lexicon.close("sezane"), ["Sézanne"]);
    }
}
