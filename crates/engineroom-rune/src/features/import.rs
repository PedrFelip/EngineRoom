//! Game import: the PGN draft, local files and Chess.com search.
use crate::state::{ImportSource, Page};
use engineroom_backend::imports::{Cursor, RemoteGame, SearchRequest, SearchResult};
use rune::TextEdit;

/// Rune edits through &mut TextEdit, including paste, undo and replacement.
/// Any `&mut` access bumps `revision` — selection-only changes included —
/// so the checkpoint signature uses a cached hash of the text keyed by that
/// revision: a bump with unchanged text rehashes once and yields the same
/// signature (no spurious checkpoint), while idle polls never read the
/// draft's bytes.
pub struct DraftPgn {
    edit: TextEdit,
    revision: u64,
    resolved: std::cell::Cell<Option<(u64, u64)>>,
}

impl Default for DraftPgn {
    fn default() -> Self {
        Self {
            edit: TextEdit::new(""),
            revision: 0,
            resolved: std::cell::Cell::new(None),
        }
    }
}

impl DraftPgn {
    /// Hash of the current text, recomputed only after a revision bump.
    pub(crate) fn signature_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        if let Some((revision, hash)) = self.resolved.get()
            && revision == self.revision
        {
            return hash;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.edit.text.hash(&mut hasher);
        let hash = hasher.finish();
        self.resolved.set(Some((self.revision, hash)));
        hash
    }
}

impl std::ops::Deref for DraftPgn {
    type Target = TextEdit;
    fn deref(&self) -> &TextEdit {
        &self.edit
    }
}

impl std::ops::DerefMut for DraftPgn {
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

/// Paginated Chess.com archive browser. Only a bounded window of games is
/// kept; the cursor always continues after the last game the backend read.
pub struct ChessComImport {
    pub username: TextEdit,
    pub filter: TextEdit,
    pub loading: bool,
    pub searched: bool,
    /// Games dropped from the front of the window so far.
    pub offset: usize,
    pub games: Vec<RemoteGame>,
    pub selected: Option<usize>,
    pub speed: usize,
    pub cursor: Option<Cursor>,
    pub warning: Option<String>,
    pub skipped: Option<String>,
    pub(crate) selected_key: Option<String>,
    pub(crate) request: u64,
}

impl Default for ChessComImport {
    fn default() -> Self {
        Self {
            username: TextEdit::new(""),
            filter: TextEdit::new(""),
            loading: false,
            searched: false,
            offset: 0,
            games: Vec::new(),
            selected: None,
            speed: 0,
            cursor: None,
            warning: None,
            skipped: None,
            selected_key: None,
            request: 0,
        }
    }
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
        id
    }

    /// Forgets loaded games and selection for a new search or username.
    pub(crate) fn clear_results(&mut self) {
        self.filter.replace_text("");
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
        }
        SearchRequest {
            owner: "window".into(),
            request_id: self.request_id(),
            username: self.username.text.trim().into(),
            cursor,
        }
    }

    pub(crate) fn append_page(&mut self, result: SearchResult) {
        self.searched = true;
        self.games.extend(result.items);
        let removed = self.games.len().saturating_sub(WINDOW);
        if removed > 0 {
            self.games.drain(..removed);
            self.offset += removed;
            self.selected = self.selected.and_then(|i| i.checked_sub(removed));
            // A filter can hide the selection while its game is still in the window.
            if let Some(key) = &self.selected_key
                && !self.games.iter().any(|game| game_key(game) == *key)
            {
                self.selected_key = None;
            }
        }
        self.cursor = result.next_cursor;
        self.skipped = (result.skipped_invalid > 0 || result.skipped_unsupported > 0).then(|| {
            format!(
                "Partidas ignoradas nesta busca · Inválidas: {} · Modalidades não suportadas: {}",
                result.skipped_invalid, result.skipped_unsupported
            )
        });
        self.warning = result.warning.map(|e| e.to_string());
    }

    pub(crate) fn select(&mut self, index: usize) {
        if let Some(game) = self.games.get(index) {
            self.selected = Some(index);
            self.selected_key = Some(game_key(game));
        }
    }

    /// Re-resolves the selection under the visible speed/name filter.
    pub(crate) fn sync_selection(&mut self, speed: usize, query: &str) {
        let query = query.trim().to_lowercase();
        let Some(key) = self.selected_key.as_deref() else {
            self.selected = None;
            return;
        };
        self.selected = self.games.iter().position(|game| {
            game_key(game) == key
                && (speed == 0
                    || game.time_class.as_deref()
                        == Some(["", "bullet", "blitz", "rapid", "daily"][speed]))
                && (query.is_empty()
                    || game.white.username.to_lowercase().contains(&query)
                    || game.black.username.to_lowercase().contains(&query))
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

/// Everything on the Home import panel.
#[derive(Default)]
pub struct ImportState {
    pub pgn: DraftPgn,
    pub source: ImportSource,
    pub error: Option<String>,
    pub file: FileImport,
    pub chess: ChessComImport,
}

impl ImportState {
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
        chess.sync_selection(2, "WHITE50");
        assert_eq!(chess.selected, Some(20), "filter keeps the selected game");
        chess.sync_selection(1, "");
        assert_eq!(chess.selected, None, "a hidden game is not selected");
        chess.sync_selection(0, "");
        assert_eq!(chess.selected, Some(20), "showing it again restores it");
        chess.append_page(page(130..200, 0));
        assert_eq!(chess.offset, 100);
        assert!(chess.selected_key.is_none(), "an evicted game is forgotten");
        chess.clear_results();
        assert!(chess.games.is_empty() && chess.offset == 0 && !chess.searched);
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
