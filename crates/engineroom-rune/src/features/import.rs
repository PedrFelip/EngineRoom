//! Game import: the PGN draft, local files and Chess.com search.
use super::study::{StudyInput, classify};
use crate::{
    game::Game,
    state::{ImportSource, Page},
};
use engineroom_backend::imports::{
    Cursor, RemoteGame, SAVED_GAMES, SavedSearch, SearchRequest, SearchResult,
};
use rune::TextEdit;
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

/// Rune edits through &mut TextEdit, including paste, undo and replacement.
/// Any `&mut` access bumps `revision` — selection-only changes included —
/// so idle checkpoints can skip the text entirely.
pub struct DraftEdit {
    edit: TextEdit,
    revision: u64,
}

impl Default for DraftEdit {
    fn default() -> Self {
        Self {
            edit: TextEdit::new(""),
            revision: 0,
        }
    }
}

impl DraftEdit {
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}

impl std::ops::Deref for DraftEdit {
    type Target = TextEdit;
    fn deref(&self) -> &TextEdit {
        &self.edit
    }
}

impl std::ops::DerefMut for DraftEdit {
    fn deref_mut(&mut self) -> &mut TextEdit {
        self.revision = self.revision.wrapping_add(1);
        &mut self.edit
    }
}

/// Where an import result may land: the page, source and draft text at the
/// time of the request. A result for any other context is stale.
pub(crate) type FileContext = (Page, ImportSource, String);

#[derive(Default)]
pub struct FileImport {
    pub loading: bool,
    pub drag_over: bool,
    pub pending_picks: usize,
    pub dialog: Option<crate::file_dialog::FileDialog>,
    pub(crate) context: Option<FileContext>,
}

impl FileImport {
    /// Takes the context of a finished read, reporting whether it is current.
    pub(crate) fn finish_read(&mut self, current: &FileContext) -> bool {
        self.loading = false;
        self.context.take().as_ref() == Some(current)
    }
    pub(crate) fn finish_pick(&mut self) {
        self.pending_picks = self.pending_picks.saturating_sub(1);
    }
    pub(crate) fn busy(&self) -> bool {
        self.loading || self.pending_picks > 0
    }
}

/// How a game ended for one of its players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Won,
    Lost,
    Drawn,
}

/// Whether `user` played White, or `None` when they did not play the game.
pub(crate) fn played_white(game: &RemoteGame, user: &str) -> Option<bool> {
    if game.white.username.eq_ignore_ascii_case(user) {
        Some(true)
    } else if game.black.username.eq_ignore_ascii_case(user) {
        Some(false)
    } else {
        None
    }
}

/// How `game` ended for `user`, when they played it and it has a result.
pub(crate) fn outcome(game: &RemoteGame, user: &str) -> Option<Outcome> {
    let white = played_white(game, user)?;
    match game.result.as_str() {
        "1-0" => Some(if white { Outcome::Won } else { Outcome::Lost }),
        "0-1" => Some(if white { Outcome::Lost } else { Outcome::Won }),
        "1/2-1/2" => Some(Outcome::Drawn),
        _ => None,
    }
}

/// Time classes of the speed filter, by its position; the first is every one.
pub(crate) const SPEED_CLASSES: [&str; 5] = ["", "bullet", "blitz", "rapid", "daily"];

/// Two presses of one game closer than this analyse it.
const DOUBLE_PRESS: Duration = Duration::from_millis(400);

