//! Chess pieces drawn in the language of the app icons.
//!
//! White follows the Outline variant and black the Solid one: both cover the
//! same silhouette, so a piece keeps its size on light and dark squares. Every
//! piece shares one stroke, round caps and joins, and the same base.
use rune::Icon;

/// The two stacked layers of each side of a piece.
pub struct Piece {
    /// Light fill of a white piece.
    pub body: Icon,
    /// Dark outline and details over `body`.
    pub lines: Icon,
    /// Dark silhouette of a black piece, as large as the outlined one. Also
    /// stands for the piece in a button.
    pub solid: Icon,
    /// Light details over `solid`.
    pub inlay: Icon,
}

macro_rules! stroke {
    ($($path:expr),+) => {
        concat!(
            "<path d=\"", $($path),+, "\" fill=\"none\" stroke=\"currentColor\" ",
            "stroke-width=\"2.4\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>"
        )
    };
}

/// The base from its top right corner to its top left one.
macro_rules! base {
    () => {
        "H32.5Q35 34 35 36.5V37.5Q35 40 32.5 40H12.5Q10 40 10 37.5V36.5Q10 34 12.5 34"
    };
}

/// `$start` runs down the right side to the base and `$end` back up the left.
/// `$lines` may cross the outline, while `$inlay` stays inside the silhouette.
macro_rules! piece {
    ($piece:ident, $name:literal, $start:literal, $end:literal, $lines:literal, $inlay:literal) => {
        pub static $piece: Piece = Piece {
            body: Icon {
                name: concat!($name, "-body"),
                view: 45.0,
                body: concat!(
                    "<path d=\"",
                    $start,
                    base!(),
                    $end,
                    "\" fill=\"currentColor\"/>"
                ),
            },
            lines: Icon {
                name: concat!($name, "-lines"),
                view: 45.0,
                body: stroke!($start, base!(), $end, $lines, "M13.5 34H31.5"),
            },
            solid: Icon {
                name: concat!($name, "-solid"),
                view: 45.0,
                body: concat!(
                    "<path d=\"",
                    $start,
                    base!(),
                    $end,
                    "\" fill=\"currentColor\"/>",
                    stroke!($start, base!(), $end, $lines)
                ),
            },
            inlay: Icon {
                name: concat!($name, "-inlay"),
                view: 45.0,
                body: stroke!($inlay, "M14.5 34H30.5"),
            },
        };
    };
}

piece!(
    KING,
    "king",
    "M20.5 15V9.9H16.5V6H20.5V3H24.5V6H28.5V9.9H24.5V15C31 14 34.5 16.3 34 20C33.5 23 30.5 25 30 28.5Q30 31.5 31.5 34",
    "H13.5Q15 31.5 15 28.5C14.5 25 11.5 23 11 20C10.5 16.3 14 14 20.5 15Z",
    "M15 28.5H30",
    "M18.2 28.5H26.8"
);

piece!(
    QUEEN,
    "queen",
    "M10 14.5L16 18.8L22.5 10.5L29 18.8L35 14.5L30 28.5Q30 31.5 31.5 34",
    "H13.5Q15 31.5 15 28.5ZM12 11.2A2.4 2.4 0 1 1 7.2 11.2A2.4 2.4 0 1 1 12 11.2ZM24.9 6.9A2.4 2.4 0 1 1 20.1 6.9A2.4 2.4 0 1 1 24.9 6.9ZM37.8 11.2A2.4 2.4 0 1 1 33 11.2A2.4 2.4 0 1 1 37.8 11.2Z",
    "M15 28.5H30",
    "M18.2 28.5H26.8"
);

piece!(
    ROOK,
    "rook",
    "M11.8 8H14.2Q15.2 8 15.2 9V12.5H20.2V9Q20.2 8 21.2 8H23.8Q24.8 8 24.8 9V12.5H29.8V9Q29.8 8 30.8 8H33.2Q34.2 8 34.2 9V16Q34.2 17.5 33.1 18.4L29 21V28.5Q29.5 31.5 31.5 34",
    "H13.5Q15.5 31.5 16 28.5V21L11.9 18.4Q10.8 17.5 10.8 16V9Q10.8 8 11.8 8Z",
    "M16 21H29",
    "M18.7 21H26.3"
);

piece!(
    BISHOP,
    "bishop",
    "M20.6 10.2A2.7 2.7 0 1 1 24.4 10.2C28.5 13 31 16.5 31 20.5C31 24 29 26.5 27 28.5Q28 31.5 31.5 34",
    "H13.5Q17 31.5 18 28.5C16 26.5 14 24 14 20.5C14 16.5 16.5 13 20.6 10.2Z",
    "M15.5 28.5H29.5M22.5 20.5L26.5 16.5",
    "M20 28.5H25M22.5 20.5L26.5 16.5"
);

piece!(
    KNIGHT,
    "knight",
    "M13.5 34C13.5 28 20.5 26.5 21 21.5L16.8 23.8Q14.5 25 12.8 23L11.2 21Q10 19.4 11.2 17.6L16.5 10.5L17 6.8Q17.2 5.6 18.3 6.2L22.5 8.8C30.5 10 34.5 18 31.5 34",
    "Z",
    "M18.6 14.6H18.7M25.5 14.5C28 18 28.3 23 27.3 28",
    "M18.6 14.6H18.7M25.5 14.5C28 18 28.3 23 27.3 28"
);

piece!(
    PAWN,
    "pawn",
    "M18.6 18.5A6 6 0 1 1 26.4 18.5C26.6 24.5 28 30 31.5 34",
    "H13.5C17 30 18.4 24.5 18.6 18.5Z",
    "M16 20H29",
    "M20.2 20H24.8"
);
