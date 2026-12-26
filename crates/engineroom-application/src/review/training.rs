//! Pure "Find the Best Move" training challenges and attempt feedback.
//!
//! Challenges are derived from reviewed mistakes; no I/O or engine access is
//! performed here. Scores passed to and returned from this module use the
//! side-to-move centipawn convention of the review core.

use super::{
    scoring::win_pct,
    types::{Classification, MoveAnalysis, ReviewResult},
};
use serde::{Deserialize, Serialize};
use shakmaty::{CastlingMode, Chess, Color, Position, fen::Fen, uci::UciMove};
use std::cmp::Ordering;

/// A single position where the player missed a clearly stronger move.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainingChallenge {
    /// Ply of the played move in the mainline, starting at one.
    pub ply: usize,
    /// FEN of the position before the played move.
    pub pre_fen: String,
    /// Side to move at `pre_fen`, either `"w"` or `"b"`.
    pub side: String,
    /// UCI of the move actually played in the game.
    pub played_uci: String,
    /// SAN of the move actually played in the game.
    pub played_san: String,
    /// UCI of the strongest move found by the analysis.
    pub best_uci: String,
    /// Legal principal variation starting with `best_uci`.
    pub best_pv: Vec<String>,
    /// Side-to-move score of the best line at `pre_fen`.
    pub best_cp: i32,
    /// Winning-percentage loss of the played move.
    pub win_pct_loss: f64,
    /// Centipawn loss of the played move, converted safely from the review core.
    pub cp_loss: i32,
}

/// Feedback for a user's attempt at a [`TrainingChallenge`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttemptFeedback {
    /// Whether the attempt matched the best move or an equivalent strong move.
    pub success: bool,
    /// Portuguese feedback that never reveals the best move or its variation.
    pub message: String,
    /// How close the attempt came; only [`Grade::Best`] and
    /// [`Grade::Equivalent`] solve the challenge.
    #[serde(default)]
    pub grade: Grade,
}

/// Graded outcome of one attempt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Grade {
    /// The engine's best move itself.
    Best,
    /// As strong as the best move within the allowed margin.
    Equivalent,
    /// Clearly better than the move played in the game, but short of the best.
    Improvement,
    /// Not good enough: about as weak as the game move, or worse.
    #[default]
    Miss,
}

impl Grade {
    /// Whether this grade solves the challenge.
    #[must_use]
    pub fn solves(self) -> bool {
        matches!(self, Self::Best | Self::Equivalent)
    }
}

/// Side-to-move scores at the challenge position for the restricted root
/// moves of one search, so every score shares the same depth and budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveScores {
    /// Score after the attempt.
    pub attempt: i32,
    /// Score after the engine's best move.
    pub best: i32,
    /// Score after the move played in the game, when it was searched.
    pub played: Option<i32>,
}

/// A mate score at or above this magnitude is a forced mate, matching the
/// threshold used by the adaptive refinement heuristics.
const MATE_SCORE: i32 = 90_000;
/// Mate value used by the engine: a mate score is `MATE_VALUE - moves_to_mate`.
const MATE_VALUE: i32 = 100_000;
/// Moves an alternative may add (or, when defending, remove) and still count
/// as equivalent to the best mate line. UCI reports mate distances in moves.
const ALLOWED_MATE_MOVE_LOSS: i32 = 1;
/// Centipawns an alternative move may lose and still count as equivalent.
const ALLOWED_CP_LOSS: i32 = 50;
/// Winning-percentage points an alternative move may lose and still count as equivalent.
const ALLOWED_WIN_PCT_LOSS: f64 = 5.0;
/// From this score on the position is decided: an alternative that keeps it
/// decided counts as equivalent even if it is slower than the best move.
const DECISIVE_CP: i32 = 500;
/// Winning-percentage points an attempt must gain over the game move to count
/// as an improvement, on top of closing half the gap to the best move.
const MIN_IMPROVEMENT_WIN_PCT: f64 = 5.0;

/// Selects up to `limit` training challenges, ordered by decreasing severity.
///
/// `side_filter` accepts `"w"`/`"b"` (or `"white"`/`"black"`, case-insensitive);
/// an unrecognized filter selects nothing. Positions are deduplicated by board,
/// side to move, castling rights and any en-passant square that changes the
/// legal moves, ignoring clocks and irrelevant en-passant fields.
/// The most lessons a review offers for one player.
pub const MAX_LESSONS: usize = 5;

#[must_use]
pub fn select(
    result: &ReviewResult,
    side_filter: Option<&str>,
    limit: usize,
) -> Vec<TrainingChallenge> {
    if limit == 0 {
        return Vec::new();
    }
    let wanted_side = match side_filter {
        Some(filter) => match normalize_side_filter(filter) {
            Some(side) => Some(side),
            None => return Vec::new(),
        },
        None => None,
    };
    let mut ranked: Vec<(u8, f64, i32, usize, TrainingChallenge)> = Vec::new();
    for played in &result.moves {
        let Some((challenge, severity)) = candidate(result, played) else {
            continue;
        };
        if wanted_side.is_some_and(|side| side != challenge.side) {
            continue;
        }
        ranked.push((
            severity,
            challenge.win_pct_loss,
            challenge.cp_loss,
            challenge.ply,
            challenge,
        ));
    }
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.3.cmp(&b.3))
    });
    let mut seen = std::collections::BTreeSet::new();
    ranked
        .into_iter()
        .filter(|(_, _, _, _, challenge)| {
            normalized_position(&challenge.pre_fen).is_some_and(|key| seen.insert(key))
        })
        .take(limit)
        .map(|(_, _, _, _, challenge)| challenge)
        .collect()
}

