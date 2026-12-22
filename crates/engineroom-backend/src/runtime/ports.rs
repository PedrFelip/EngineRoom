//! Ports injected into the backend runtime by the hosting application.
//!
//! The backend owns scheduling, cancellation and shutdown, but it does not
//! own the desktop's file system or database layout: hosts provide a
//! [`FileReader`] and, when history is available, an application
//! [`Library`] (game history plus storage maintenance). Keeping those as
//! ports isolates the history/file queues from the session actor, so a
//! slow history query or file read never blocks opening or closing a
//! review session.
use crate::review::engine::Task;
use std::{path::Path, sync::Arc};

/// Saved-games and storage port defined by the application layer and
/// implemented by the SQLite adapter.
pub use engineroom_application::db::history::Library;

/// Puzzle library and progress port, implemented by the host.
pub use engineroom_application::puzzles::PuzzleStore;

/// Callback invoked after events are queued, so hosts can poll their
/// drain methods (for example, a UI waker).
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Reads text files (PGN imports) off the async workers.
pub trait FileReader: Send + Sync {
    /// Reads `path` as UTF-8 text.
    ///
    /// # Errors
    /// Returns a host-presentable message when the file cannot be read.
    fn read_to_string<'a>(&'a self, path: &'a Path) -> Task<'a, Result<String, String>>;
}

/// Default [`FileReader`] backed by blocking local file reads.
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalFileReader;

impl FileReader for LocalFileReader {
    fn read_to_string<'a>(&'a self, path: &'a Path) -> Task<'a, Result<String, String>> {
        let path = path.to_path_buf();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                std::fs::read_to_string(&path)
                    .map_err(|e| format!("Não foi possível ler o arquivo: {e}"))
            })
            .await
            .unwrap_or_else(|e| Err(format!("Falha ao ler arquivo: {e}")))
        })
    }
}
