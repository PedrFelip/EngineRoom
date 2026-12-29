//! Composition of the native backend for desktop hosts.

pub mod adapters;
pub mod options;
mod puzzles;
pub mod resources;

use std::{fmt, path::PathBuf, sync::Arc};

use crate::{
    review::{
        repository::{BypassCacheRepository, CacheMode, Repository},
        session::SchedulerMode,
    },
    runtime::{Backend, Config, Library, Wake},
};
use adapters::{
    ChessComHttp, NativeEngineFactory, SqliteRepository, lichess_download, puzzle_store,
};

/// Configuration for the native host.
#[derive(Debug, Clone)]
pub struct HostOptions {
    pub data_dir: PathBuf,
    pub engine: PathBuf,
    pub scheduler: SchedulerMode,
    pub cache: CacheMode,
    pub engine_slots: usize,
}

/// Failures while preparing the native host.
#[derive(Debug)]
pub enum HostError {
    DataDir { path: PathBuf, message: String },
    Http(String),
    Runtime(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DataDir { path, message } => {
                write!(f, "Não foi possível criar {}: {message}", path.display())
            }
            Self::Http(message) | Self::Runtime(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for HostError {}

/// Creates the backend without requiring the engine executable to exist yet.
///
/// # Errors
/// Returns an error if the data directory, HTTP client, or runtime cannot be created.
pub fn compose(options: HostOptions, wake: Wake) -> Result<Backend, HostError> {
    std::fs::create_dir_all(&options.data_dir).map_err(|error| HostError::DataDir {
        path: options.data_dir.clone(),
        message: error.to_string(),
    })?;
    let sqlite = Arc::new(SqliteRepository::new(
        options.data_dir.join("engineroom.db"),
    ));
    let history: Arc<dyn Library> = sqlite.clone();
    let repository: Arc<dyn Repository> = match options.cache {
        CacheMode::Enabled => sqlite,
        CacheMode::Bypass => Arc::new(BypassCacheRepository::new(sqlite)),
    };
    let factory = Arc::new(NativeEngineFactory::with_concurrency(
        options.engine,
        options.engine_slots,
    ));
    let http = Arc::new(ChessComHttp::new().map_err(|error| HostError::Http(error.to_string()))?);
    let mut config = Config::new(factory, repository, wake, http);
    config.scheduler = options.scheduler;
    config.resources = resources::detect_resources();
    config.history = Some(history);
    config.searches = Some(Arc::new(crate::imports::SearchFile(
        options.data_dir.join("chesscom-search.json"),
    )));
    config.puzzles = Some(Arc::new(puzzles::PuzzleFiles::new(options.data_dir)));
    config.engine_slots = options.engine_slots;
    Backend::new(config).map_err(HostError::Runtime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{BackendEvent, DataEvent, Query};
    use std::time::Duration;

    #[test]
    fn missing_engine_does_not_prevent_storage_queries() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let backend = compose(
            HostOptions {
                data_dir: dir.path().join("data"),
                engine: dir.path().join("missing-engine"),
                scheduler: SchedulerMode::default(),
                cache: CacheMode::default(),
                engine_slots: 1,
            },
            Arc::new(|| {}),
        )
        .expect("host composition must not require an engine");
        backend.query(Query::StorageStats).expect("storage query");
        for _ in 0..200 {
            for event in backend.drain() {
                if let BackendEvent::Data(DataEvent::Storage(result)) = event {
                    result.expect("storage stats");
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("storage query did not complete");
    }
}