/// Evaluates an attempt using the score after the move, from the opponent's
/// perspective, as reported by the engine.
///
/// Legality is checked even for the exact best move, and the reported score is
/// always compared with the stored evaluation: a move is never accepted purely
/// because its UCI matches `best_uci` when the engine contradicts it.
#[must_use]
pub fn evaluate_attempt(
    challenge: &TrainingChallenge,
    attempt_uci: &str,
    after_cp: i32,
) -> AttemptFeedback {
    const ILLEGAL: &str = ILLEGAL_ATTEMPT;
    let attempt = attempt_uci.trim().to_ascii_lowercase();
    if attempt.is_empty() {
        return feedback(false, ILLEGAL);
    }
    if let Some(position) = position_from_fen(&challenge.pre_fen)
        && legal_move(&position, &attempt).is_none()
    {
        return feedback(false, ILLEGAL);
    }

    let best = challenge.best_cp;
    let got = after_cp.saturating_neg();
    let success = if is_mate(best) {
        mate_success(best, got)
    } else {
        strong_enough(best, got)
    };
    if !success {
        return if best >= MATE_SCORE {
            feedback(
                false,
                "Ainda não. Existe uma continuação forçada decisiva; procure o mate.",
            )
        } else if best <= -MATE_SCORE {
            feedback(
                false,
                "Essa defesa acelera a derrota. Procure o lance que mais resiste.",
            )
        } else if got <= best.saturating_sub(200) {
            feedback(
                false,
                "Esse lance piora muito a posição. Analise as ameaças e tente de novo.",
            )
        } else {
            feedback(
                false,
                "Não foi dessa vez. Seu lance deixa a posição pior do que o esperado.",
            )
        };
    }

    if best >= MATE_SCORE {
        feedback(
            true,
            "Excelente! Seu lance também conduz a um mate forçado.",
        )
    } else if best <= -MATE_SCORE {
        feedback(true, "Boa defesa! Você encontrou a linha que mais resiste.")
    } else if attempt == challenge.best_uci.trim().to_ascii_lowercase() {
        feedback(true, "Excelente! Você encontrou o melhor lance da posição.")
    } else {
        feedback(
            true,
            "Muito bem! Seu lance mantém uma avaliação tão forte quanto a melhor opção.",
        )
    }
}

fn feedback(success: bool, message: &str) -> AttemptFeedback {
    graded(
        if success {
            Grade::Equivalent
        } else {
            Grade::Miss
        },
        message,
    )
}

fn graded(grade: Grade, message: &str) -> AttemptFeedback {
    AttemptFeedback {
        success: grade.solves(),
        message: message.to_owned(),
        grade,
    }
}

const ILLEGAL_ATTEMPT: &str = "Esse lance não é legal nessa posição. Tente novamente.";

/// Grades an attempt from one restricted search of the challenge position
/// that scored the attempt, the best move and (usually) the game move side by
/// side. Comparing scores of the same search removes the noise between two
/// separate searches, so the engine's best move is always accepted.
///
/// Rules, in order:
/// - the best move is [`Grade::Best`]; the game move is a [`Grade::Miss`];
/// - with a forced mate, an attempt that still mates at most one move slower
///   (or, defending, delays the mate as long, give or take a move) is equivalent;
/// - in a decided position (both at least [`DECISIVE_CP`]) keeping it decided
///   is equivalent; otherwise losing at most [`ALLOWED_CP_LOSS`] is;
/// - an attempt that closes at least half the winning-chance gap between the
///   game move and the best move, and gains at least
///   [`MIN_IMPROVEMENT_WIN_PCT`] points, is an [`Grade::Improvement`].
#[must_use]
pub fn grade_attempt(
    challenge: &TrainingChallenge,
    attempt_uci: &str,
    scores: MoveScores,
) -> AttemptFeedback {
    let attempt = attempt_uci.trim().to_ascii_lowercase();
    if attempt.is_empty()
        || position_from_fen(&challenge.pre_fen)
            .is_some_and(|position| legal_move(&position, &attempt).is_none())
    {
        return graded(Grade::Miss, ILLEGAL_ATTEMPT);
    }
    if attempt == challenge.best_uci.trim().to_ascii_lowercase() {
        return graded(
            Grade::Best,
            "Excelente! Você encontrou o melhor lance da posição.",
        );
    }
    if attempt == challenge.played_uci.trim().to_ascii_lowercase() {
        return graded(
            Grade::Miss,
            "Esse foi o lance jogado na partida. Procure uma alternativa melhor.",
        );
    }
    let MoveScores {
        attempt: got,
        best,
        played,
    } = scores;
    let slack = i64::from(ALLOWED_MATE_MOVE_LOSS);
    if best >= MATE_SCORE {
        if got >= MATE_SCORE && i64::from(mate_moves(got)) <= i64::from(mate_moves(best)) + slack {
            return graded(
                Grade::Equivalent,
                "Excelente! Seu lance também conduz a um mate forçado.",
            );
        }
    } else if best <= -MATE_SCORE {
        if got > -MATE_SCORE || i64::from(mate_moves(got)) + slack >= i64::from(mate_moves(best)) {
            return graded(
                Grade::Equivalent,
                "Boa defesa! Você encontrou uma linha que resiste tanto quanto a melhor.",
            );
        }
    } else if best >= DECISIVE_CP && got >= DECISIVE_CP {
        return graded(
            Grade::Equivalent,
            "Muito bem! Seu lance mantém a vitória clara.",
        );
    } else if got >= best.saturating_sub(ALLOWED_CP_LOSS) {
        return graded(
            Grade::Equivalent,
            "Muito bem! Seu lance é tão forte quanto a melhor opção.",
        );
    }
    if played.is_some_and(|played| improves(played, got, best)) {
        return graded(
            Grade::Improvement,
            "Boa ideia! Seu lance é bem melhor que o da partida, mas existe um lance ainda mais forte.",
        );
    }
    graded(Grade::Miss, miss_message(best, got))
}

/// Closes at least half the winning-chance gap between the game move and the
/// best move, and gains a meaningful margin over the game move.
fn improves(played: i32, got: i32, best: i32) -> bool {
    let (played, got, best) = (win_pct(played), win_pct(got), win_pct(best));
    let gain = got - played;
    gain >= MIN_IMPROVEMENT_WIN_PCT && gain >= (best - played) / 2.0
}

