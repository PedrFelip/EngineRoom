//! Persistence contracts shared with hosts: saved-game summaries, pages and
//! cursors, storage statistics and the analysis mode.
//!
//! These are the application types behind the [`Library`] port; the SQLite
//! implementation lives in [`host::adapters`](crate::host::adapters).
//!
//! [`Library`]: crate::runtime::Library
pub use engineroom_application::db::{history, mode};

/// Saved-game summaries, pages and cursors.
pub mod games {
    pub use engineroom_application::db::history::{
        GameCursor, GameFilter, GamePage, GamePreview, GameSummary,
    };
}

/// Storage statistics reported by the history port.
pub mod stats {
    pub use engineroom_application::db::history::StorageStats;
}
