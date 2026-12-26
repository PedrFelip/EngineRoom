//! Feature states owned by `State`.
//!
//! Each feature keeps its fields and its pure state transitions here, with
//! no bridge, file dialog or engine access. `State` composes them, routes
//! bridge events to them and performs the I/O their transitions request;
//! components only render them and dispatch intents.
pub(crate) mod board;
pub(crate) mod export;
pub(crate) mod history;
pub(crate) mod import;
pub(crate) mod navigation;
pub(crate) mod palette;
pub(crate) mod review;
pub(crate) mod sessions;
pub(crate) mod settings;
pub(crate) mod study;
pub(crate) mod training;
