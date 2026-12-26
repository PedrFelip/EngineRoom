//! Review page view state that belongs to the page, not to a review.

/// Playback clock and review-page toggles. Per-review state (board, ply,
/// variations, results) lives in each `WorkspaceReview` instead.
pub struct ReviewUi {
    pub(crate) move_index: crate::components::review::MoveIndexCache,
    /// Automatic variation playback is running.
    pub playing: bool,
    pub clock: f64,
    pub next_step: f64,
    /// The analysis settings popover is open.
    pub settings_open: bool,
    /// The export dialog is open.
    pub export_open: bool,
    pub select_open: bool,
    /// The "…" menu of the bar.
    pub menu_open: bool,
    /// Mainline ply whose better move is on the board; leaving that line
    /// returns to it instead of to the position before it.
    pub return_ply: Option<usize>,
    /// Drop focus once after entering Review so the opening control's
    /// successor (a sidebar grip) cannot swallow review shortcuts.
    pub blur_focus_after_enter: bool,
}

impl Default for ReviewUi {
    fn default() -> Self {
        Self {
            move_index: Default::default(),
            playing: false,
            clock: 0.0,
            next_step: 0.0,
            settings_open: false,
            export_open: false,
            select_open: false,
            menu_open: false,
            return_ply: None,
            blur_focus_after_enter: false,
        }
    }
}

impl ReviewUi {
    /// A dialog of the page owns the keyboard.
    pub(crate) fn dialog_open(&self) -> bool {
        self.settings_open || self.export_open || self.menu_open
    }
    /// Closes transient review overlays and stops playback on page change.
    pub(crate) fn leave(&mut self) {
        self.playing = false;
        self.settings_open = false;
        self.export_open = false;
        self.select_open = false;
        self.menu_open = false;
    }
}