fn miss_message(best: i32, got: i32) -> &'static str {
    if best >= MATE_SCORE {
        "Ainda não. Existe uma continuação forçada decisiva; procure o mate."
    } else if best <= -MATE_SCORE {
        "Essa defesa acelera a derrota. Procure o lance que mais resiste."
    } else if got <= best.saturating_sub(200) {
        "Esse lance piora muito a posição. Analise as ameaças e tente de novo."
    } else {
        "Não foi dessa vez. Seu lance deixa a posição pior do que o esperado."
    }
}

/// A move is equivalent when it keeps the score within a small margin.
/// Winning-percentage saturation alone is not enough. Callers only use this for
/// non-mate `best` scores; mate scores are compared by distance in [`mate_success`].
fn strong_enough(best: i32, got: i32) -> bool {
    got >= best.saturating_sub(ALLOWED_CP_LOSS)
        && win_pct(got) >= win_pct(best) - ALLOWED_WIN_PCT_LOSS
}

fn is_mate(cp: i32) -> bool {
    cp >= MATE_SCORE || cp <= -MATE_SCORE
}

/// Number of moves from a mate score to the mate. Only meaningful for mate scores.
fn mate_moves(cp: i32) -> u32 {
    MATE_VALUE
        .saturating_sub(cp.saturating_abs().min(MATE_VALUE))
        .unsigned_abs()
}

/// Compares mate lines from the opponent's perspective after the attempt with
/// the best line stored at the pre-move position. One ply has been consumed, so
/// a winning mate is one move closer and a small slack absorbs rounding.
fn mate_success(best: i32, got: i32) -> bool {
    let best_moves = i64::from(mate_moves(best));
    let got_moves = i64::from(mate_moves(got));
    let slack = i64::from(ALLOWED_MATE_MOVE_LOSS);
    if best >= MATE_SCORE {
        got >= MATE_SCORE && got_moves <= best_moves - 1 + slack
    } else {
        // A forced losing mate is a stale claim once the engine no longer
        // reports a mate after the move: a draw (for example a stalemate, whose
        // terminal score is zero), a winning score, or any non-mate position
        // all improved the outcome and must succeed. Only a faster mate for us
        // is still a failure; when the opponent still mates, surviving longer
        // than the stored best line is a successful defence.
        if got > -MATE_SCORE {
            return true;
        }
        got_moves >= (best_moves - 1 - slack).max(0)
    }
}

/// Whether the played move loses a won mate line, accounting for the ply offset
/// between the pre-move best score and the post-move engine score.
fn missed_mate(best_cp: i32, after_cp: i32) -> bool {
    if best_cp < MATE_SCORE {
        return false;
    }
    // A winning mate line is lost unless the attempt still mates the opponent.
    if after_cp < MATE_SCORE {
        return true;
    }
    i64::from(mate_moves(after_cp))
        > i64::from(mate_moves(best_cp)) - 1 + i64::from(ALLOWED_MATE_MOVE_LOSS)
}

/// Whether the played move noticeably hastens an unavoidable mate, a missed
/// learning opportunity in positions the win-percentage model considers lost.
fn lost_defense(best_cp: i32, after_cp: i32) -> bool {
    if best_cp > -MATE_SCORE || !is_mate(after_cp) || after_cp >= MATE_SCORE {
        return false;
    }
    i64::from(mate_moves(best_cp))
        > i64::from(mate_moves(after_cp)) + 1 + i64::from(ALLOWED_MATE_MOVE_LOSS)
}

fn normalize_side_filter(filter: &str) -> Option<&'static str> {
    match filter.trim().to_ascii_lowercase().as_str() {
        "w" | "white" => Some("w"),
        "b" | "black" => Some("b"),
        _ => None,
    }
}

fn severity_rank(classification: Classification) -> u8 {
    match classification {
        Classification::Blunder => 3,
        Classification::Erro => 2,
        Classification::Imprecisao => 1,
        _ => 0,
    }
}

fn candidate(result: &ReviewResult, played: &MoveAnalysis) -> Option<(TrainingChallenge, u8)> {
    let ply = played.played.ply;
    if ply == 0 {
        return None;
    }
    let pre = result.positions.get(ply - 1)?;
    let post = result.positions.get(ply)?;
    let best_uci = normalize_uci(played.best_uci.as_deref()?)?;
    let played_uci = normalize_uci(&played.played.uci.to_string())?;
    if played_uci == best_uci {
        return None;
    }
    let played_san = played.played.san.trim().to_owned();
    if played_san.is_empty() {
        return None;
    }
    let position = position_from_fen(&pre.fen)?;
    if normalized_position(&pre.fen)? != normalized_position(&played.played.fen_before)? {
        return None;
    }
    if !played
        .played
        .color
        .trim()
        .eq_ignore_ascii_case(side_of(&position))
    {
        return None;
    }
    let played_move = legal_move(&position, &played_uci)?;
    let mut after = position.clone();
    after.play_unchecked(played_move);
    if normalized_position(&super::core::fen(&after))? != normalized_position(&post.fen)? {
        return None;
    }
    let pv: Vec<String> = pre
        .pv
        .iter()
        .map(|uci| normalize_uci(&uci.to_string()))
        .collect::<Option<Vec<_>>>()?;
    if pv.first().is_none_or(|first| first != &best_uci) || !pv_is_legal(&pre.fen, &pv) {
        return None;
    }
    let best_cp = pre.cp;
    // The opponent is to move after `post`; negate to compare with `best_cp`.
    let after_cp = post.cp.saturating_neg();
    let missed_mate = missed_mate(best_cp, after_cp);
    let lost_defense = lost_defense(best_cp, after_cp);
    let win_pct_loss = if played.win_pct_loss.is_finite() {
        played.win_pct_loss.max(0.0)
    } else {
        0.0
    };
    let meaningful_error = win_pct_loss > 0.0
        && matches!(
            played.classification,
            Classification::Imprecisao | Classification::Erro | Classification::Blunder
        );
    if !meaningful_error && !missed_mate && !lost_defense {
        return None;
    }
    let mate_opportunity = missed_mate || lost_defense;
    let severity = severity_rank(played.classification).max(if mate_opportunity { 2 } else { 0 });
    Some((
        TrainingChallenge {
            ply,
            pre_fen: pre.fen.trim().to_owned(),
            side: side_of(&position).to_owned(),
            played_uci,
            played_san,
            best_uci,
            best_pv: pv,
            best_cp,
            win_pct_loss,
            cp_loss: safe_cp_loss(played.cp_loss),
        },
        severity,
    ))
}

