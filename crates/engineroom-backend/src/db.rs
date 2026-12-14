//! Persistence contracts shared with hosts: saved-game summaries, pages and
//! cursors, storage statistics and the analysis mode.
//!
//! These are the application types behind the [`Library`] port, which is
//! itself exported by [`runtime`](crate::runtime); the SQLite implementation
//! lives in [`host::adapters`](crate::host::adapters).
//!
//! [`Library`]: crate::runtime::Library
pub use engineroom_application::db::mode;

/// Saved-game summaries, pages and cursors.
pub mod games {
    pub use engineroom_application::db::history::{GameCursor, GamePage, GameSummary};
}

/// Storage statistics reported by the history port.
pub mod stats {
    pub use engineroom_application::db::history::StorageStats;
}
