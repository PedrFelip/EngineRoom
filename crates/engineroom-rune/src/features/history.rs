//! Saved-game history: listing, paging, opening and deleting.
use engineroom_backend::db::games::{GameCursor, GamePage, GameSummary};
use rune::TextEdit;

/// The last history request, kept so a failure can be retried as-is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HistoryOperation {
    List,
    Page { created_at: String, id: i64 },
    Open { id: i64, reanalyze: bool },
}

pub struct HistoryState {
    pub filter: TextEdit,
    pub items: Vec<GameSummary>,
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

impl Default for HistoryState {
    fn default() -> Self {
        Self {
            filter: TextEdit::new(""),
            items: Vec::new(),
            cursor: None,
            total: 0,
            loading: false,
            error: None,
            confirm_delete: None,
            delete_pending: false,
            delete_error: None,
            focus_after_delete: false,
            load_id: 0,
            operation: None,
        }
    }
}

impl HistoryState {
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
            self.items = page.games;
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
            Some(HistoryOperation::List) => "Não foi possível carregar o histórico",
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
