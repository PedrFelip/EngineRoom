//! Native Chess.com imports with bounded HTTP and owner-scoped tasks.
mod chess_com;
/// Concrete client, re-exported for hosts by [`crate::host::adapters`].
pub(crate) mod http;
mod saved;
mod tasks;

pub use chess_com::{
    Before, Cursor, ErrorCode, Http, ImportError, Limits, Player, RemoteGame, Result, SearchResult,
    StopReason, Task, search, username,
};
pub(crate) use saved::SearchFile;
pub use saved::{SAVED_GAMES, SavedSearch, SearchStore};
pub use tasks::{Event, EventBody, ImportTasks, SearchRequest};

#[cfg(test)]
mod tests;
