//! Deferred native initialization, separate from the first rendered frame.
use crate::{
    bridge::Bridge,
    play::Side,
    session_store::{Delta, Store},
    state::{ImportSource, Page, Profile, SettingsSection},
};
use std::sync::mpsc;

#[derive(Default)]
pub(crate) struct Startup {
    pub wake: Option<rune::Waker>,
    pub store: Option<Store>,
    pub loaded: bool,
    pub backend: Option<mpsc::Receiver<Result<Bridge, String>>>,
    pub backend_started: bool,
    pub error: Option<String>,
    pub last_checkpoint: f64,
    pub submitted: Option<WorkspaceStamp>,
    pub checkpoint_in_flight: bool,
    pub unsent_checkpoint: Option<Box<Delta>>,
    pub writable: bool,
    pub ready_reported: bool,
    pub avatar_key: Option<String>,
}
impl Startup {
    pub fn enabled(&self) -> bool {
        self.wake.is_some()
    }
}

/// A fixed-size snapshot of the globals. Editor revisions make comparison
/// independent of text length. Records are captured only when this changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct GlobalStamp {
    pub active_review: Option<u64>,
    pub active_play: Option<u64>,
    pub last_session: Option<crate::session_style::SessionKey>,
    pub page: Page,
    pub previous_page: Page,
    pub section: SettingsSection,
    pub import_source: ImportSource,
    pub review: (Profile, usize, bool),
    pub sidebar: (bool, u32),
    pub inspector: (bool, u32),
    pub draft_revisions: [u64; 3],
    pub chess_speed: usize,
    pub presentation_revision: u64,
    pub play: (u32, Side),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct WorkspaceStamp {
    pub globals: GlobalStamp,
    pub pgn_revision: u64,
}
