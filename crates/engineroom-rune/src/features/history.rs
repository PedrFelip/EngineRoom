//! Saved-game history: listing, paging, opening and deleting.
use super::import::DraftEdit;
use engineroom_backend::db::games::{GameCursor, GamePage, GameSummary};
use std::{
    cell::RefCell,
    ops::{Deref, DerefMut},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

/// A number never handed out before in this process, so a list or projection
/// that replaces another can never be mistaken for it.
fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The loaded games. Any mutable access takes a new revision, so an insert,
/// removal, reorder or edit in place always invalidates what derives from it.
pub struct HistoryItems {
    games: Vec<GameSummary>,
    revision: u64,
}

impl From<Vec<GameSummary>> for HistoryItems {
    fn from(games: Vec<GameSummary>) -> Self {
        Self {
            games,
            revision: next_revision(),
        }
    }
}

impl Default for HistoryItems {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl FromIterator<GameSummary> for HistoryItems {
    fn from_iter<I: IntoIterator<Item = GameSummary>>(games: I) -> Self {
        games.into_iter().collect::<Vec<_>>().into()
    }
}

impl Deref for HistoryItems {
    type Target = Vec<GameSummary>;
    fn deref(&self) -> &Self::Target {
        &self.games
    }
}

impl DerefMut for HistoryItems {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.revision = next_revision();
        &mut self.games
    }
}

/// Indices into the loaded games that match the filter, in list order.
#[derive(Clone)]
pub(crate) struct HistoryProjection {
    pub(crate) rows: Rc<[usize]>,
    /// Equal versions list the same games in the same order.
    pub(crate) version: u64,
}

struct CachedProjection {
    items_revision: u64,
    query: String,
    projection: HistoryProjection,
}

/// The last history request, kept so a failure can be retried as-is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HistoryOperation {
    List,
    Page { created_at: String, id: i64 },
    Open { id: i64, reanalyze: bool },
}

#[derive(Default)]
pub struct HistoryState {
    pub filter: DraftEdit,
    pub items: HistoryItems,
    /// The last filter result, reused until the games or the query change.
    projection: RefCell<Option<CachedProjection>>,
    pub cursor: Option<GameCursor>,
    pub total: i64,
    pub loading: bool,
    pub error: Option<String>,
    pub confirm_delete: Option<i64>,
    pub delete_pending: bool,
    pub delete_error: Option<String>,
    pub focus_after_delete: bool,
    /// Latest-wins token for opening a game; any navigation bumps it.
    pub(crate) load_id: u64,
    pub(crate) operation: Option<HistoryOperation>,
}

impl HistoryState {
    /// The games matching the filter. `search` receives the trimmed query and
    /// the loaded games, and runs only when either changed since the last call.
    /// It must depend on nothing else. The query is compared as text because
    /// the filter's own revision also moves with the caret and selection.
    pub(crate) fn filtered(
        &self,
        search: impl FnOnce(&str, &[GameSummary]) -> Vec<usize>,
    ) -> HistoryProjection {
        let query = self.filter.text.trim();
        let mut cache = self.projection.borrow_mut();
        let same_items = cache
            .as_ref()
            .filter(|cached| cached.items_revision == self.items.revision);
        if let Some(cached) = same_items
            && cached.query == query
        {
            return cached.projection.clone();
        }
        let rows = search(query, &self.items);
        // Another query over the same games often selects the same rows, as
        // while typing a name. Keeping the version keeps the list's row keys.
        let projection = match same_items {
            Some(cached) if *cached.projection.rows == *rows => cached.projection.clone(),
            _ => HistoryProjection {
                rows: rows.into(),
                version: next_revision(),
            },
        };
        *cache = Some(CachedProjection {
            items_revision: self.items.revision,
            query: query.to_owned(),
            projection: projection.clone(),
        });
        projection
    }

    /// Rejects any pending open so a late reply cannot replace the screen.
    pub(crate) fn invalidate_load(&mut self) {
        self.load_id = self
            .load_id
            .checked_add(1)
            .expect("history request ID exhausted");
        self.loading = false;
    }

    /// Records `operation` as the one in flight; `None` while one already is.
    pub(crate) fn begin(&mut self, operation: HistoryOperation) -> Option<HistoryOperation> {
        if self.loading {
            return None;
        }
        self.operation = Some(operation.clone());
        Some(operation)
    }

