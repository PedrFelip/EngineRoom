//! Actors of the backend runtime, one per bounded mailbox.
//!
//! Each actor owns its intent type (how queued work merges, which intents
//! are urgent and which follow earlier ones) and the loop that drains its
//! mailbox. They share only the runtime's `Inner` (outbox, registrations,
//! task registries) and never call each other, so a slow queue cannot
//! delay another one. `Backend::new` spawns them and the shutdown
//! coordinator awaits them in the order documented on [`Backend`].
//!
//! [`Backend`]: super::Backend

pub(super) mod exports;
pub(super) mod files;
pub(super) mod history;
pub(super) mod imports;
pub(super) mod puzzles;
pub(super) mod sessions;