fn safe_cp_loss(value: f64) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    value.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

fn position_from_fen(fen: &str) -> Option<Chess> {
    let fen: Fen = fen.trim().parse().ok()?;
    fen.into_position(CastlingMode::Standard).ok()
}

fn normalize_uci(uci: &str) -> Option<String> {
    let normalized = uci.trim().to_ascii_lowercase();
    (!normalized.is_empty()).then_some(normalized)
}

fn legal_move(position: &Chess, uci: &str) -> Option<shakmaty::Move> {
    uci.parse::<UciMove>().ok()?.to_move(position).ok()
}

fn side_of(position: &Chess) -> &'static str {
    match position.turn() {
        Color::White => "w",
        Color::Black => "b",
    }
}

fn normalized_position(fen: &str) -> Option<String> {
    let mut fields = fen.split_whitespace();
    let board = fields.next()?;
    let side = fields.next()?;
    let castling = fields.next()?;
    let ep = fields.next().unwrap_or("-");
    if !matches!(side, "w" | "b") {
        return None;
    }
    // A double pawn push sets the en-passant field even when no capture is
    // possible. Keep it only when it changes the legal moves, so positions that
    // differ in a playable en-passant right are never collapsed into one.
    let position = position_from_fen(fen)?;
    let ep_key = if position
        .legal_moves()
        .iter()
        .any(|move_| move_.is_en_passant())
    {
        ep
    } else {
        "-"
    };
    Some(format!("{board}|{side}|{castling}|{ep_key}"))
}