    /// Outcome of submitting the operation returned by [`Self::begin`].
    pub(crate) fn submitted(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.loading = true;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn next_page(&self) -> Option<HistoryOperation> {
        self.cursor.as_ref().map(|cursor| HistoryOperation::Page {
            created_at: cursor.created_at.clone(),
            id: cursor.id,
        })
    }

    pub(crate) fn apply_page(&mut self, page: GamePage, append: bool) {
        self.loading = false;
        self.error = None;
        self.operation = None;
        self.total = page.total;
        if append {
            for game in page.games {
                if !self.items.iter().any(|existing| existing.id == game.id) {
                    self.items.push(game);
                }
            }
        } else {
            self.items = page.games.into();
        }
        self.cursor = page.next_cursor;
    }

    pub(crate) fn apply_page_error(&mut self, error: String, append: bool) {
        self.loading = false;
        self.error = Some(error);
        if !matches!(
            self.operation,
            Some(HistoryOperation::List | HistoryOperation::Page { .. })
        ) {
            self.operation = if append {
                self.next_page()
            } else {
                Some(HistoryOperation::List)
            };
        }
    }

    /// A failed or missing game while opening `request_id`.
    pub(crate) fn apply_open_error(&mut self, error: String) {
        self.loading = false;
        self.error = Some(error);
    }

    /// Clears the error state once an opened game reached the workspace.
    pub(crate) fn opened(&mut self) {
        self.loading = false;
        self.error = None;
        self.operation = None;
    }

    pub(crate) fn error_context(&self) -> &'static str {
        match self.operation {
            Some(HistoryOperation::List) => "Não foi possível carregar as revisões salvas",
            Some(HistoryOperation::Page { .. }) => "Não foi possível carregar mais partidas",
            Some(HistoryOperation::Open {
                reanalyze: false, ..
            }) => "Não foi possível abrir a partida",
            Some(HistoryOperation::Open {
                reanalyze: true, ..
            }) => "Não foi possível reanalisar a partida",
            None => "Erro no histórico",
        }
    }

    pub(crate) fn request_delete(&mut self, id: i64) {
        if !self.delete_pending {
            self.confirm_delete = Some(id);
            self.delete_error = None;
        }
    }

    pub(crate) fn cancel_delete(&mut self) {
        if !self.delete_pending {
            self.confirm_delete = None;
            self.delete_error = None;
        }
    }

    /// The confirmed game to delete, unless a delete is already running.
    pub(crate) fn delete_target(&self) -> Option<i64> {
        (!self.delete_pending)
            .then_some(self.confirm_delete)
            .flatten()
    }

