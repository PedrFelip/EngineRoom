//! Board presentation shared by reviews, matches and the idle Play board.
//!
//! These fields only say how a board is shown (orientation, the selected
//! square, a pending promotion and the compact move list). They are kept
//! apart from the game data they present, so Review and Play run the same
//! transitions on them and persistence can tell a view-only change from a
//! data change.

/// How one board is presented. Each review, each match and the idle Play
/// board own one; nothing is mirrored into `State`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BoardView {
    pub flipped: bool,
    pub selected_square: Option<usize>,
    /// Origin and target squares of a promotion awaiting a piece choice.
    pub promotion: Option<(usize, usize)>,
    pub compact_panel: bool,
}

/// A piece held by the pointer. It is never saved and only lives as long as
/// the gesture, so it stays out of [`BoardView`].
#[derive(Clone, Debug)]
pub(crate) struct BoardDrag {
    /// Square the piece left, and still belongs to until a legal drop.
    pub from: usize,
    /// Pointer position in squares from the top-left corner of the board.
    pub point: [f32; 2],
    /// What the piece was picked up from. Another position or orientation
    /// under the pointer ends the gesture without a move.
    pub position: shakmaty::Chess,
    pub flipped: bool,
}

impl BoardDrag {
    /// Square under the pointer, if it is still over the board.
    pub fn over(&self) -> Option<usize> {
        let [file, rank] = self.point.map(f32::floor);
        if !(0.0..8.0).contains(&file) || !(0.0..8.0).contains(&rank) {
            return None;
        }
        let display = rank as usize * 8 + file as usize;
        Some(if self.flipped { 63 - display } else { display })
    }
}

/// Fields of a [`BoardView`] that a session kind writes to disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Persisted {
    /// Reviews save orientation, selection, promotion and the compact list.
    Everything,
    /// Matches save orientation and promotion only.
    OrientationAndPromotion,
    /// The idle board and the unregistered draft are never saved.
    Nothing,
}

impl Persisted {
    /// The saved part of `view`, with every unsaved field reset.
    fn saved(self, view: &BoardView) -> Option<BoardView> {
        match self {
            Self::Everything => Some(*view),
            Self::OrientationAndPromotion => Some(BoardView {
                flipped: view.flipped,
                promotion: view.promotion,
                ..BoardView::default()
            }),
            Self::Nothing => None,
        }
    }
}

/// One explicit presentation transition. Components dispatch these instead
/// of writing fields through mutable accessors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BoardIntent {
    Flip,
    Select(Option<usize>),
    /// A promotion move awaits its piece; the selection is consumed.
    AwaitPromotion {
        from: usize,
        to: usize,
    },
    CancelPromotion,
    /// Navigation moved the board: transient input is discarded.
    ClearInput,
    SetCompact(bool),
    /// The session became visible: selection and compact list reset.
    EnterView,
}

impl BoardView {
    /// Applies `intent` and reports whether a field that `persisted`
    /// writes to disk changed, so the owning entry is marked dirty only
    /// when a checkpoint would actually differ.
    pub(crate) fn apply(&mut self, intent: BoardIntent, persisted: Persisted) -> bool {
        let before = persisted.saved(self);
        match intent {
            BoardIntent::Flip => self.flipped = !self.flipped,
            BoardIntent::Select(square) => self.selected_square = square,
            BoardIntent::AwaitPromotion { from, to } => {
                self.promotion = Some((from, to));
                self.selected_square = None;
            }
            BoardIntent::CancelPromotion => self.promotion = None,
            BoardIntent::ClearInput => {
                self.selected_square = None;
                self.promotion = None;
            }
            BoardIntent::SetCompact(compact) => self.compact_panel = compact,
            BoardIntent::EnterView => {
                self.selected_square = None;
                self.compact_panel = false;
            }
        }
        before != persisted.saved(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitions_report_only_changes_that_reach_the_checkpoint() {
        let mut view = BoardView::default();
        assert!(view.apply(BoardIntent::Flip, Persisted::Everything));
        assert!(view.flipped);
        assert!(!view.apply(BoardIntent::Select(None), Persisted::Everything));
        assert!(view.apply(BoardIntent::Select(Some(12)), Persisted::Everything));
        // Matches never save the selection or the compact list.
        assert!(!view.apply(
            BoardIntent::Select(Some(20)),
            Persisted::OrientationAndPromotion
        ));
        assert!(!view.apply(
            BoardIntent::SetCompact(true),
            Persisted::OrientationAndPromotion
        ));
        assert!(view.apply(BoardIntent::Flip, Persisted::OrientationAndPromotion));
        assert!(!view.apply(BoardIntent::Flip, Persisted::Nothing));
    }

    #[test]
    fn promotion_consumes_the_selection_and_navigation_clears_input() {
        let mut view = BoardView {
            selected_square: Some(8),
            ..BoardView::default()
        };
        assert!(view.apply(
            BoardIntent::AwaitPromotion { from: 8, to: 0 },
            Persisted::OrientationAndPromotion
        ));
        assert_eq!(view.selected_square, None);
        assert_eq!(view.promotion, Some((8, 0)));
        assert!(view.apply(BoardIntent::CancelPromotion, Persisted::Everything));
        assert!(!view.apply(BoardIntent::CancelPromotion, Persisted::Everything));
        view.selected_square = Some(3);
        view.promotion = Some((1, 2));
        view.compact_panel = true;
        view.apply(BoardIntent::ClearInput, Persisted::Everything);
        assert_eq!((view.selected_square, view.promotion), (None, None));
        assert!(view.compact_panel, "navigation keeps the compact list");
        view.apply(BoardIntent::EnterView, Persisted::Everything);
        assert!(!view.compact_panel);
    }
}