/// Paginated Chess.com archive browser. Only a bounded window of games is
/// kept; the cursor always continues after the last game the backend read.
#[derive(Default)]
pub struct ChessComImport {
    pub username: DraftEdit,
    pub filter: DraftEdit,
    pub loading: bool,
    pub searched: bool,
    /// Games dropped from the front of the window so far.
    pub offset: usize,
    pub games: Vec<RemoteGame>,
    pub selected: Option<usize>,
    pub speed: usize,
    pub(crate) speed_open: bool,
    /// Shows only the games that ended like this for the searched user.
    pub outcome: Option<Outcome>,
    pub(crate) outcome_open: bool,
    /// What went wrong with the last search, apart from the field's own error.
    pub error: Option<String>,
    /// Unix time the first page was read.
    pub updated: Option<i64>,
    /// The next first page replaces `games`, which stay on screen until then.
    replacing: bool,
    /// Whether the saved listing was already asked for.
    asked: bool,
    pressed: Option<(String, Instant)>,
    /// The selected game, parsed once.
    shown: RefCell<Option<(String, Option<Rc<Game>>)>>,
    pub cursor: Option<Cursor>,
    pub warning: Option<String>,
    pub skipped: Option<String>,
    pub(crate) selected_key: Option<String>,
    pub(crate) request: u64,
    /// Whose games these are: the username of the search that produced them,
    /// the verified provenance used to recognize the user among the players.
    pub(crate) searched_username: String,
}

/// Maximum games held at once, bounding PGN memory and Rune rows.
const WINDOW: usize = 100;

impl ChessComImport {
    pub(crate) fn request_id(&self) -> String {
        self.request.to_string()
    }

    /// Supersedes the current request; returns the id to cancel.
    pub(crate) fn invalidate(&mut self) -> String {
        let id = self.request_id();
        self.request += 1;
        self.loading = false;
        self.replacing = false;
        id
    }

    /// Whether there is a listing, or an attempt at one, to show.
    pub(crate) fn listing(&self) -> bool {
        !self.searched_username.is_empty()
            && (self.searched || self.loading || !self.games.is_empty() || self.error.is_some())
    }

    /// Whether the games on screen are being read again.
    pub(crate) fn refreshing(&self) -> bool {
        self.loading && self.replacing
    }

    /// Reads the first page again, keeping the current games until it arrives.
    pub(crate) fn refresh(&mut self) -> SearchRequest {
        self.replacing = true;
        self.search_request(None)
    }

    /// Whether to ask for the listing saved by an earlier run. Says so once.
    pub(crate) fn ask_saved(&mut self) -> bool {
        !self.listing() && !std::mem::replace(&mut self.asked, true)
    }

    /// Shows the listing saved for `user`, unless there already is another.
    pub(crate) fn restore(&mut self, saved: SavedSearch, user: &str) -> bool {
        if user.is_empty() || !saved.username.eq_ignore_ascii_case(user) || self.listing() {
            return false;
        }
        self.username.replace_text(&saved.username);
        self.searched_username = saved.username;
        self.searched = true;
        self.updated = Some(saved.fetched_at);
        self.games = saved.games;
        self.cursor = saved.cursor;
        true
    }

    /// The listing worth saving: one that starts at the newest game.
    pub(crate) fn to_save(&self) -> Option<SavedSearch> {
        (self.offset == 0 && !self.games.is_empty() && self.games.len() <= SAVED_GAMES).then(|| {
            SavedSearch {
                username: self.searched_username.clone(),
                fetched_at: self.updated.unwrap_or_default(),
                games: self.games.clone(),
                cursor: self.cursor.clone(),
            }
        })
    }

    /// Forgets loaded games and selection for a new search or username.
    pub(crate) fn clear_results(&mut self) {
        self.filter.replace_text("");
        self.outcome = None;
        self.error = None;
        self.updated = None;
        self.searched = false;
        self.selected = None;
        self.selected_key = None;
        self.games.clear();
        self.offset = 0;
        self.cursor = None;
    }

    /// Builds the request for the first page (`None`) or a later one. A
    /// fresh search clears stale feedback; a pagination retry keeps the
    /// previous warning until the new page settles, so a failure does not
    /// erase what the loaded games already reported.
    pub(crate) fn search_request(&mut self, cursor: Option<Cursor>) -> SearchRequest {
        if cursor.is_none() {
            self.warning = None;
            self.skipped = None;
            self.searched_username = self.username.text.trim().into();
        }
        SearchRequest {
            owner: "window".into(),
            request_id: self.request_id(),
            username: self.username.text.trim().into(),
            cursor,
        }
    }

