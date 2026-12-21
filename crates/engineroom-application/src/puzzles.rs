//! A Lichess line starts with the opponent's last move.
use shakmaty::{CastlingMode, Chess, Move, Position, fen::Fen, uci::UciMove};

pub struct Puzzle {
    pub id: String,
    pub rating: i32,
    pub themes: String,
    pub position: Chess,
    pub last: Move,
    pub line: Vec<Move>,
}

impl Puzzle {
    pub fn parse(id: String, rating: i32, themes: String, fen: &str, moves: &str) -> Option<Self> {
        let mut position: Chess = fen
            .parse::<Fen>()
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()?;
        let mut words = moves.split_ascii_whitespace();
        let last = words
            .next()?
            .parse::<UciMove>()
            .ok()?
            .to_move(&position)
            .ok()?;
        position.play_unchecked(last);
        let mut check = position.clone();
        let mut line = Vec::new();
        for word in words {
            let m = word.parse::<UciMove>().ok()?.to_move(&check).ok()?;
            check.play_unchecked(m);
            line.push(m);
        }
        if line.len().is_multiple_of(2) {
            return None;
        }
        line.reverse();
        Some(Self {
            id,
            rating,
            themes,
            position,
            last,
            line,
        })
    }

    pub fn attempt(&mut self, m: Move) -> bool {
        if self.line.is_empty() || !self.position.is_legal(m) {
            return false;
        }
        let mut next = self.position.clone();
        next.play_unchecked(m);
        if next.is_checkmate() {
            self.line.clear();
        } else if self.line.last() != Some(&m) {
            return false;
        } else {
            self.line.pop();
        }
        self.last = m;
        if let Some(reply) = self.line.pop() {
            next.play_unchecked(reply);
            self.last = reply;
        }
        self.position = next;
        true
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Score {
    pub rating: i32,
    pub xp: i64,
    pub tries: i64,
}
impl Default for Score {
    fn default() -> Self {
        Self {
            rating: 1500,
            xp: 0,
            tries: 0,
        }
    }
}
impl Score {
    pub fn record(&mut self, difficulty: i32, won: bool, seconds: f64, target: f64) {
        let expected = 1.0 / (1.0 + 10f64.powf((difficulty - self.rating) as f64 / 400.0));
        let k = if self.tries < 20 { 48.0 } else { 24.0 };
        self.rating += (k * (f64::from(won) - expected)).round() as i32;
        self.tries += 1;
        if won {
            self.xp += 100 + (50.0 * (1.0 - seconds / target).clamp(0.0, 1.0)).round() as i64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn line_and_speed() {
        let mut p = Puzzle::parse(
            "0000D".into(),
            1460,
            String::new(),
            "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
            "d3d6 f8d8 d6d8 f6d8",
        )
        .unwrap();
        assert!(p.position.turn().is_black());
        assert!(p.attempt(*p.line.last().unwrap()));
        assert_eq!(p.line.len(), 1);
        assert!(p.attempt(*p.line.last().unwrap()));
        assert!(p.line.is_empty());
        let mut fast = Score::default();
        let mut slow = fast;
        fast.record(1500, true, 3., 30.);
        slow.record(1500, true, 40., 30.);
        assert_eq!(fast.rating, slow.rating);
        assert!(fast.xp > slow.xp);
    }
}
