//! Test-only conveniences over the typed bridge API.
//!
//! Bridge tests predate the single [`Bridge::drain`]: they submit work per
//! operation and drain one category at a time. These helpers keep them
//! readable by routing through [`Bridge::send`]/[`Bridge::query`] and
//! buffering the categories a test has not asked for yet.
use super::*;
use engineroom_backend::review::types::Envelope;

type Result<T = ()> = std::result::Result<T, String>;

fn message(error: BackendError) -> String {
    error.to_string()
}

impl Bridge {
    fn take(&self, mut keep: impl FnMut(&BackendEvent) -> bool) -> Vec<BackendEvent> {
        let mut backlog = self.backlog.lock().expect("bridge test backlog");
        backlog.extend(self.core.drain());
        let (taken, rest) = std::mem::take(&mut *backlog)
            .into_iter()
            .partition(&mut keep);
        *backlog = rest;
        taken
    }

    pub fn open(&self, id: &str, config: ReviewConfig) -> Result {
        self.send(Command::OpenReview {
            id: id.into(),
            config,
        })
        .map_err(message)
    }

    pub fn analyze(
        &self,
        id: &str,
        request_id: u64,
        request: LiveRequest,
        settings: LiveSettings,
    ) -> Result {
        self.send(Command::AnalyzePosition {
            id: id.into(),
            request_id,
            request,
            settings,
        })
        .map_err(message)
    }

    pub fn cancel_live(&self, id: String, request_id: u64) {
        let _ = self.send(Command::CancelLive { id, request_id });
    }

    pub fn close(&self, id: String) {
        let _ = self.send(Command::CloseReview { id });
    }

    pub fn search_chesscom(&self, request: imports::SearchRequest) -> Result {
        self.send(Command::SearchChessCom(request)).map_err(message)
    }

    pub fn cancel_chesscom(&self, request_id: String) {
        let _ = self.send(Command::CancelChessCom { request_id });
    }

    pub fn list_games(&self, cursor: Option<engineroom_backend::db::games::GameCursor>) -> Result {
        self.query(Query::ListGames { cursor }).map_err(message)
    }

    pub fn storage_stats(&self) -> Result {
        self.query(Query::StorageStats).map_err(message)
    }

    pub fn clear_cache(&self) -> Result {
        self.send(Command::ClearCache).map_err(message)
    }

    pub fn clear_history(&self) -> Result {
        self.send(Command::ClearHistory).map_err(message)
    }

    pub fn delete_game(&self, id: i64) -> Result {
        self.send(Command::DeleteGame(id)).map_err(message)
    }

    pub fn read_file(&self, path: PathBuf) -> Result {
        self.send(Command::ReadFile(path)).map_err(message)
    }

    pub fn start_probe(&self) {
        let _ = self.send(Command::StartProbe);
    }

    pub fn cancel_play(&self, request: u64) {
        let _ = self.send(Command::CancelPlay(request));
    }

    pub fn drain_reviews(&self) -> Vec<Envelope> {
        self.take(|event| matches!(event, BackendEvent::Review(_)))
            .into_iter()
            .filter_map(|event| match event {
                BackendEvent::Review(envelope) => Some(envelope),
                _ => None,
            })
            .collect()
    }

    pub fn drain_lifecycle(&self) -> Vec<BridgeLifecycle> {
        self.take(|event| matches!(event, BackendEvent::Lifecycle(_)))
            .into_iter()
            .filter_map(|event| match event {
                BackendEvent::Lifecycle(event) => Some(event),
                _ => None,
            })
            .collect()
    }

    pub fn drain_files(&self) -> Vec<Result<String>> {
        self.take(|event| matches!(event, BackendEvent::File(_)))
            .into_iter()
            .filter_map(|event| match event {
                BackendEvent::File(result) => Some(result.map_err(message)),
                _ => None,
            })
            .collect()
    }

    pub fn drain_data(&self) -> Vec<DataEvent> {
        self.take(|event| matches!(event, BackendEvent::Data(_)))
            .into_iter()
            .filter_map(|event| match event {
                BackendEvent::Data(event) => Some(event),
                _ => None,
            })
            .collect()
    }

    pub fn drain_imports(&self) -> Vec<imports::Event> {
        self.take(|event| matches!(event, BackendEvent::Import(_)))
            .into_iter()
            .filter_map(|event| match event {
                BackendEvent::Import(event) => Some(event),
                _ => None,
            })
            .collect()
    }
}
