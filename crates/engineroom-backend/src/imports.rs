//! Native Chess.com imports with bounded HTTP and owner-scoped tasks.
mod chess_com;
/// Concrete client, re-exported for hosts by [`crate::host::adapters`].
/// `pub(in crate::host)` is not expressible here (`host` is not an
/// ancestor); `tests/architecture.rs` confines its use instead.
pub(crate) mod http;
mod tasks;

pub use chess_com::{
    Before, Cursor, ErrorCode, Http, ImportError, Limits, Player, RemoteGame, Result, SearchResult,
    StopReason, Task, search, username,
};
pub use tasks::{Event, EventBody, ImportTasks, SearchRequest};

#[cfg(test)]
mod tests;
