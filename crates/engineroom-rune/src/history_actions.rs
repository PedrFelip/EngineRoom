//! History intents: list, page, open, retry and delete saved games.
//!
//! State transitions live on `features::history`; these intents submit the
//! bridge requests and hand opened games to the review workspace.
use super::{HistoryOperation, State};

impl State {
    pub(crate) fn invalidate_history_load(&mut self) {
        self.history.invalidate_load();
    }
    fn run_history_operation(&mut self, operation: HistoryOperation) {
        let Some(operation) = self.history.begin(operation) else {
            return;
        };
        use crate::bridge::Query;
        let query = match operation {
            HistoryOperation::List => Query::ListGames { cursor: None },
            HistoryOperation::Page { created_at, id } => Query::ListGames {
                cursor: Some(engineroom_backend::db::games::GameCursor { created_at, id }),
            },
            HistoryOperation::Open { id, reanalyze } => Query::LoadGame {
                id,
                reanalyze,
                request_id: self.history.load_id,
            },
        };
        let Some(bridge) = &self.bridge else {
            self.history.error = None;
            return;
        };
        let result = bridge.query(query).map_err(|error| error.to_string());
        self.history.submitted(result);
    }
    pub fn refresh_history(&mut self) {
        self.run_history_operation(HistoryOperation::List);
    }
    pub fn next_history(&mut self) {
        if let Some(operation) = self.history.next_page() {
            self.run_history_operation(operation);
        }
    }
    pub fn retry_history(&mut self) {
        if let Some(operation) = self.history.operation.clone() {
            if matches!(operation, HistoryOperation::Open { .. }) {
                self.invalidate_history_load();
            }
            self.run_history_operation(operation);
        }
    }
    pub fn history_open(&mut self, id: i64, reanalyze: bool) {
        self.invalidate_history_load();
        self.run_history_operation(HistoryOperation::Open { id, reanalyze });
    }
    pub fn request_history_delete(&mut self, id: i64) {
        self.history.request_delete(id);
    }
    pub fn cancel_history_delete(&mut self) {
        self.history.cancel_delete();
    }
    pub fn confirm_history_delete(&mut self) {
        let Some(id) = self.history.delete_target() else {
            return;
        };
        let result = self
            .bridge
            .as_ref()
            .ok_or_else(|| "Histórico indisponível".to_string())
            .and_then(|bridge| {
                bridge
                    .send(crate::bridge::Command::DeleteGame(id))
                    .map_err(|error| error.to_string())
            });
        self.history.delete_submitted(result);
    }
    /// A game loaded from history. Only the latest open request may land:
    /// navigation and newer opens invalidate `load_id`.
    pub(crate) fn apply_history_load(
        &mut self,
        request_id: u64,
        result: Result<Option<Box<engineroom_backend::review::types::ReviewConfig>>, String>,
        reanalyze: bool,
    ) {
        if request_id != self.history.load_id {
            return;
        }
        let mut config = match result {
            Ok(Some(config)) => config,
            Ok(None) => {
                return self
                    .history
                    .apply_open_error("Partida não encontrada.".into());
            }
            Err(error) => return self.history.apply_open_error(error),
        };
        let mut game = match crate::game::parse(&config.pgn) {
            Ok(game) => game,
            Err(error) => return self.history.apply_open_error(error),
        };
        self.history.opened();
        let key = crate::avatar::game_key(&config.pgn);
        if let Some(avatars) = &mut self.avatars {
            for side in 0..2 {
                avatars.request(&key, side, None);
            }
        }
        game.avatar_key = Some(key);
        // The seed belongs to the engine request. The entry keeps only the
        // settings and receives its result via events.
        let seed = config.initial_result.take();
        let mut request = (*config).clone();
        if !reanalyze {
            request.initial_result = seed;
        }
        let flipped = self.flipped();
        self.clear_active_review();
        self.workspace.draft = super::ReviewData {
            game,
            flipped,
            ..Default::default()
        };
        self.bridge_error = None;
        self.register_review(*config);
        self.open_active_session(request);
        self.navigate(super::Page::Review);
    }
}
