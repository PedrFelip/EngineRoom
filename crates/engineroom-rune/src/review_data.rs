//! Display formatting for backend classifications, evaluations, and legal candidate moves.
use engineroom_backend::review::types::PackedMove;
use rune::{Color, oklch};
use shakmaty::{Move, Square, uci::UciMove};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Classification {
    Book,
    Best,
    Excellent,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}
pub const CLASSES: [Classification; 7] = [
    Classification::Book,
    Classification::Best,
    Classification::Excellent,
    Classification::Good,
    Classification::Inaccuracy,
    Classification::Mistake,
    Classification::Blunder,
];
impl Classification {
    pub fn label(self) -> &'static str {
        match self {
            Self::Book => "Livro",
            Self::Best => "Melhor",
            Self::Excellent => "Excelente",
            Self::Good => "Bom",
            Self::Inaccuracy => "Imprecisão",
            Self::Mistake => "Erro",
            Self::Blunder => "Blunder",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Book => "B",
            Self::Best => "",
            Self::Excellent => "!!",
            Self::Good => "",
            Self::Inaccuracy => "?!",
            Self::Mistake => "?",
            Self::Blunder => "??",
        }
    }
    pub fn color(self) -> Color {
        match self {
            Self::Book => oklch(0.66, 0.12, 295.0),
            Self::Best => oklch(0.7, 0.11, 225.0),
            Self::Excellent => oklch(0.7, 0.13, 160.0),
            Self::Good => oklch(0.7, 0.1, 145.0),
            Self::Inaccuracy => oklch(0.8, 0.12, 85.0),
            Self::Mistake => oklch(0.74, 0.15, 55.0),
            Self::Blunder => oklch(0.68, 0.18, 28.0),
        }
    }
    pub fn critical(self) -> bool {
        matches!(self, Self::Mistake | Self::Blunder)
    }
}
pub fn eval(cp: i32) -> String {
    // Keep the true minus sign consistent with mate notation (`−M3`).
    format!("{:+.2}", cp as f32 / 100.0).replacen('-', "−", 1)
}
#[derive(Clone)]
pub struct Candidate {
    pub moves: Vec<Move>,
    pub san: Vec<String>,
    pub cp: i32,
    pub win_pct: f64,
    pub depth: usize,
}
/// Display index (a8 = 0 .. h1 = 63) of a square, matching the board tiles.
pub fn square_index(square: Square) -> usize {
    (u32::from(square) as usize) ^ 56
}

/// `(from, to)` display indices of a move, without any string conversion.
/// Castling reports the king's destination (g/c file), as standard UCI does,
/// so board clicks on the castled king's target keep matching.
pub fn squares(m: Move) -> (usize, usize) {
    if m.is_castle() {
        return match UciMove::from_standard(m) {
            UciMove::Normal { from, to, .. } => (square_index(from), square_index(to)),
            // Standard chess castling is always Normal; keep a total fallback.
            _ => (
                square_index(m.from().unwrap_or_else(|| m.to())),
                square_index(m.to()),
            ),
        };
    }
    let to = square_index(m.to());
    (m.from().map_or(to, square_index), to)
}

/// `(from, to)` display indices of a packed move; pure bit decoding.
pub fn packed_squares(packed: PackedMove) -> (usize, usize) {
    match packed.uci() {
        UciMove::Normal { from, to, .. } => (square_index(from), square_index(to)),
        // PackedMove only encodes Normal moves; keep the function total.
        _ => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::{CastlingSide, Position, Role, Square};

    fn move_from(fen: &str, from: Square, to: Square, promotion: Option<Role>) -> Move {
        let board = engineroom_backend::review::core::position(fen).unwrap();
        board
            .legal_moves()
            .into_iter()
            .find(|m| m.from() == Some(from) && m.to() == to && m.promotion() == promotion)
            .expect("legal fixture move")
    }

    #[test]
    fn squares_avoid_strings_and_keep_castling_destination() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let e2 = Square::new(12);
        let e4 = Square::new(28);
        let m = move_from(start, e2, e4, None);
        // a8 = 0 display: e2 -> 52, e4 -> 36.
        assert_eq!(squares(m), (52, 36));
        assert_eq!(packed_squares(PackedMove::played(m, false)), (52, 36));

        let castle_fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
        let board = engineroom_backend::review::core::position(castle_fen).unwrap();
        let castle = board
            .legal_moves()
            .into_iter()
            .find(|m| m.is_castle() && m.castling_side() == Some(CastlingSide::KingSide))
            .expect("kingside castle is legal");
        // King e1 (display 60) to g1 (display 62), not rook h1.
        assert_eq!(squares(castle), (60, 62));
        assert_eq!(packed_squares(PackedMove::played(castle, false)), (60, 62));
        let queenside = board
            .legal_moves()
            .into_iter()
            .find(|m| m.is_castle() && m.castling_side() == Some(CastlingSide::QueenSide))
            .expect("queenside castle is legal");
        assert_eq!(squares(queenside), (60, 58));

        let promo_fen = "7k/P7/8/8/8/8/4K3/8 w - - 0 1";
        let promo = move_from(promo_fen, Square::A7, Square::A8, Some(Role::Queen));
        assert_eq!(squares(promo), (8, 0));
        assert_eq!(
            packed_squares(PackedMove::played(promo, true)),
            squares(promo)
        );
    }

    #[test]
    fn square_index_matches_display_order() {
        assert_eq!(square_index(Square::A8), 0);
        assert_eq!(square_index(Square::H8), 7);
        assert_eq!(square_index(Square::A1), 56);
        assert_eq!(square_index(Square::H1), 63);
        assert_eq!(square_index(Square::E2), 52);
    }
}
