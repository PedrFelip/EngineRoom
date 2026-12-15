//! "Find the best move" training: challenge state and pure transitions.
//!
//! A run trains the moves of the selected player of one review. It owns its
//! own board presentation and never mutates the review's navigation, so
//! leaving training simply drops this state. Engine scoring and review data
//! access live in `training_actions.rs`.
use crate::{features::board::BoardView, review_data};
use engineroom_backend::review::{
    training::{AttemptFeedback, TrainingChallenge, select},
    types::{FocusIdentity, FocusSide, LearningFocus, ReviewResult},
};
use shakmaty::{CastlingMode, Chess, Move, Position, fen::Fen, san::SanPlus, uci::UciMove};

/// Board-bottom colour suggested before any explicit player choice.
pub(crate) fn suggested_focus(flipped: bool) -> LearningFocus {
    LearningFocus {
        side: if flipped {
            FocusSide::Black
        } else {
            FocusSide::White
        },
        identity: FocusIdentity::Unknown,
        explicit: false,
    }
}

/// An explicit choice records the player's identity; a board flip never does.
pub(crate) fn choose_focus(focus: &mut LearningFocus, side: FocusSide) {
    focus.side = side;
    focus.identity = FocusIdentity::Explicit;
    focus.explicit = true;
}

/// True when a verified Chess.com search matches exactly one PGN player.
pub(crate) fn infer_chesscom_focus(
    focus: &mut LearningFocus,
    searched: &str,
    white: &str,
    black: &str,
) -> bool {
    if focus.identity != FocusIdentity::Unknown || focus.explicit {
        return false;
    }
    let needle = searched.trim();
    if needle.is_empty() {
        return false;
    }
    let white_match = white.trim().eq_ignore_ascii_case(needle);
    let black_match = black.trim().eq_ignore_ascii_case(needle);
    if white_match == black_match {
        return false;
    }
    focus.side = if white_match {
        FocusSide::White
    } else {
        FocusSide::Black
    };
    focus.identity = FocusIdentity::Inferred;
    true
}

/// Whether the focus represents a known identity (inferred or explicit).
pub(crate) fn focus_indicates_identity(focus: &LearningFocus) -> bool {
    focus.identity != FocusIdentity::Unknown
}

/// A board flip moves an unconfirmed suggestion with the board; once the
/// player is known the focus stays put.
pub(crate) fn follow_flip(focus: &mut LearningFocus, flipped: bool) {
    if focus.identity == FocusIdentity::Unknown && !focus.explicit {
        *focus = suggested_focus(flipped);
    }
}

/// Upper bound requested from the learning-side filter.
pub const MAX_CHALLENGES: usize = 5;
/// Mate magnitude used when a terminal attempt has no searchable position.
pub(crate) const TERMINAL_MATE_CP: i32 = 100_000;
pub(crate) const GATE_INCOMPLETE: &str =
    "Conclua a análise da partida antes de iniciar o treino de melhores lances.";
pub(crate) const GATE_INVALID: &str = "A posição deste desafio é inválida.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Inactive,
    /// The review is incomplete or the selected player has no useful mistakes.
    Gate,
    /// Challenge shown; the engine recommendation is concealed.
    Concealed,
    /// A forced live search is scoring the player's attempt.
    Evaluating,
    /// Feedback for the attempt is visible; retry/reveal/next are available.
    Feedback,
    /// Best move and SAN PV are visible.
    Revealed,
    /// Final per-side tally after the last challenge.
    Summary,
}

/// Which transition a finite board animation plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationKind {
    /// Opponent's preceding mainline move, played into the challenge position.
    Intro,
    /// Recommended first PV move, played from the original challenge position.
    Reveal,
}

/// One piece gliding between two board indices (as returned by `review_data::squares`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PieceMotion {
    pub piece: char,
    pub from: usize,
    pub to: usize,
}

