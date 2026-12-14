//! Concrete infrastructure adapters, exposed only to composition roots.
//!
//! Production code in the rest of the backend (`runtime`, `review`,
//! `imports`, `export`) depends on application ports — [`EngineFactory`],
//! [`Repository`], [`Library`], [`Http`] — and does not name these types;
//! only `imports::http` defines the HTTP client, and tests may build them. Hosts that build a
//! backend by hand (desktop composition, real-engine tests, examples) take
//! the SQLite repository, the Stockfish process factory and the Chess.com
//! HTTP client from here; [`compose`](super::compose) does it for the
//! desktop.
//!
//! [`EngineFactory`]: crate::review::engine::EngineFactory
//! [`Repository`]: crate::review::repository::Repository
//! [`Library`]: crate::runtime::Library
//! [`Http`]: crate::imports::Http

pub use crate::imports::http::ChessComHttp;
pub use engineroom_sqlite::review::repository::SqliteRepository;
pub use engineroom_uci::native_engine::NativeEngineFactory;

/// SQLite storage used by [`SqliteRepository`]: opening/migrating a
/// database file, importing a legacy installation and direct access to the
/// saved-games table for fixtures.
pub mod sqlite {
    pub use engineroom_sqlite::db::{
        games::{NewGame, Store},
        import_legacy, open_file,
    };
}
