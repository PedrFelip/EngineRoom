//! Primer Octicons; MIT license in assets/OCTICONS-LICENSE.txt.
use rune::Icon;

/// Icon sizes in points, by function.
///
/// `rune-kit` derives glyph sizes inside `Button` and `IconButton` from their
/// `ControlSize` (12–18 pt). Use these constants only for the few explicit
/// `rune::icon` calls, so inline and compact surfaces do not drift upward with
/// navigation and action glyphs.
pub mod size {
    /// Leading glyphs in navigation rows and the collapsed rail.
    pub const NAVIGATION: f32 = 16.0;
    /// Glyphs inside push buttons and square icon buttons.
    pub const ACTION: f32 = 16.0;
    /// Glyphs in board playback and other toolbars.
    pub const TOOLBAR: f32 = 16.0;
    /// Glyphs beside headings, in headers and in compact indicators.
    pub const INLINE: f32 = 14.0;
}

pub static PLUS: Icon = Icon {
    name: "plus",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/plus-16.svg"),
        "</g>"
    ),
};
pub static SEARCH: Icon = Icon {
    name: "search",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/search-16.svg"),
        "</g>"
    ),
};
pub static HOME: Icon = Icon {
    name: "home",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/home-16.svg"),
        "</g>"
    ),
};
pub static HISTORY: Icon = Icon {
    name: "history",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/history-16.svg"),
        "</g>"
    ),
};
pub static GEAR: Icon = Icon {
    name: "gear",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/gear-16.svg"),
        "</g>"
    ),
};
pub static CLOSE: Icon = Icon {
    name: "x",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/x-16.svg"),
        "</g>"
    ),
};
pub static SESSION: Icon = Icon {
    name: "book",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/book-16.svg"),
        "</g>"
    ),
};
/// Original EngineRoom glyph: a robot head with a hollow pawn in front (live games).
pub static GAME: Icon = Icon {
    name: "robot-pawn",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/play-game-16.svg"),
        "</g>"
    ),
};
/// Original EngineRoom glyph: a lens over a move path (post-game analysis).
pub static REVIEW: Icon = Icon {
    name: "review-lens",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/review-lens-16.svg"),
        "</g>"
    ),
};
pub static TRASH: Icon = Icon {
    name: "trash",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/trash-16.svg"),
        "</g>"
    ),
};
pub static STAR: Icon = Icon {
    name: "star-fill",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/star-fill-16.svg"),
        "</g>"
    ),
};
pub static PAUSE: Icon = Icon {
    name: "pause",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/pause-16.svg"),
        "</g>"
    ),
};
pub static RETURN: Icon = Icon {
    name: "reply",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/reply-16.svg"),
        "</g>"
    ),
};
pub static PLAY: Icon = Icon {
    name: "triangle-right",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/triangle-right-16.svg"),
        "</g>"
    ),
};
pub static CHECK: Icon = Icon {
    name: "check",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/check-16.svg"),
        "</g>"
    ),
};
pub static LEFT: Icon = Icon {
    name: "chevron-left",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/chevron-left-16.svg"),
        "</g>"
    ),
};
pub static RIGHT: Icon = Icon {
    name: "chevron-right",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/chevron-right-16.svg"),
        "</g>"
    ),
};
pub static SIDEBAR_COLLAPSE: Icon = Icon {
    name: "sidebar-collapse",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/sidebar-collapse-16.svg"),
        "</g>"
    ),
};
pub static SIDEBAR_EXPAND: Icon = Icon {
    name: "sidebar-expand",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/sidebar-expand-16.svg"),
        "</g>"
    ),
};
pub static MORE: Icon = Icon {
    name: "kebab-horizontal",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../assets/kebab-horizontal-16.svg"),
        "</g>"
    ),
};