/// A finite, clock-driven move animation.
///
/// `base` is the board rendered beneath the gliding pieces. `suppress` lists the
/// squares whose static piece would clash with the overlay (sources, destinations
/// and pieces captured off-board by en passant). The committed state is already
/// settled; the animation only bridges the two boards visually.
#[derive(Clone, Debug)]
pub struct BoardAnimation {
    pub kind: AnimationKind,
    pub base: Chess,
    pub motions: Vec<PieceMotion>,
    pub suppress: Vec<usize>,
    pub started_at: f64,
    pub duration: f64,
}

/// Seconds an entry replays the opponent's preceding move.
pub(crate) const INTRO_SECONDS: f64 = 0.5;
/// Seconds a reveal plays the recommended first move onto the board.
pub(crate) const REVEAL_SECONDS: f64 = 0.4;

/// Recorded result of one challenge. Higher ranks win so a solved challenge is
/// never downgraded and revealing before solving stays a reveal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    #[default]
    Pending,
    Skipped,
    Revealed,
    Solved,
}
impl Outcome {
    fn rank(self) -> u8 {
        match self {
            Self::Pending => 0,
            Self::Skipped => 1,
            Self::Revealed => 2,
            Self::Solved => 3,
        }
    }
}

/// Portuguese label for a side in player-facing copy.
pub fn side_label(side: FocusSide) -> &'static str {
    match side {
        FocusSide::White => "brancas",
        FocusSide::Black => "pretas",
    }
}

/// Count of eligible challenges for one side, using the exact capped selector.
#[must_use]
pub fn eligible_count_for(result: Option<&ReviewResult>, side: FocusSide) -> usize {
    result.map_or(0, |result| {
        select(result, Some(side.uci_letter()), MAX_CHALLENGES).len()
    })
}

/// Count of eligible challenges from the exact capped selector used to train.
#[must_use]
pub fn eligible_count(result: Option<&ReviewResult>, focus: &LearningFocus) -> usize {
    eligible_count_for(result, focus.side)
}

/// Whether the opposite side has actual challenges to offer from a zero state.
#[must_use]
pub fn alternate_eligible(result: Option<&ReviewResult>, focus: &LearningFocus) -> bool {
    eligible_count_for(result, focus.side.opposite()) > 0
}

/// Portuguese copy describing how the selected player was identified.
#[must_use]
pub fn focus_identity_hint(focus: &LearningFocus) -> &'static str {
    match focus.identity {
        FocusIdentity::Inferred => " (identidade confirmada pela importação)",
        FocusIdentity::Explicit => " (jogador escolhido)",
        FocusIdentity::Unknown => "",
    }
}

/// CTA: identity (inferred or explicit) enables the first-person wording.
#[must_use]
pub fn cta_label(focus: &LearningFocus) -> &'static str {
    if focus_indicates_identity(focus) {
        "Treinar meus lances"
    } else {
        match focus.side {
            FocusSide::White => "Treinar lances das brancas",
            FocusSide::Black => "Treinar lances das pretas",
        }
    }
}