    pub(crate) fn delete_submitted(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.delete_pending = true;
                self.delete_error = None;
            }
            Err(error) => self.delete_error = Some(error),
        }
    }

    pub(crate) fn apply_deleted(&mut self, id: i64, result: Result<(), String>) {
        self.delete_pending = false;
        match result {
            Ok(()) => {
                self.items.retain(|game| game.id != id);
                self.total = self.total.saturating_sub(1);
                if self.confirm_delete == Some(id) {
                    self.confirm_delete = None;
                    self.focus_after_delete = true;
                }
                self.delete_error = None;
            }
            Err(error) => self.delete_error = Some(error),
        }
    }

    /// The stored history was erased from Settings.
    pub(crate) fn cleared(&mut self) {
        self.items.clear();
        self.cursor = None;
        self.total = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: i64) -> GameSummary {
        GameSummary {
            id,
            white: "White".into(),
            black: "Black".into(),
            result: "1-0".into(),
            plies: 40,
            engine_tier: "custom".into(),
            mode: engineroom_backend::db::mode::Mode::Depth,
            analysis_kind: "manual".into(),
            depth: 20,
            multipv: 2,
            accuracy_white: 80.0,
            accuracy_black: 70.0,
            created_at: format!("2026-11-0{}T00:00:00Z", id + 1),
        }
    }

    /// Projects by exact white player, reporting whether the search ran.
    fn project(history: &HistoryState) -> (HistoryProjection, bool) {
        let mut ran = false;
        let projection = history.filtered(|query, games| {
            ran = true;
            (0..games.len())
                .filter(|&i| query.is_empty() || games[i].white == query)
                .collect()
        });
        (projection, ran)
    }

    fn loaded(ids: &[i64]) -> HistoryState {
        HistoryState {
            items: ids.iter().copied().map(summary).collect(),
            ..HistoryState::default()
        }
    }

    #[test]
    fn projection_is_reused_until_the_games_or_the_query_change() {
        let mut history = loaded(&[1, 2]);
        let (first, ran) = project(&history);
        assert!(ran);
        assert_eq!(*first.rows, [0, 1]);

        // Neither unrelated state nor the caret or outer spaces matter.
        history.loading = true;
        history.request_delete(1);
        let _: &mut rune::TextEdit = &mut history.filter;
        history.filter.replace_text("  ");
        let (again, ran) = project(&history);
        assert!(!ran);
        assert!(Rc::ptr_eq(&first.rows, &again.rows));
        assert_eq!(first.version, again.version);

        // The same rows under another query keep their version.
        history.filter.replace_text("White");
        let (same_rows, ran) = project(&history);
        assert!(ran);
        assert_eq!(same_rows.version, first.version);
        history.filter.replace_text("Nobody");
        let (none, ran) = project(&history);
        assert!(ran && none.rows.is_empty());
        assert_ne!(none.version, first.version);
        history.filter.replace_text("");
        assert_eq!(*project(&history).0.rows, [0, 1]);
    }

    #[test]
    fn every_change_to_the_games_invalidates_the_projection() {
        let mut history = loaded(&[1, 2, 3]);
        history.filter.replace_text("White");
        let mut version = project(&history).0.version;
        let mut expect = |history: &HistoryState, rows: &[usize], change: &str| {
            let (projection, ran) = project(history);
            assert!(ran, "{change} searches again");
            assert_eq!(*projection.rows, *rows, "{change}");
            assert_ne!(projection.version, version, "{change} takes a new version");
            version = projection.version;
        };

        history.items[1].white = "Renamed".into();
        expect(&history, &[0, 2], "rename");
        // The same indices now hold other games.
        history.items.swap(0, 2);
        expect(&history, &[0, 2], "reorder");
        history.apply_deleted(3, Ok(()));
        expect(&history, &[1], "delete");
        let page = |ids: &[i64]| GamePage {
            games: ids.iter().copied().map(summary).collect(),
            total: 3,
            next_cursor: None,
        };
        history.apply_page(page(&[1, 4]), true);
        expect(&history, &[1, 2], "append");
        history.apply_page(page(&[5, 6, 7]), false);
        expect(&history, &[0, 1, 2], "refresh");
        history.apply_page(page(&[8, 9, 5]), false);
        expect(&history, &[0, 1, 2], "refresh of the same length");
        history.cleared();
        expect(&history, &[], "clear");
    }

    #[test]
    fn events_that_leave_the_games_alone_keep_the_projection() {
        let mut history = loaded(&[1, 2]);
        project(&history);
        history.apply_page(
            GamePage {
                games: vec![summary(2)],
                total: 2,
                next_cursor: None,
            },
            true,
        );
        history.apply_page_error("offline".into(), true);
        history.apply_deleted(1, Err("locked".into()));
        assert!(!project(&history).1);
    }

    #[test]
    fn one_operation_at_a_time_and_failures_keep_a_retryable_operation() {
        let mut history = HistoryState::default();
        assert_eq!(
            history.begin(HistoryOperation::List),
            Some(HistoryOperation::List)
        );
        history.submitted(Ok(()));
        assert!(history.loading);
        assert_eq!(history.begin(HistoryOperation::List), None);
        history.apply_page_error("offline".into(), false);
        assert!(!history.loading);
        assert_eq!(history.operation, Some(HistoryOperation::List));

        history.cursor = Some(GameCursor {
            created_at: "2026-11-01".into(),
            id: 9,
        });
        history.operation = Some(HistoryOperation::Open {
            id: 1,
            reanalyze: false,
        });
        history.apply_page_error("offline".into(), true);
        assert_eq!(
            history.operation,
            Some(HistoryOperation::Page {
                created_at: "2026-11-01".into(),
                id: 9
            }),
            "a failed append retries the same page"
        );
        assert_eq!(
            history.error_context(),
            "Não foi possível carregar mais partidas"
        );
    }

    #[test]
    fn invalidating_a_load_bumps_the_token_and_stops_loading() {
        let mut history = HistoryState {
            loading: true,
            ..HistoryState::default()
        };
        let before = history.load_id;
        history.invalidate_load();
        assert_eq!(history.load_id, before + 1);
        assert!(!history.loading);
    }

    #[test]
    fn delete_is_confirmed_once_and_locks_the_dialog_until_settled() {
        let mut history = HistoryState::default();
        history.apply_page(
            GamePage {
                games: vec![summary(1), summary(2)],
                total: 2,
                next_cursor: None,
            },
            false,
        );
        assert_eq!(history.delete_target(), None);
        history.request_delete(1);
        assert_eq!(history.delete_target(), Some(1));
        history.delete_submitted(Ok(()));
        assert_eq!(
            history.delete_target(),
            None,
            "no second submit while pending"
        );
        history.request_delete(2);
        history.cancel_delete();
        assert_eq!(
            history.confirm_delete,
            Some(1),
            "pending delete keeps its dialog"
        );
        history.apply_deleted(1, Ok(()));
        assert_eq!(history.items.iter().map(|g| g.id).collect::<Vec<_>>(), [2]);
        assert_eq!(history.total, 1);
        assert!(history.focus_after_delete);
        assert!(history.confirm_delete.is_none());

        history.request_delete(2);
        history.delete_submitted(Ok(()));
        history.apply_deleted(2, Err("locked".into()));
        assert_eq!(history.items.len(), 1);
        assert_eq!(history.delete_error.as_deref(), Some("locked"));
        history.cleared();
        assert!(history.items.is_empty() && history.cursor.is_none() && history.total == 0);
    }
}