    /// Adds a page, reporting whether it starts the listing.
    pub(crate) fn append_page(&mut self, result: SearchResult) -> bool {
        if std::mem::take(&mut self.replacing) || !self.searched {
            self.games.clear();
            self.offset = 0;
            self.updated = Some(crate::state::unix_now());
        }
        let starts = self.games.is_empty();
        self.searched = true;
        self.error = None;
        self.games.extend(result.items);
        let removed = self.games.len().saturating_sub(WINDOW);
        if removed > 0 {
            self.games.drain(..removed);
            self.offset += removed;
        }
        // A filter can hide the selection while its game is still in the window.
        if let Some(key) = &self.selected_key
            && !self.games.iter().any(|game| game_key(game) == *key)
        {
            self.selected_key = None;
        }
        self.sync_selection();
        self.cursor = result.next_cursor;
        self.skipped = (result.skipped_invalid > 0 || result.skipped_unsupported > 0).then(|| {
            format!(
                "Partidas ignoradas nesta busca · Inválidas: {} · Modalidades não suportadas: {}",
                result.skipped_invalid, result.skipped_unsupported
            )
        });
        self.warning = result.warning.map(|e| e.to_string());
        starts
    }

    pub(crate) fn select(&mut self, index: usize) {
        if let Some(game) = self.games.get(index) {
            self.selected = Some(index);
            self.selected_key = Some(game_key(game));
        }
    }

    /// Selects the first game shown.
    pub(crate) fn select_first(&mut self) {
        if let Some(index) = self.games.iter().position(|game| self.shows(game)) {
            self.select(index);
        }
    }

    pub(crate) fn unselect(&mut self) {
        self.selected = None;
        self.selected_key = None;
    }

    /// Selects a pressed game; true when it is the second press in a row.
    pub(crate) fn press(&mut self, index: usize, now: Instant) -> bool {
        self.select(index);
        let Some(key) = self.selected_key.clone() else {
            return false;
        };
        let last = self.pressed.take();
        if last.is_some_and(|(last, at)| last == key && now.duration_since(at) < DOUBLE_PRESS) {
            return true;
        }
        self.pressed = Some((key, now));
        false
    }

    /// The selected game, or `None` when its PGN cannot be read.
    pub(crate) fn shown_game(&self) -> Option<Rc<Game>> {
        let game = self.games.get(self.selected?)?;
        let key = self.selected_key.as_ref()?;
        let mut shown = self.shown.borrow_mut();
        if shown.as_ref().is_none_or(|(read, _)| read != key) {
            *shown = Some((key.clone(), crate::game::parse(&game.pgn).ok().map(Rc::new)));
        }
        shown.as_ref()?.1.clone()
    }

    /// Whether the filters let `game` through.
    pub(crate) fn shows(&self, game: &RemoteGame) -> bool {
        let class = SPEED_CLASSES[self.speed.min(SPEED_CLASSES.len() - 1)];
        let query = self.filter.text.trim().to_lowercase();
        let plays = |name: &str| name.to_lowercase().contains(&query);
        (class.is_empty() || game.time_class.as_deref() == Some(class))
            && (query.is_empty() || plays(&game.white.username) || plays(&game.black.username))
            && (self.outcome.is_none() || outcome(game, &self.searched_username) == self.outcome)
    }

    /// Re-resolves the selection under the filters. A hidden game is not
    /// selected, but comes back with them.
    pub(crate) fn sync_selection(&mut self) {
        self.selected = self.selected_key.as_deref().and_then(|key| {
            self.games
                .iter()
                .position(|game| game_key(game) == key && self.shows(game))
        });
    }
}

fn game_key(game: &RemoteGame) -> String {
    if game.url.is_empty() {
        format!("{}\0{}\0{}", game.end_time, game.white.username, game.pgn)
    } else {
        game.url.clone()
    }
}

