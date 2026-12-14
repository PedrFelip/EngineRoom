//! Matching loaded history entries without regard to case or accents.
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

/// A normalized query reusable across all entries in a history render.
///
/// Each entry is folded into one scratch buffer that every entry reuses, so a
/// render allocates for the query and the buffer, not per entry, and an empty
/// query matches without folding anything.
pub(super) struct HistorySearch {
    query: Vec<char>,
    scratch: Vec<char>,
}

impl HistorySearch {
    pub(super) fn new(query: &str) -> Self {
        let mut folded = Vec::new();
        fold_into(query.trim(), &mut folded);
        Self {
            query: folded,
            scratch: Vec::new(),
        }
    }

    pub(super) fn matches(&mut self, white: &str, black: &str) -> bool {
        if self.query.is_empty() {
            return true;
        }
        self.scratch.clear();
        fold_into(white, &mut self.scratch);
        self.scratch.push(' ');
        fold_into(black, &mut self.scratch);
        self.scratch
            .windows(self.query.len())
            .any(|window| window == self.query.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::HistorySearch;

    #[test]
    fn matches_either_player_case_and_accent_insensitively() {
        assert!(HistorySearch::new("  JOSE  ").matches("José Capablanca", "MÁRIA"));
        assert!(HistorySearch::new("maria").matches("José", "MÁRIA"));
        assert!(HistorySearch::new("josé").matches("Jose\u{301}", "Maria"));
        assert!(!HistorySearch::new("carlsen").matches("José", "Maria"));
        assert!(HistorySearch::new("  ").matches("José", "Maria"));
    }

    #[test]
    fn one_query_can_match_multiple_entries_and_player_boundary() {
        let mut search = HistorySearch::new("é ma");
        assert!(search.matches("José", "Maria"));
        assert!(search.matches("JOSE", "Magnus"));
        assert!(!search.matches("Maria", "José"));
    }

    #[test]
    fn reusing_the_buffer_never_leaks_a_previous_entry() {
        let mut search = HistorySearch::new("ana");
        assert!(search.matches("Ana Costa", "Bruno"));
        assert!(
            !search.matches("Bo", "Li"),
            "a shorter entry must not see stale text"
        );
        assert!(!search.matches("", ""));
        assert!(search.matches("x", "Mariana"));
        // Folding can change length (ß lowercases to itself, İ to two chars).
        assert!(HistorySearch::new("i\u{307}").matches("İrem", "Duru"));
    }
}
