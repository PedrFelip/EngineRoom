//! Matching short texts, such as player names, without regard to case or accents.
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Case- and accent-folded characters of `value`, appended to `out`.
fn fold_into(value: &str, out: &mut Vec<char>) {
    out.extend(
        value
            .nfd()
            .filter(|c| !is_combining_mark(*c))
            .flat_map(char::to_lowercase),
    );
}

/// A normalized query reusable across many entries.
///
/// An entry matches when it holds every word of the query, in any order.
/// Each entry is folded into one scratch buffer that every entry reuses, so a
/// search allocates for the query and the buffer, not per entry, and an empty
/// query matches without folding anything.
pub struct TextSearch {
    words: Vec<Vec<char>>,
    scratch: Vec<char>,
}

impl TextSearch {
    #[must_use]
    pub fn new(query: &str) -> Self {
        Self {
            words: query
                .split_whitespace()
                .map(|word| {
                    let mut folded = Vec::new();
                    fold_into(word, &mut folded);
                    folded
                })
                .filter(|word| !word.is_empty())
                .collect(),
            scratch: Vec::new(),
        }
    }

    /// Whether the query has nothing to look for.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether the fields together hold every word.
    pub fn matches(&mut self, fields: &[&str]) -> bool {
        if self.is_empty() {
            return true;
        }
        self.scratch.clear();
        for field in fields {
            fold_into(field, &mut self.scratch);
            self.scratch.push(' ');
        }
        self.words.iter().all(|word| {
            self.scratch
                .windows(word.len())
                .any(|window| window == word.as_slice())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::TextSearch;

    fn matches(query: &str, fields: &[&str]) -> bool {
        TextSearch::new(query).matches(fields)
    }

    #[test]
    fn case_accents_and_order_do_not_matter() {
        assert!(matches("  JOSE  ", &["José Capablanca", "MÁRIA"]));
        assert!(matches("maria", &["José", "MÁRIA"]));
        assert!(matches("josé", &["Jose\u{301}", "Maria"]));
        assert!(matches("maria josé", &["José", "Maria"]));
        assert!(!matches("carlsen", &["José", "Maria"]));
        assert!(!matches("jose carlsen", &["José", "Maria"]));
        assert!(matches("  ", &["José", "Maria"]));
        assert!(matches("i\u{307}", &["İrem", "Duru"]));
    }

    #[test]
    fn a_word_never_spans_two_fields() {
        assert!(!matches("anabruno", &["Ana", "Bruno"]));
    }

    #[test]
    fn reusing_the_buffer_never_leaks_a_previous_entry() {
        let mut search = TextSearch::new("ana");
        assert!(search.matches(&["Ana Costa", "Bruno"]));
        assert!(!search.matches(&["Bo", "Li"]));
        assert!(!search.matches(&["", ""]));
        assert!(search.matches(&["x", "Mariana"]));
    }
}