fn pv_is_legal(fen: &str, pv: &[String]) -> bool {
    let Some(mut position) = position_from_fen(fen) else {
        return false;
    };
    for uci in pv {
        let Some(move_) = legal_move(&position, uci) else {
            return false;
        };
        position.play_unchecked(move_);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::types::{
        Accuracy, Classification, MoveAnalysis, Phase, PhaseAccuracy, PlayedMove, PositionAnalysis,
    };
    use shakmaty::{Color as ShColor, san::SanPlus, uci::UciMove as ShUciMove};

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const MATE_IN_ONE: &str = "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1";

    struct Step {
        played: &'static str,
        best: &'static str,
        pv: &'static [&'static str],
        pre_cp: i32,
        post_cp: i32,
        classification: Classification,
        win_pct_loss: f64,
    }

    fn review(start_fen: &str, steps: &[Step]) -> ReviewResult {
        let mut position: Chess = position_from_fen(start_fen).expect("fixture FEN");
        let mut positions = Vec::with_capacity(steps.len() + 1);
        let mut moves = Vec::with_capacity(steps.len());
        for (index, step) in steps.iter().enumerate() {
            let ply = index + 1;
            let pre_fen = crate::review::core::fen(&position);
            positions.push(PositionAnalysis {
                ply: ply - 1,
                fen: pre_fen.clone(),
                phase: Phase::Opening,
                depth: 12,
                cp: step.pre_cp,
                win_pct: 50.0,
                pv: step
                    .pv
                    .iter()
                    .map(|uci| uci.parse().expect("fixture UCI"))
                    .collect(),
                lines: Vec::new(),
                search: None,
                triage_lines: None,
                evidence: None,
            });
            let move_ = step
                .played
                .parse::<ShUciMove>()
                .unwrap_or_else(|error| panic!("fixture UCI {}: {error}", step.played))
                .to_move(&position)
                .unwrap_or_else(|error| {
                    panic!(
                        "fixture legal move {} at ply {ply}: {error} (fen {})",
                        step.played,
                        crate::review::core::fen(&position)
                    )
                });
            let side = if position.turn() == ShColor::White {
                "w"
            } else {
                "b"
            };
            let san = SanPlus::from_move(position.clone(), move_).to_string();
            position.play_unchecked(move_);
            moves.push(MoveAnalysis {
                played: PlayedMove {
                    ply,
                    color: side.to_owned(),
                    san,
                    uci: step.played.parse().expect("fixture UCI"),
                    fen_before: pre_fen,
                },
                classification: step.classification,
                win_pct_before: 50.0,
                win_pct_after: 50.0,
                win_pct_loss: step.win_pct_loss,
                cp_loss: (step.pre_cp + step.post_cp) as f64,
                best_uci: Some(step.best.to_owned()),
                is_book: false,
                eco: None,
                decision_evidence: None,
                critical_verification: None,
            });
        }
        positions.push(PositionAnalysis {
            ply: steps.len(),
            fen: crate::review::core::fen(&position),
            phase: Phase::Opening,
            depth: 12,
            cp: steps.last().map_or(0, |step| step.post_cp),
            win_pct: 50.0,
            pv: Vec::new(),
            lines: Vec::new(),
            search: None,
            triage_lines: None,
            evidence: None,
        });
        let accuracy = Accuracy {
            white: 100.0,
            black: 100.0,
        };
        ReviewResult {
            positions,
            moves,
            accuracy_model: "test".to_owned(),
            accuracy: accuracy.clone(),
            accuracy_by_phase: PhaseAccuracy {
                opening: accuracy.clone(),
                middlegame: accuracy.clone(),
                endgame: accuracy,
            },
        }
    }

    fn challenge(best_uci: &str, best_cp: i32) -> TrainingChallenge {
        TrainingChallenge {
            ply: 1,
            pre_fen: START.to_owned(),
            side: "w".to_owned(),
            played_uci: "e2e3".to_owned(),
            played_san: "e3".to_owned(),
            best_uci: best_uci.to_owned(),
            best_pv: vec![best_uci.to_owned()],
            best_cp,
            win_pct_loss: 5.0,
            cp_loss: 30,
        }
    }

    type Case<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a [&'a str],
        i32,
        i32,
        Classification,
        f64,
    );

    /// Builds a result from independent pre-move positions, each occupying its
    /// own pre/post pair so callers can vary FEN and evaluation freely.
    fn result_from_positions(cases: &[Case<'_>]) -> ReviewResult {
        let mut positions = Vec::new();
        let mut moves = Vec::new();
        for (index, (fen, played, best, pv, pre_cp, post_cp, classification, loss)) in
            cases.iter().enumerate()
        {
            let ply = 2 * index + 1;
            let position = position_from_fen(fen).expect("fixture FEN");
            let played_move = played
                .parse::<ShUciMove>()
                .unwrap_or_else(|error| panic!("fixture UCI {played}: {error}"))
                .to_move(&position)
                .unwrap_or_else(|error| panic!("fixture legal move {played}: {error}"));
            let side = if position.turn() == ShColor::White {
                "w"
            } else {
                "b"
            };
            let san = SanPlus::from_move(position.clone(), played_move).to_string();
            let mut after = position;
            after.play_unchecked(played_move);
            positions.push(PositionAnalysis {
                ply: ply - 1,
                fen: (*fen).to_owned(),
                phase: Phase::Opening,
                depth: 12,
                cp: *pre_cp,
                win_pct: 50.0,
                pv: pv
                    .iter()
                    .map(|uci| uci.parse().expect("fixture UCI"))
                    .collect(),
                lines: Vec::new(),
                search: None,
                triage_lines: None,
                evidence: None,
            });
            moves.push(MoveAnalysis {
                played: PlayedMove {
                    ply,
                    color: side.to_owned(),
                    san,
                    uci: played.parse().expect("fixture UCI"),
                    fen_before: (*fen).to_owned(),
                },
                classification: *classification,
                win_pct_before: 50.0,
                win_pct_after: 50.0,
                win_pct_loss: *loss,
                cp_loss: 100.0,
                best_uci: Some((*best).to_owned()),
                is_book: false,
                eco: None,
                decision_evidence: None,
                critical_verification: None,
            });
            positions.push(PositionAnalysis {
                ply,
                fen: crate::review::core::fen(&after),
                phase: Phase::Opening,
                depth: 12,
                cp: *post_cp,
                win_pct: 50.0,
                pv: Vec::new(),
                lines: Vec::new(),
                search: None,
                triage_lines: None,
                evidence: None,
            });
        }
        let accuracy = Accuracy {
            white: 100.0,
            black: 100.0,
        };
        ReviewResult {
            positions,
            moves,
            accuracy_model: "test".to_owned(),
            accuracy: accuracy.clone(),
            accuracy_by_phase: PhaseAccuracy {
                opening: accuracy.clone(),
                middlegame: accuracy.clone(),
                endgame: accuracy,
            },
        }
    }

    fn exercise() -> ReviewResult {
        review(
            START,
            &[
                Step {
                    played: "e2e4",
                    best: "e2e4",
                    pv: &["e2e4", "e7e5"],
                    pre_cp: 20,
                    post_cp: -20,
                    classification: Classification::Bom,
                    win_pct_loss: 0.0,
                },
                Step {
                    played: "e7e5",
                    best: "e7e5",
                    pv: &["e7e5", "g1f3"],
                    pre_cp: -20,
                    post_cp: 20,
                    classification: Classification::Bom,
                    win_pct_loss: 0.0,
                },
                Step {
                    played: "f2f3",
                    best: "d2d4",
                    pv: &["d2d4", "d7d5"],
                    pre_cp: 30,
                    post_cp: 160,
                    classification: Classification::Erro,
                    win_pct_loss: 12.0,
                },
                Step {
                    played: "d7d6",
                    best: "g8f6",
                    pv: &["g8f6", "f1c4"],
                    pre_cp: 160,
                    post_cp: 200,
                    classification: Classification::Blunder,
                    win_pct_loss: 14.0,
                },
            ],
        )
    }

    #[test]
    fn selects_only_meaningful_mistakes_in_severity_order() {
        let result = exercise();
        let selected = select(&result, None, 5);
        assert_eq!(selected.len(), 2);
        assert_eq!((selected[0].ply, selected[0].side.as_str()), (4, "b"));
        assert_eq!((selected[1].ply, selected[1].side.as_str()), (3, "w"));
        assert!(selected[0].win_pct_loss >= selected[1].win_pct_loss);
        assert_eq!(selected[0].played_uci, "d7d6");
        assert_eq!(selected[0].best_uci, "g8f6");
        assert_eq!(selected[0].best_pv, vec!["g8f6", "f1c4"]);
        assert_eq!(selected[0].cp_loss, 360);
        assert_eq!(selected[0].played_san, "d6");
        assert_eq!(selected[1].best_uci, "d2d4");
    }

    #[test]
    fn side_filter_and_limit_are_honored() {
        let result = exercise();
        let white = select(&result, Some("w"), 5);
        assert_eq!(white.len(), 1);
        assert_eq!(white[0].side, "w");
        assert_eq!(white[0].ply, 3);
        assert_eq!(select(&result, Some("B"), 5)[0].side, "b");
        assert_eq!(select(&result, Some("black"), 5).len(), 1);
        assert!(select(&result, Some("draw"), 5).is_empty());
        assert!(select(&result, None, 0).is_empty());
        assert_eq!(select(&result, None, 1).len(), 1);
    }

    #[test]
    fn pre_fen_matches_ply_color_and_board() {
        let result = exercise();
        let challenge = &select(&result, None, 5)[0];
        let position = position_from_fen(&challenge.pre_fen).expect("valid pre FEN");
        assert_eq!(position.turn(), shakmaty::Color::Black);
        assert_eq!(side_of(&position), challenge.side);
        assert_eq!(challenge.ply, 4);
        assert!(legal_move(&position, &challenge.played_uci).is_some());
        assert!(legal_move(&position, &challenge.best_uci).is_some());
    }

    #[test]
    fn skips_missing_mismatched_and_malformed_data() {
        let mut result = exercise();
        result.moves[2].best_uci = None;
        result.moves[3].played.uci = "e2e5".parse().expect("UCI");
        let mut pv = exercise();
        pv.positions[2].pv = vec!["e2e4".parse().expect("UCI")];
        let mut corrupt = exercise();
        corrupt.positions[2].fen = "not a fen".to_owned();
        corrupt.positions[3].fen = "not a fen".to_owned();
        let mut wrong_color = exercise();
        wrong_color.moves[2].played.color = "x".to_owned();
        wrong_color.moves[3].played.color = "x".to_owned();
        let mut wrong_fen = exercise();
        wrong_fen.moves[2].played.fen_before = START.to_owned();
        wrong_fen.moves[3].played.fen_before = START.to_owned();
        assert!(select(&result, None, 5).is_empty());
        assert_eq!(select(&pv, None, 5).len(), 1);
        assert!(select(&corrupt, None, 5).is_empty());
        assert!(select(&wrong_color, None, 5).is_empty());
        assert!(select(&wrong_fen, None, 5).is_empty());
        let mut wrong_post = exercise();
        wrong_post.positions[3].fen = START.to_owned();
        assert!(select(&wrong_post, None, 5).is_empty());
    }

    #[test]
    fn skips_illegal_and_incomplete_pv() {
        let mut result = exercise();
        result.moves[2].played.uci = "a1a5".parse().expect("UCI");
        assert_eq!(select(&result, None, 5).len(), 1);
        let mut illegal_pv = exercise();
        illegal_pv.positions[2].pv =
            vec!["d2d4".parse().expect("UCI"), "d7d1".parse().expect("UCI")];
        assert_eq!(select(&illegal_pv, None, 5).len(), 1);
        let mut empty_pv = exercise();
        empty_pv.positions[2].pv.clear();
        assert_eq!(select(&empty_pv, None, 5).len(), 1);
    }

    #[test]
    fn deduplicates_normalized_positions() {
        let mut result = exercise();
        let fen = result.positions[2].fen.clone();
        let mut fields: Vec<_> = fen.split_whitespace().collect();
        fields[5] = "7";
        let altered = fields.join(" ");
        result.positions[2].fen = altered.clone();
        result.moves[2].played.fen_before = altered.clone();
        result.positions[4].fen = altered;
        result.positions[4].pv = result.positions[2].pv.clone();
        result.positions[4].cp = result.positions[2].cp;
        let mut duplicate = result.moves[2].clone();
        duplicate.played.ply = 5;
        duplicate.win_pct_loss = 99.0;
        result.moves.push(duplicate);
        result.positions.push(result.positions[3].clone());
        let selected = select(&result, None, 5);
        let kept: Vec<_> = selected.iter().filter(|c| c.best_uci == "d2d4").collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].win_pct_loss, 99.0);
    }

    #[test]
    fn selects_missed_forced_mate_and_feeds_back_mate_attempts() {
        let result = review(
            MATE_IN_ONE,
            &[Step {
                played: "a1a2",
                best: "a1a8",
                pv: &["a1a8"],
                pre_cp: 99_999,
                post_cp: 0,
                classification: Classification::Blunder,
                win_pct_loss: 45.0,
            }],
        );
        let challenge = select(&result, None, 5)
            .into_iter()
            .next()
            .expect("mate challenge");
        assert_eq!(challenge.best_cp, 99_999);
        let missed = evaluate_attempt(&challenge, "a1a2", 0);
        assert!(!missed.success);
        assert!(missed.message.contains("mate"));
        assert!(!missed.message.contains("a1a8"));
        let exact = evaluate_attempt(&challenge, "A1A8", -99_999);
        assert!(exact.success);
        assert!(!exact.message.contains("a1a8"));
        let wrong = evaluate_attempt(&challenge, "a1a3", 0);
        assert!(!wrong.success);
    }

    #[test]
    fn equivalent_alternatives_succeed_but_weaker_moves_do_not() {
        let challenge = TrainingChallenge {
            ply: 1,
            pre_fen: START.to_owned(),
            side: "w".to_owned(),
            played_uci: "e2e3".to_owned(),
            played_san: "e3".to_owned(),
            best_uci: "e2e4".to_owned(),
            best_pv: vec!["e2e4".to_owned(), "e7e5".to_owned()],
            best_cp: 40,
            win_pct_loss: 5.0,
            cp_loss: 30,
        };
        assert!(evaluate_attempt(&challenge, "d2d4", -35).success);
        assert!(evaluate_attempt(&challenge, "e2e4", -40).success);
        assert!(!evaluate_attempt(&challenge, "f2f3", 25).success);
        assert!(!evaluate_attempt(&challenge, "e2e5", 0).success);
        assert!(!evaluate_attempt(&challenge, "a1a5", 0).success);
        assert!(
            !evaluate_attempt(&challenge, "d2d4", -40)
                .message
                .contains("d2d4")
        );
    }

    #[test]
    fn winning_and_losing_positions_do_not_succeed_by_win_pct_saturation() {
        let winning = challenge("e2e4", 900);
        assert!(!evaluate_attempt(&winning, "d2d4", -700).success);
        assert!(evaluate_attempt(&winning, "d2d4", -880).success);

        let losing = challenge("e2e4", -800);
        assert!(!evaluate_attempt(&losing, "d2d4", 1000).success);
        assert!(evaluate_attempt(&losing, "d2d4", 790).success);
    }

    #[test]
    fn losing_mate_is_not_a_successful_alternative() {
        let challenge = challenge("e2e4", -99_000);
        assert!(!evaluate_attempt(&challenge, "d2d4", 99_500).success);
        assert!(evaluate_attempt(&challenge, "d2d4", 98_000).success);
    }

    #[test]
    fn escaping_a_forced_losing_mate_succeeds() {
        // A stale mate evaluation must not punish a move that improves the
        // outcome. A draw (after_cp 0, as reported for a stalemate) and any
        // score no longer reported as mate escape the mate; a faster mate for
        // us is still a failure.
        let challenge = challenge("e2e4", -99_000);
        let draw = evaluate_attempt(&challenge, "d2d4", 0);
        assert!(draw.success, "escaping to a draw was rejected: {draw:?}");
        assert!(!draw.message.is_empty());
        assert!(
            !draw.message.contains("e2e4"),
            "feedback spoils the best move: {}",
            draw.message
        );
        let non_mate = evaluate_attempt(&challenge, "d2d4", 5_000);
        assert!(
            non_mate.success,
            "escaping to a non-mate score was rejected: {non_mate:?}"
        );
        // Turning the tables is the best possible escape.
        assert!(evaluate_attempt(&challenge, "d2d4", 99_000).success);
        // The mate comparisons still separate resisting longer from hastening.
        assert!(evaluate_attempt(&challenge, "d2d4", 98_000).success);
        assert!(!evaluate_attempt(&challenge, "d2d4", 99_900).success);
    }

    #[test]
    fn drawing_instead_of_a_forced_winning_mate_still_fails() {
        let mate = TrainingChallenge {
            pre_fen: MATE_IN_ONE.to_owned(),
            ..challenge("a1a8", 99_999)
        };
        let draw = evaluate_attempt(&mate, "a1a3", 0);
        assert!(
            !draw.success,
            "a draw must not satisfy a forced winning mate: {draw:?}"
        );
        assert!(draw.message.contains("mate"));
        assert!(
            !draw.message.contains("a1a8"),
            "feedback spoils the best move: {}",
            draw.message
        );
    }

    #[test]
    fn safe_cp_loss_converts_floats_without_panicking() {
        assert_eq!(safe_cp_loss(199.7), 200);
        assert_eq!(safe_cp_loss(f64::NAN), 0);
        assert_eq!(safe_cp_loss(f64::INFINITY), 0);
        assert_eq!(safe_cp_loss(f64::NEG_INFINITY), 0);
        assert_eq!(safe_cp_loss(f64::from(i32::MAX) * 4.0), i32::MAX);
    }

    #[test]
    fn challenge_json_uses_camel_case_contract() {
        let challenge = TrainingChallenge {
            ply: 2,
            pre_fen: START.to_owned(),
            side: "w".to_owned(),
            played_uci: "e2e3".to_owned(),
            played_san: "e3".to_owned(),
            best_uci: "e2e4".to_owned(),
            best_pv: vec!["e2e4".to_owned()],
            best_cp: 42,
            win_pct_loss: 3.5,
            cp_loss: 20,
        };
        let json = serde_json::to_value(&challenge).expect("serialize challenge");
        assert_eq!(json["playedUci"], "e2e3");
        assert_eq!(json["bestPv"][0], "e2e4");
        assert_eq!(json["winPctLoss"], 3.5);
        let decoded: TrainingChallenge = serde_json::from_value(json).expect("decode challenge");
        assert_eq!(decoded, challenge);
    }

    #[test]
    fn normalization_preserves_relevant_en_passant_rights() {
        const WITH_EP: &str = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3";
        const WITHOUT_EP: &str = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq - 0 3";
        const IRRELEVANT_EP: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1";
        const PLAIN: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
        assert!(
            position_from_fen(WITH_EP)
                .expect("ep FEN")
                .legal_moves()
                .iter()
                .any(|move_| move_.is_en_passant())
        );
        assert_ne!(
            normalized_position(WITH_EP),
            normalized_position(WITHOUT_EP)
        );
        // An en-passant square with no adjacent capturing pawn changes nothing.
        assert_eq!(
            normalized_position(IRRELEVANT_EP),
            normalized_position(PLAIN)
        );
    }

    #[test]
    fn select_keeps_positions_that_differ_by_playable_en_passant() {
        const WITH_EP: &str = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3";
        const WITHOUT_EP: &str = "rnbqkbnr/ppp1pppp/8/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq - 0 3";
        let result = result_from_positions(&[
            (
                WITH_EP,
                "e5d6",
                "e5e6",
                &["e5e6"],
                20,
                -100,
                Classification::Blunder,
                30.0,
            ),
            (
                WITHOUT_EP,
                "e5e6",
                "d2d4",
                &["d2d4"],
                30,
                -50,
                Classification::Erro,
                10.0,
            ),
        ]);
        let selected = select(&result, None, 5);
        assert_eq!(selected.len(), 2);
        assert!(
            selected
                .iter()
                .any(|challenge| challenge.played_uci == "e5d6")
        );
        assert!(
            selected
                .iter()
                .any(|challenge| challenge.played_uci == "e5e6")
        );
    }

    #[test]
    fn exact_best_is_rejected_when_engine_contradicts_it() {
        let best = challenge("e2e4", 900);
        assert!(!evaluate_attempt(&best, "e2e4", 800).success);
        assert!(evaluate_attempt(&best, "e2e4", -900).success);
        let mate = TrainingChallenge {
            pre_fen: MATE_IN_ONE.to_owned(),
            ..challenge("a1a8", 99_999)
        };
        assert!(!evaluate_attempt(&mate, "a1a8", 99_999).success);
        assert!(evaluate_attempt(&mate, "a1a8", -99_999).success);
    }

    #[test]
    fn winning_mate_distance_is_compared_with_ply_offset() {
        let mate = TrainingChallenge {
            pre_fen: MATE_IN_ONE.to_owned(),
            ..challenge("a1a8", 99_999)
        };
        // Mate delivered (one ply closer) and an equally fast mate both succeed.
        assert!(evaluate_attempt(&mate, "a1a3", -100_000).success);
        assert!(evaluate_attempt(&mate, "a1a3", -99_999).success);
        // A mate two moves slower, or any non-mate score, is not equivalent.
        assert!(!evaluate_attempt(&mate, "a1a3", -99_998).success);
        assert!(!evaluate_attempt(&mate, "a1a3", -89_999).success);
    }

    #[test]
    fn defensive_mate_distance_is_compared() {
        let lost = challenge("e2e4", -99_000);
        assert!(evaluate_attempt(&lost, "d2d4", 99_001).success);
        assert!(!evaluate_attempt(&lost, "d2d4", 99_500).success);
        assert!(evaluate_attempt(&lost, "d2d4", -99_999).success);
    }

    #[test]
    fn throwing_away_a_forced_mate_is_a_missed_mate() {
        const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let result = result_from_positions(&[(
            START_FEN,
            "e2e3",
            "e2e4",
            &["e2e4"],
            99_000,
            99_000,
            Classification::Bom,
            0.0,
        )]);
        let selected = select(&result, None, 5);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].best_cp, 99_000);
    }

    #[test]
    fn selects_defensive_mistakes_in_lost_positions() {
        const LOST: &str = "6k1/5ppp/8/8/8/8/8/R5K1 b - - 0 1";
        let result = result_from_positions(&[(
            LOST,
            "g8h8",
            "f7f6",
            &["f7f6"],
            -99_990,
            99_998,
            Classification::Blunder,
            0.0,
        )]);
        let selected = select(&result, None, 5);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].best_cp, -99_990);
        assert_eq!(selected[0].side, "b");
        assert_eq!(selected[0].best_pv, vec!["f7f6"]);
    }

    fn scores(attempt: i32, best: i32, played: Option<i32>) -> MoveScores {
        MoveScores {
            attempt,
            best,
            played,
        }
    }

    #[test]
    fn grading_accepts_the_best_move_whatever_the_scores() {
        let challenge = challenge("e2e4", 40);
        // Same search: the best move is accepted even if its line scored lower.
        let feedback = grade_attempt(&challenge, "e2e4", scores(-500, 40, Some(0)));
        assert_eq!(feedback.grade, Grade::Best);
        assert!(feedback.success);
    }

    #[test]
    fn grading_rejects_the_game_move_and_illegal_moves() {
        let challenge = challenge("e2e4", 40);
        let played = grade_attempt(&challenge, "e2e3", scores(40, 40, Some(40)));
        assert_eq!(played.grade, Grade::Miss);
        assert!(played.message.contains("partida"));
        assert_eq!(
            grade_attempt(&challenge, "e2e5", scores(40, 40, None)).grade,
            Grade::Miss
        );
    }

    #[test]
    fn grading_uses_a_fifty_centipawn_margin_from_the_same_search() {
        let challenge = challenge("e2e4", 40);
        assert_eq!(
            grade_attempt(&challenge, "d2d4", scores(-10, 40, Some(-200))).grade,
            Grade::Equivalent
        );
        assert_eq!(
            grade_attempt(&challenge, "d2d4", scores(-11, 40, None)).grade,
            Grade::Miss
        );
    }

    #[test]
    fn grading_accepts_keeping_a_decided_position_decided() {
        let challenge = challenge("e2e4", 900);
        assert_eq!(
            grade_attempt(&challenge, "d2d4", scores(520, 900, Some(100))).grade,
            Grade::Equivalent
        );
        // Dropping below the decisive threshold is not equivalent.
        assert_ne!(
            grade_attempt(&challenge, "d2d4", scores(450, 900, Some(100))).grade,
            Grade::Equivalent
        );
    }

    #[test]
    fn grading_gives_partial_credit_for_a_clear_improvement() {
        let challenge = challenge("e2e4", 300);
        let close = grade_attempt(&challenge, "d2d4", scores(150, 300, Some(-200)));
        assert_eq!(close.grade, Grade::Improvement);
        assert!(
            !close.success,
            "an improvement does not solve the challenge"
        );
        // Barely better than the game move is still a miss.
        assert_eq!(
            grade_attempt(&challenge, "d2d4", scores(-150, 300, Some(-200))).grade,
            Grade::Miss
        );
        // Without the game move's score there is no partial credit.
        assert_eq!(
            grade_attempt(&challenge, "d2d4", scores(150, 300, None)).grade,
            Grade::Miss
        );
    }

    #[test]
    fn grading_compares_mates_in_the_same_search() {
        let challenge = challenge("e2e4", MATE_VALUE - 3);
        // Mate in 3 moves vs mate in 4: one move of slack.
        assert_eq!(
            grade_attempt(
                &challenge,
                "d2d4",
                scores(MATE_VALUE - 4, MATE_VALUE - 3, None)
            )
            .grade,
            Grade::Equivalent
        );
        assert_eq!(
            grade_attempt(
                &challenge,
                "d2d4",
                scores(MATE_VALUE - 7, MATE_VALUE - 3, None)
            )
            .grade,
            Grade::Miss
        );
        // Missing the mate but staying decided is partial credit, not a solve.
        let decided = grade_attempt(&challenge, "d2d4", scores(800, MATE_VALUE - 3, Some(0)));
        assert_eq!(decided.grade, Grade::Improvement);
    }

    #[test]
    fn grading_rewards_the_longest_defence() {
        let challenge = challenge("e2e4", -(MATE_VALUE - 9));
        assert_eq!(
            grade_attempt(
                &challenge,
                "d2d4",
                scores(-(MATE_VALUE - 8), -(MATE_VALUE - 9), None)
            )
            .grade,
            Grade::Equivalent
        );
        assert_eq!(
            grade_attempt(
                &challenge,
                "d2d4",
                scores(-(MATE_VALUE - 3), -(MATE_VALUE - 9), None)
            )
            .grade,
            Grade::Miss
        );
        assert_eq!(
            grade_attempt(&challenge, "d2d4", scores(-300, -(MATE_VALUE - 9), None)).grade,
            Grade::Equivalent
        );
    }
}