#[derive(Clone, Default)]
pub struct Training {
    pub phase: Phase,
    pub challenges: Vec<TrainingChallenge>,
    pub index: usize,
    /// Gate explanation or recoverable engine failure.
    pub message: Option<String>,
    pub feedback: Option<AttemptFeedback>,
    pub attempt_uci: Option<String>,
    pub attempt_san: Option<String>,
    /// A terminal attempt has no legal continuation to retry.
    pub terminal: bool,
    /// FEN the active live search must report to be accepted.
    pub request_fen: Option<String>,
    /// Clock value when the current evaluation was requested (watchdog).
    pub started_at: Option<f64>,
    pub best_san: Option<String>,
    pub pv_san: Option<String>,
    /// One entry per challenge, aligned with `challenges`.
    pub outcomes: Vec<Outcome>,
    /// The last engine failure can be retried on the very same submitted move.
    pub engine_error: bool,
    /// Base position plus each legal state after a move of the best line.
    pub pv_positions: Vec<Chess>,
    /// Index into `pv_positions`; zero is the original pre-move position, one is
    /// after the recommended first move (where reveal commits immediately).
    pub pv_cursor: usize,
    /// SAN of the opponent's actual preceding mainline move, shown as context.
    pub preceding_san: Option<String>,
    /// Finite move animation currently playing (entry or reveal).
    pub animation: Option<BoardAnimation>,
    /// Review this run trains; it ends when that review stops being visible.
    pub key: Option<u64>,
    /// Presentation of the training board, separate from the review's own
    /// board so a challenge never changes the review's saved view.
    pub board: BoardView,
    pub(crate) position: Option<Chess>,
}
impl Training {
    pub fn is_active(&self) -> bool {
        !matches!(self.phase, Phase::Inactive)
    }
    /// Whether this phase fills the page instead of using the docked challenge panel.
    pub fn is_full_page(&self) -> bool {
        matches!(self.phase, Phase::Gate | Phase::Summary)
    }
    /// Whether engine recommendations, arrows, evals and review panels are hidden.
    #[cfg(test)]
    pub fn concealed(&self) -> bool {
        matches!(
            self.phase,
            Phase::Concealed | Phase::Evaluating | Phase::Feedback
        )
    }
    pub fn is_evaluating(&self) -> bool {
        self.phase == Phase::Evaluating
    }
    pub fn can_attempt(&self) -> bool {
        matches!(self.phase, Phase::Concealed | Phase::Feedback)
    }
    /// True while the opponent's entry move is still animating; every board and
    /// keyboard input must be ignored so the challenge position stays intact.
    pub fn intro_running(&self) -> bool {
        self.animation
            .as_ref()
            .is_some_and(|animation| animation.kind == AnimationKind::Intro)
    }
    pub fn animation_running(&self) -> bool {
        self.animation.is_some()
    }
    pub fn challenge(&self) -> Option<&TrainingChallenge> {
        self.challenges.get(self.index)
    }
    pub fn position(&self) -> Option<&Chess> {
        self.position.as_ref()
    }
    pub fn matches_fen(&self, fen: &str) -> bool {
        self.request_fen.as_deref() == Some(fen)
    }
    pub fn is_last(&self) -> bool {
        self.index + 1 >= self.challenges.len()
    }
    pub fn can_skip(&self) -> bool {
        matches!(self.phase, Phase::Feedback | Phase::Revealed)
    }
    pub fn outcome(&self, index: usize) -> Option<Outcome> {
        self.outcomes.get(index).copied()
    }
    pub(crate) fn record(&mut self, outcome: Outcome) {
        if let Some(slot) = self.outcomes.get_mut(self.index)
            && outcome.rank() > slot.rank()
        {
            *slot = outcome;
        }
    }
    pub fn side_counts(&self) -> [[usize; 4]; 2] {
        let mut counts = [[0; 4]; 2];
        for (challenge, outcome) in self.challenges.iter().zip(&self.outcomes) {
            let side = match challenge.side.as_str() {
                "w" => 0,
                _ => 1,
            };
            counts[side][match outcome {
                Outcome::Pending => 0,
                Outcome::Skipped => 1,
                Outcome::Revealed => 2,
                Outcome::Solved => 3,
            }] += 1;
        }
        counts
    }
}

pub(crate) fn side_filter(side: FocusSide) -> &'static str {
    side.uci_letter()
}

pub(crate) fn san_pv(challenge: &TrainingChallenge) -> (String, String) {
    let parsed: Option<Chess> = challenge
        .pre_fen
        .trim()
        .parse::<Fen>()
        .ok()
        .and_then(|fen| fen.into_position(CastlingMode::Standard).ok());
    let Some(mut position) = parsed else {
        return (challenge.best_uci.clone(), challenge.best_pv.join(" "));
    };
    let mut sans = Vec::with_capacity(challenge.best_pv.len());
    for uci in &challenge.best_pv {
        let Ok(parsed) = uci.parse::<UciMove>() else {
            break;
        };
        let Ok(m) = parsed.to_move(&position) else {
            break;
        };
        sans.push(SanPlus::from_move_and_play_unchecked(&mut position, m).to_string());
    }
    let best = sans
        .first()
        .cloned()
        .unwrap_or_else(|| challenge.best_uci.clone());
    (best, sans.join(" "))
}

