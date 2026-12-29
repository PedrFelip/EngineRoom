//! Native backend of EngineRoom: review domain, actors and host composition.
//!
//! Public modules expose application contracts and the typed runtime API.
//! Infrastructure crates (`engineroom-sqlite`, `engineroom-uci`) and the
//! HTTP client are reachable only through [`host`], the composition root;
//! `tests/architecture.rs` enforces that direction.
pub mod db;
pub mod export;
pub mod host;
pub mod imports;
/// Puzzle domain: positions, score, progress and the store port.
pub use engineroom_application::puzzles;
pub mod review;
/// Case- and accent-insensitive matching, shared with the interface.
pub use engineroom_application::text_search;
pub mod runtime;
pub mod play {
    pub use engineroom_application::play::{AidPosition, MAX_ELO, MIN_ELO, Opponent};
}
