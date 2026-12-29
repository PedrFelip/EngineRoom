//! Quick search over sessions, saved reviews and commands (Ctrl+K).
use crate::{
    session_style::SessionKey,
    state::{Appearance, Page, SettingsSection},
};
use engineroom_backend::{
    db::games::{GamePage, GameSummary},
    text_search::TextSearch,
};
use rune::TextEdit;

/// What choosing an entry does. It also identifies the entry, so the chosen
/// one stays chosen while saved reviews arrive around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PaletteAction {
    Session(SessionKey),
    Review(i64),
    Go(Page),
    NewGame,
    OpenFile,
    Train,
    DailyPuzzle,
    NewFolder,
    Flip,
    Export,
    NextMistake,
    SidePanel,
    Sidebar,
    Appearance(Appearance),
    Sound,
    Motion,
    Settings(SettingsSection),
    /// Reaches the network, so it is never chosen by itself.
    SearchChess(String),
}

/// Groups in the order they are always listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteGroup {
    Sessions,
    Reviews,
    Actions,
}

impl PaletteGroup {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Sessions => "Sessões",
            Self::Reviews => "Revisões salvas",
            Self::Actions => "Ações",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PaletteEntry {
    pub group: PaletteGroup,
    pub action: PaletteAction,
    pub title: String,
    pub detail: String,
    /// Other words that find a command.
    pub words: &'static str,
}

impl PaletteEntry {
    pub(crate) fn matches(&self, search: &mut TextSearch) -> bool {
        search.matches(&[&self.title, &self.detail, self.words])
    }
}

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: TextEdit,
    /// The entry the person moved to; the first one until then.
    pub(crate) chosen: Option<PaletteAction>,
    /// Saved reviews found for the query, while it has text.
    pub results: Vec<GameSummary>,
    pub loading: bool,
    pub error: Option<String>,
    request_id: u64,
}

impl PaletteState {
    pub(crate) fn show(&mut self) {
        *self = Self {
            open: true,
            request_id: self.request_id + 1,
            ..Self::default()
        };
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        // A late answer must not reach the next search.
        self.request_id += 1;
    }

    pub(crate) fn text(&self) -> &str {
        self.query.text.trim()
    }

    /// The query changed: returns the token of the search it needs, if any.
    pub(crate) fn edited(&mut self) -> Option<u64> {
        self.chosen = None;
        self.error = None;
        self.request_id += 1;
        self.loading = !self.text().is_empty();
        if !self.loading {
            self.results.clear();
        }
        self.loading.then_some(self.request_id)
    }

    pub(crate) fn apply(&mut self, request_id: u64, result: Result<GamePage, String>) {
        if request_id != self.request_id {
            return;
        }
        self.loading = false;
        match result {
            Ok(page) => self.results = page.games,
            Err(error) => {
                self.results.clear();
                self.error = Some(error);
            }
        }
    }

    /// The entry Return runs: the one moved to, else the first that stays on
    /// this computer.
    pub(crate) fn selected(&self, entries: &[PaletteEntry]) -> Option<usize> {
        let chosen = self
            .chosen
            .as_ref()
            .and_then(|chosen| entries.iter().position(|entry| entry.action == *chosen));
        chosen.or_else(|| {
            entries
                .iter()
                .position(|entry| !matches!(entry.action, PaletteAction::SearchChess(_)))
        })
    }

    /// Moves the choice by one entry, around the ends.
    pub(crate) fn step(&mut self, entries: &[PaletteEntry], forward: bool) {
        if entries.is_empty() {
            return;
        }
        let last = entries.len() - 1;
        let next = match (self.selected(entries), forward) {
            (Some(at), true) if at < last => at + 1,
            (Some(at), false) if at > 0 => at - 1,
            (_, true) => 0,
            (_, false) => last,
        };
        self.chosen = Some(entries[next].action.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(action: PaletteAction) -> PaletteEntry {
        PaletteEntry {
            group: PaletteGroup::Actions,
            action,
            title: "Entrada".into(),
            detail: String::new(),
            words: "",
        }
    }

    fn page() -> GamePage {
        GamePage {
            games: Vec::new(),
            total: 0,
            next_cursor: None,
        }
    }

    #[test]
    fn arrows_go_around_and_the_choice_follows_its_entry() {
        let mut palette = PaletteState::default();
        let mut entries = vec![entry(PaletteAction::Sound), entry(PaletteAction::Motion)];
        assert_eq!(palette.selected(&entries), Some(0));
        palette.step(&entries, false);
        assert_eq!(palette.selected(&entries), Some(1));
        entries.insert(0, entry(PaletteAction::Review(3)));
        assert_eq!(palette.selected(&entries), Some(2), "results came in above");
        palette.step(&entries, true);
        assert_eq!(palette.selected(&entries), Some(0));
        palette.step(&[], true);
        assert_eq!(palette.selected(&[]), None);
    }

    #[test]
    fn the_network_is_never_the_default_choice() {
        let mut palette = PaletteState::default();
        let entries = [entry(PaletteAction::SearchChess("ana".into()))];
        assert_eq!(palette.selected(&entries), None);
        palette.step(&entries, true);
        assert_eq!(palette.selected(&entries), Some(0));
    }

    #[test]
    fn only_the_newest_search_answers() {
        let mut palette = PaletteState::default();
        palette.show();
        palette.query.replace_text("a");
        let old = palette.edited().expect("search");
        palette.query.replace_text("an");
        let newest = palette.edited().expect("search");
        palette.apply(old, Err("late".into()));
        assert!(palette.loading && palette.error.is_none());
        palette.apply(newest, Ok(page()));
        assert!(!palette.loading);
        palette.query.replace_text(" ");
        assert_eq!(palette.edited(), None);
        palette.query.replace_text("b");
        let closed = palette.edited().expect("search");
        palette.close();
        palette.show();
        palette.apply(closed, Err("late".into()));
        assert!(palette.error.is_none());
    }
}