/// Two boards are the same position when every square and the side to move match.
pub(crate) fn same_board(a: &Chess, b: &Chess) -> bool {
    crate::variation::board(a) == crate::variation::board(b) && a.turn() == b.turn()
}

/// Derives the visible piece glides by replaying `m` on a legal position and
/// diffing the before/after boards. The extra pairs cover castling's rook; an
/// unpaired removal covers the pawn taken by en passant. Promotion uses the
/// piece that actually lands on the destination square.
pub(crate) fn build_animation(
    base: &Chess,
    m: Move,
    kind: AnimationKind,
    started_at: f64,
    duration: f64,
) -> Option<BoardAnimation> {
    let mut after = base.clone();
    after.play_unchecked(m);
    let before = crate::variation::board(base);
    let post = crate::variation::board(&after);
    let (from, to) = review_data::squares(m);
    let piece = if post[to] != '.' {
        post[to]
    } else {
        before[from]
    };
    if piece == '.' {
        return None;
    }
    let mut motions = vec![PieceMotion { piece, from, to }];
    let mut suppress = vec![from, to];
    let mut departures = Vec::new();
    let mut arrivals = Vec::new();
    for index in 0..64 {
        if index == from || index == to {
            continue;
        }
        match (before[index], post[index]) {
            ('.', arrived) if arrived != '.' => arrivals.push((index, arrived)),
            (left, '.') if left != '.' => departures.push((index, left)),
            _ => {}
        }
    }
    let mut paired = 0;
    while paired < departures.len() && paired < arrivals.len() {
        motions.push(PieceMotion {
            piece: arrivals[paired].1,
            from: departures[paired].0,
            to: arrivals[paired].0,
        });
        suppress.push(departures[paired].0);
        suppress.push(arrivals[paired].0);
        paired += 1;
    }
    for (index, _) in departures.iter().skip(paired) {
        suppress.push(*index);
    }
    for (index, _) in arrivals.iter().skip(paired) {
        suppress.push(*index);
    }
    suppress.sort_unstable();
    suppress.dedup();
    Some(BoardAnimation {
        kind,
        base: base.clone(),
        motions,
        suppress,
        started_at,
        duration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestion_follows_the_board_until_the_player_is_known() {
        let mut focus = suggested_focus(false);
        follow_flip(&mut focus, true);
        assert_eq!(focus.side, FocusSide::Black);
        choose_focus(&mut focus, FocusSide::White);
        follow_flip(&mut focus, true);
        assert_eq!(focus.side, FocusSide::White, "explicit choice is kept");
        assert!(focus_indicates_identity(&focus));
    }

    #[test]
    fn chesscom_identity_needs_one_exact_player_match() {
        let mut focus = suggested_focus(false);
        assert!(!infer_chesscom_focus(&mut focus, "ana", "Ana", "ana"));
        assert!(!infer_chesscom_focus(&mut focus, "", "Ana", "Bia"));
        assert!(!infer_chesscom_focus(&mut focus, "an", "Ana", "Bia"));
        assert!(infer_chesscom_focus(&mut focus, " BIA ", "Ana", "bia"));
        assert_eq!(focus.side, FocusSide::Black);
        assert_eq!(focus.identity, FocusIdentity::Inferred);
        assert!(!infer_chesscom_focus(&mut focus, "ana", "Ana", "Bia"));
        follow_flip(&mut focus, false);
        assert_eq!(focus.side, FocusSide::Black, "an inferred player stays");
    }

    #[test]
    fn outcomes_never_downgrade() {
        let mut training = Training {
            outcomes: vec![Outcome::Pending],
            ..Training::default()
        };
        training.record(Outcome::Solved);
        training.record(Outcome::Revealed);
        assert_eq!(training.outcome(0), Some(Outcome::Solved));
    }
}
