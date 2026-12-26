//! Responsive sizing from the actual shell content area, including sidebar resizing.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    inspector_width: f32,
}
impl Layout {
    pub fn new([width, height]: [f32; 2]) -> Self {
        Self {
            width,
            height,
            inspector_width: 352.0,
        }
    }
    pub fn with_inspector_width(mut self, width: f32) -> Self {
        self.inspector_width = width;
        self
    }
    pub fn padding(self) -> f32 {
        if self.width < 620.0 {
            16.0
        } else if self.width < 1000.0 {
            24.0
        } else {
            40.0
        }
    }
    pub fn stacked_review(self) -> bool {
        self.width < self.inspector_width() + 320.0 + 94.0
    }
    pub fn compact_height(self) -> bool {
        self.height < 640.0
    }
    pub fn inspector_width(self) -> f32 {
        self.inspector_width
    }
    fn board_for(self, lateral: bool, toolbar: bool) -> f32 {
        // Player rows, the position evaluation strip, coordinates, playback, gaps, and padding.
        let workspace = if self.compact_height() { 154.0 } else { 184.0 };
        self.board_with(lateral, toolbar, workspace)
    }
    fn board_with(self, lateral: bool, toolbar: bool, workspace: f32) -> f32 {
        let width = self.width
            - 84.0
            - if lateral {
                self.inspector_width() + 10.0
            } else {
                0.0
            };
        let chrome = engineroom_ui::BAR_HEIGHT + if toolbar { 36.0 } else { 0.0 };
        (width
            .min(self.height - chrome - workspace)
            .clamp(240.0, 800.0)
            / 8.0)
            .floor()
            * 8.0
    }
    /// The review board, between its two player rows. Without the docked panel
    /// the verdict and the move navigation also sit under it; `tabs` counts the
    /// stacked layout's tab row.
    pub fn review_board_size(self, docked: bool, tabs: bool) -> f32 {
        let players = if self.compact_height() { 76.0 } else { 88.0 };
        self.board_with(docked, tabs, players + if docked { 0.0 } else { 76.0 })
    }
    /// The board of a match, whose actions take the verdict's place.
    pub fn play_board_size(self, docked: bool, tabs: bool) -> f32 {
        let players = if self.compact_height() { 76.0 } else { 88.0 };
        self.board_with(docked, tabs, players + if docked { 0.0 } else { 96.0 })
    }
    pub fn focus_board_size(self) -> f32 {
        self.board_for(false, true)
    }
    pub fn board_size(self) -> f32 {
        self.board_for(!self.stacked_review(), self.stacked_review())
    }
}