/// The study field, shared by the start and review pages, and its results.
#[derive(Default)]
pub struct ImportState {
    /// The field's text: a PGN or a Chess.com username.
    pub pgn: DraftEdit,
    /// What the field held at a text revision, so a frame never parses twice.
    study: RefCell<Option<(u64, Rc<StudyInput>)>>,
    pub(crate) profile_open: bool,
    pub source: ImportSource,
    pub error: Option<String>,
    pub file: FileImport,
    pub chess: ChessComImport,
}

impl ImportState {
    pub(crate) fn study(&self) -> Rc<StudyInput> {
        let revision = self.pgn.revision();
        let mut cached = self.study.borrow_mut();
        match &*cached {
            Some((read, study)) if *read == revision => study.clone(),
            _ => {
                let study = Rc::new(classify(&self.pgn.text));
                *cached = Some((revision, study.clone()));
                study
            }
        }
    }

    /// The context an asynchronous file read or pick must still match.
    pub(crate) fn context(&self, page: Page) -> FileContext {
        (page, self.source, self.pgn.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engineroom_backend::imports::{Player, StopReason};

    fn game(index: usize, class: &str) -> RemoteGame {
        RemoteGame {
            url: format!("https://example.invalid/game/{index}"),
            end_time: index as u64,
            time_class: Some(class.into()),
            white: Player {
                username: format!("white{index}"),
                rating: None,
            },
            black: Player {
                username: "black".into(),
                rating: None,
            },
            result: "1-0".into(),
            pgn: format!("[Event \"{index}\"]\n\n1. e4 *"),
        }
    }

    fn page(range: std::ops::Range<usize>, skipped: usize) -> SearchResult {
        SearchResult {
            items: range.map(|i| game(i, "blitz")).collect(),
            next_cursor: None,
            archives_read: 1,
            skipped_invalid: skipped,
            skipped_unsupported: 0,
            stop_reason: StopReason::Page,
            warning: None,
        }
    }

    #[test]
    fn invalidate_supersedes_the_pending_request() {
        let mut chess = ChessComImport {
            loading: true,
            ..ChessComImport::default()
        };
        let cancelled = chess.invalidate();
        assert_eq!(cancelled, "0");
        assert_eq!(chess.request_id(), "1");
        assert!(!chess.loading);
        assert_eq!(chess.search_request(None).request_id, "1");
    }

    #[test]
    fn a_page_retry_keeps_feedback_while_a_fresh_search_clears_it() {
        let mut chess = ChessComImport::default();
        chess.username.replace_text("  someone ");
        chess.append_page(page(0..3, 2));
        assert!(chess.skipped.is_some());
        chess.warning = Some("partial".into());
        let request = chess.search_request(chess.cursor.clone().or(Some(Cursor {
            username: "someone".into(),
            year: 2026,
            month: 1,
            before: None,
        })));
        assert_eq!(request.username, "someone");
        assert!(chess.warning.is_some() && chess.skipped.is_some());
        chess.search_request(None);
        assert!(chess.warning.is_none() && chess.skipped.is_none());
    }

    #[test]
    fn the_window_stays_bounded_and_the_selection_follows_its_game() {
        let mut chess = ChessComImport::default();
        chess.append_page(page(0..60, 0));
        chess.select(50);
        chess.append_page(page(60..130, 0));
        assert_eq!(chess.games.len(), WINDOW);
        assert_eq!(chess.offset, 30);
        assert_eq!(chess.selected, Some(20), "index shifts with the window");
        chess.speed = 2;
        chess.filter.replace_text("WHITE50");
        chess.sync_selection();
        assert_eq!(chess.selected, Some(20), "filter keeps the selected game");
        chess.speed = 1;
        chess.filter.replace_text("");
        chess.sync_selection();
        assert_eq!(chess.selected, None, "a hidden game is not selected");
        chess.speed = 0;
        chess.sync_selection();
        assert_eq!(chess.selected, Some(20), "showing it again restores it");
        chess.append_page(page(130..200, 0));
        assert_eq!(chess.offset, 100);
        assert!(chess.selected_key.is_none(), "an evicted game is forgotten");
        chess.clear_results();
        assert!(chess.games.is_empty() && chess.offset == 0 && !chess.searched);
    }

    #[test]
    fn a_result_reads_from_the_side_of_the_player() {
        let mut played = game(1, "blitz");
        assert_eq!(outcome(&played, "WHITE1"), Some(Outcome::Won));
        assert_eq!(outcome(&played, "black"), Some(Outcome::Lost));
        assert_eq!(outcome(&played, "alguém"), None);
        played.result = "0-1".into();
        assert_eq!(outcome(&played, "white1"), Some(Outcome::Lost));
        assert_eq!(outcome(&played, "black"), Some(Outcome::Won));
        played.result = "1/2-1/2".into();
        assert_eq!(outcome(&played, "black"), Some(Outcome::Drawn));
        played.result = "*".into();
        assert_eq!(outcome(&played, "black"), None);

        let mut chess = ChessComImport {
            searched_username: "black".into(),
            outcome: Some(Outcome::Won),
            ..ChessComImport::default()
        };
        assert!(!chess.shows(&played), "an unfinished game was not won");
        chess.outcome = None;
        assert!(chess.shows(&played));
    }

    #[test]
    fn a_refresh_keeps_the_old_games_until_the_new_ones_arrive() {
        let mut chess = ChessComImport::default();
        chess.username.replace_text("black");
        chess.search_request(None);
        chess.append_page(page(0..3, 0));
        chess.select(1);
        chess.refresh();
        chess.loading = true;
        assert!(chess.refreshing() && chess.games.len() == 3);
        chess.append_page(page(1..5, 0));
        assert_eq!(chess.games.len(), 4);
        assert_eq!(chess.selected, Some(0), "the selected game moved");
        chess.refresh();
        chess.invalidate();
        chess.append_page(page(5..6, 0));
        assert_eq!(chess.games.len(), 5, "a cancelled refresh replaces nothing");
    }

    #[test]
    fn the_saved_listing_returns_only_for_its_user_and_never_over_another() {
        let mut first = ChessComImport::default();
        first.username.replace_text("black");
        first.search_request(None);
        assert!(first.to_save().is_none(), "nothing to save yet");
        first.append_page(page(0..3, 0));
        let saved = first.to_save().expect("a listing to save");
        first.append_page(page(3..60, 0));
        assert!(first.to_save().is_none(), "too long to keep");

        let mut chess = ChessComImport::default();
        assert!(!chess.restore(saved.clone(), ""));
        assert!(!chess.restore(saved.clone(), "outra"));
        assert!(!chess.listing());
        assert!(chess.ask_saved() && !chess.ask_saved(), "asked once");
        assert!(chess.restore(saved.clone(), "BLACK"));
        assert!(chess.listing() && chess.games.len() == 3 && chess.updated.is_some());
        assert!(!chess.restore(saved, "black"), "the newer listing stays");
    }

    #[test]
    fn only_a_quick_second_press_of_the_same_game_analyses_it() {
        let mut chess = ChessComImport::default();
        chess.append_page(page(0..3, 0));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!chess.press(1, at(0)));
        assert!(!chess.press(2, at(100)), "another game");
        assert!(chess.press(2, at(200)));
        assert!(!chess.press(2, at(300)), "the pair was already used");
        assert!(!chess.press(2, at(900)), "too late");
    }

    #[test]
    fn stale_file_reads_are_rejected_by_context() {
        let mut file = FileImport {
            loading: true,
            context: Some((Page::Home, ImportSource::File, String::new())),
            ..FileImport::default()
        };
        assert!(!file.finish_read(&(Page::Home, ImportSource::Paste, String::new())));
        assert!(!file.loading && file.context.is_none());
        file.context = Some((Page::Home, ImportSource::File, "x".into()));
        assert!(file.finish_read(&(Page::Home, ImportSource::File, "x".into())));
    }
}
