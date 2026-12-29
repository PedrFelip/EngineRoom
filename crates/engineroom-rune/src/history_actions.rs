//! History intents: list, page, open, retry and delete saved games.
//!
//! State transitions live on `features::history`; these intents submit the
//! bridge requests and hand opened games to the review workspace.
use super::{HistoryOperation, State};
use crate::bridge::{GameList, ListScope, Query};
use engineroom_backend::db::games::GameCursor;

/// Seconds since 1970, UTC.
pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

impl State {
    pub(crate) fn invalidate_history_load(&mut self) {
        self.history.invalidate_load();
    }
    fn run_history_operation(&mut self, operation: HistoryOperation) {
        let Some(operation) = self.history.begin(operation) else {
            return;
        };
        let list = |cursor, history: &crate::features::history::HistoryState| {
            Query::ListGames(GameList {
                scope: ListScope::History,
                request_id: history.list_id,
                cursor,
                filter: history.listed().filter(unix_now()),
            })
        };
        let query = match operation {
            HistoryOperation::List => list(None, &self.history),
            HistoryOperation::Page { created_at, id } => {
                list(Some(GameCursor { created_at, id }), &self.history)
            }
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
    /// Lists again once the person changed what they look for.
    pub(crate) fn sync_history(&mut self) {
        if self.page == super::Page::History
            && self.bridge.is_some()
            && self.history.needs_listing()
        {
            self.refresh_history();
        }
    }
    /// Reads the newest reviews, whatever the history page filters.
    pub(crate) fn refresh_recent(&mut self) {
        let Some(bridge) = &self.bridge else {
            return;
        };
        let request_id = self.history.begin_recent();
        let result = bridge.query(Query::ListGames(GameList {
            scope: ListScope::Recent,
            request_id,
            ..GameList::default()
        }));
        if let Err(error) = result {
            self.history.recent_error = Some(error.to_string());
        }
    }
    /// Reads the cards of the reviews that just arrived.
    pub(crate) fn read_thumbs(&mut self) {
        let missing = self.history.missing_thumbs();
        if !missing.is_empty()
            && let Some(bridge) = &self.bridge
        {
            // Without them the cards only lack their boards.
            let _ = bridge.query(Query::GamePreviews(missing));
        }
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
        self.history.menu = None;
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
        self.workspace.draft = super::ReviewData::draft(game, flipped);
        self.bridge_error = None;
        self.register_review(*config);
        self.open_active_session(request);
        self.navigate(super::Page::Review);
    }
}
