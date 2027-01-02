//! "Find the best move" intents: challenge selection, attempts scored by a
//! forced live search on the active review's session, reveal and summary.
//!
//! Training never mutates the review it trains: it reads the review's
//! game and result, keeps its own board presentation and only borrows the
//! review's engine session for its searches. Leaving training drops its
//! state and lets the regular live search resume.
use super::*;
use crate::{
    bridge::{BackendError, Command},
    features::training::{
        AnimationKind, GATE_INCOMPLETE, GATE_INVALID, INTRO_SECONDS, MAX_CHALLENGES, Outcome,
        Phase, REVEAL_SECONDS, TERMINAL_MATE_CP, Training, build_animation, choose_focus,
        follow_flip, same_board, san_pv, side_filter, side_label,
    },
};
use engineroom_backend::review::{
    training::{
        AttemptFeedback, Grade, MoveScores, TrainingChallenge, evaluate_attempt, grade_attempt,
        select,
    },
    types::{FocusSide, LearningFocus, LiveRequest, LiveSettings, PositionAnalysis},
};
use shakmaty::{CastlingMode, EnPassantMode, Move, fen::Fen, san::SanPlus, uci::UciMove};

impl State {
    /// Whether a training run owns the visible review board and its input.
    pub(crate) fn training_active(&self) -> bool {
        self.page == Page::Review && self.training.is_active()
    }

    // -- Learning focus ------------------------------------------------------

    /// Player whose moves the critical list, training and Luau exports use.
    pub fn focus(&self) -> LearningFocus {
        self.data().focus
    }

    fn set_focus(&mut self, focus: LearningFocus) {
        self.workspace.update_data(|data| {
            let changed = data.focus != focus;
            data.focus = focus;
            ((), changed)
        });
    }

    /// Explicitly chooses the player whose moves drive moments and training.
    pub fn choose_player(&mut self, side: FocusSide) {
        let mut focus = self.focus();
        choose_focus(&mut focus, side);
        self.set_focus(focus);
    }

    /// Before the player is known the board-bottom colour is only a
    /// suggestion, so it follows a review board flip.
    pub(super) fn follow_review_flip(&mut self) {
        let flipped = self.data().board.flipped;
        let mut focus = self.focus();
        follow_flip(&mut focus, flipped);
        self.set_focus(focus);
    }

    /// Colour that played a mainline ply (one-based).
    pub fn move_side(&self, ply: usize) -> FocusSide {
        self.game()
            .positions()
            .get(ply.saturating_sub(1))
            .map_or(self.focus().side, |position| {
                if position.turn().is_white() {
                    FocusSide::White
                } else {
                    FocusSide::Black
                }
            })
    }

    // -- Board reads ----------------------------------------------------------

    /// Board shown while training: the base of a running animation, a legal
    /// state along the revealed best line, or the challenge position.
    pub fn board_position(&self) -> &Chess {
        if !self.training_active() {
            return self.position();
        }
        if let Some(animation) = &self.training.animation {
            return &animation.base;
        }
        if self.training.phase == Phase::Revealed
            && let Some(position) = self.training.pv_positions.get(self.training.pv_cursor)
        {
            return position;
        }
        self.training.position().unwrap_or_else(|| self.position())
    }

    /// While training only the player's own move (or the revealed line move)
    /// is highlighted; the game's real move stays hidden.
    pub fn board_last_move(&self) -> Option<(usize, usize)> {
        if self.training.phase == Phase::Revealed && self.training.pv_cursor > 0 {
            let challenge = self.training.challenge()?;
            let uci = challenge.best_pv.get(self.training.pv_cursor - 1)?;
            let before = self
                .training
                .pv_positions
                .get(self.training.pv_cursor - 1)?;
            let m = uci.parse::<UciMove>().ok()?.to_move(before).ok()?;
            return Some(review_data::squares(m));
        }
        let position = self.training.position()?;
        self.training
            .attempt_uci
            .as_deref()
            .and_then(|uci| uci.parse::<UciMove>().ok())
            .and_then(|uci| uci.to_move(position).ok())
            .map(review_data::squares)
    }

    /// Whether engine lines, arrows, evaluations and review panels are hidden.
    #[cfg(test)]
    pub fn concealed(&self) -> bool {
        self.training_active() && self.training.concealed()
    }

    /// Settles a running intro/reveal animation immediately. The committed
    /// state is already in place, so this only removes the transition.
    pub fn finish_training_animation(&mut self) {
        self.training.animation = None;
    }

    /// Side counts `[pending, skipped, revealed, solved]` for the summary.
    #[must_use]
    pub fn side_counts(&self) -> [[usize; 4]; 2] {
        self.training.side_counts()
    }

    // -- Live engine ----------------------------------------------------------

    /// Invalidates the review session's live request so a late training
    /// search is rejected, and cancels it on the engine.
    fn invalidate_training_live(&mut self) {
        let mut id = None;
        let mut request_id = 0;
        let completed = self.data().result().is_some();
        self.workspace.update_live(|data| {
            id = data.session.id().map(str::to_owned);
            request_id = data.session.invalidate_live();
            data.live_key = None;
            data.live_running = false;
            data.live_error = None;
        });
        self.training.request_fen = None;
        self.training.started_at = None;
        // A live search only ever runs after the review completed; cancelling
        // a running review would park the session behind its acknowledgement.
        if completed && let (Some(id), Some(bridge)) = (id, &self.bridge) {
            let _ = bridge.send(Command::CancelLive { id, request_id });
        }
    }

    /// Routes a training search result before the regular live routing.
    /// Returns `true` when the envelope belonged to the training search.
    pub(super) fn route_training_envelope(
        &mut self,
        envelope: &engineroom_backend::review::types::Envelope,
    ) -> bool {
        use engineroom_backend::review::types::Event;
        if !self.training.is_evaluating() {
            return false;
        }
        let Some(key) = self.training.key else {
            return false;
        };
        let accepted = match &envelope.event {
            Event::LiveCompleted { analysis, .. } if self.training.matches_fen(&analysis.fen) => {
                true
            }
            Event::Error { fen: Some(_), .. } => true,
            _ => false,
        };
        if !accepted {
            return false;
        }
        let Some(entry) = self
            .workspace
            .active_review_mut()
            .filter(|entry| entry.key == key)
        else {
            return false;
        };
        if entry.data.session.id() != Some(envelope.session_id.as_str())
            || !entry.data.session.accepts(
                &envelope.session_id,
                envelope.sequence,
                envelope.request_id,
            )
        {
            return false;
        }
        match &envelope.event {
            Event::LiveCompleted { analysis, .. } => self.training_live_completed(analysis.clone()),
            Event::Error { error, .. } => self.training_engine_error(error.to_string()),
            _ => {}
        }
        true
    }

    /// A failed or closed session while scoring turns into retryable feedback.
    pub(super) fn sync_training_errors(&mut self) {
        if !self.training.is_evaluating() {
            return;
        }
        let data = self.data();
        let error = data
            .live_error
            .clone()
            .or_else(|| data.bridge_error.clone());
        if let Some(error) = error {
            self.workspace.update_live(|data| data.live_error = None);
            self.training_engine_error(error);
        }
    }

    /// Advances animations and the engine watchdog on the frame clock.
    /// Returns whether a frame must be drawn.
    pub(super) fn tick_training(&mut self, now: f64) -> bool {
        let animating = self.training.animation_running();
        if self
            .training
            .animation
            .as_ref()
            .is_some_and(|animation| now - animation.started_at >= animation.duration)
        {
            self.training.animation = None;
        }
        if self.training.is_evaluating()
            && let Some(started) = self.training.started_at
        {
            let limit = self.preferences.search_seconds.saturating_mul(3).max(12) as f64;
            if now - started > limit {
                self.training_engine_error("O motor não respondeu a tempo.".into());
                return true;
            }
        }
        animating
    }

    // -- Lifecycle ------------------------------------------------------------

    /// Enters challenge mode from the active review for the selected player.
    pub fn start_training(&mut self) {
        self.exit_training();
        let Some(key) = self.workspace.active else {
            return;
        };
        self.invalidate_training_live();
        self.review.playing = false;
        self.review.settings_open = false;
        self.review.export_open = false;
        let focus = self.focus();
        self.training.key = Some(key);
        // Train on the pre-move board with the chosen player at the bottom.
        self.training.board.flipped = focus.side == FocusSide::Black;
        let Some(result) = self.data().result().as_ref() else {
            self.training.phase = Phase::Gate;
            self.training.message = Some(GATE_INCOMPLETE.into());
            return;
        };
        let challenges = select(result, Some(side_filter(focus.side)), MAX_CHALLENGES);
        if challenges.is_empty() {
            self.training.phase = Phase::Gate;
            self.training.message = Some(format!(
                "Não há erros ou oportunidades relevantes nos lances das {} desta partida.",
                side_label(focus.side)
            ));
            return;
        }
        self.training.outcomes = vec![Outcome::Pending; challenges.len()];
        self.training.challenges = challenges;
        self.training.index = 0;
        self.load_training_challenge();
    }

    /// Explicitly switches to the opposite player and starts their training.
    pub fn start_training_opposite(&mut self) {
        self.choose_player(self.focus().side.opposite());
        self.start_training();
    }

    /// Rebuilds the challenge list from scratch after the focus changes.
    pub fn retrain_side(&mut self) {
        if self.training.is_active() {
            self.start_training();
        }
    }

    /// Ends challenge mode. The review was never changed, so only the live
    /// search is invalidated for the regular review search to resume.
    pub fn exit_training(&mut self) {
        if !self.training.is_active() {
            return;
        }
        let owner_visible = self.training.key == self.workspace.active;
        if owner_visible {
            self.invalidate_training_live();
        }
        self.training = Training::default();
    }

    /// Opens a challenge's original moment in the review.
    pub fn open_challenge_in_review(&mut self, index: usize) {
        let ply = self
            .training
            .challenges
            .get(index)
            .map(|challenge| challenge.ply);
        self.exit_training();
        if let Some(ply) = ply {
            self.workspace.update_data(|data| {
                let changed = data.active_variation.is_some();
                data.active_variation = None;
                ((), changed)
            });
            self.go_to(ply);
            self.set_review_tab(ReviewTab::Moves);
        }
    }

    // -- Challenge ------------------------------------------------------------

    /// The exact mainline move before the challenged ply. Its origin is the
    /// board at the start of the entry animation and its SAN the only
    /// "previous move" copy. A first ply or setup FEN has none.
    fn training_intro_source(
        &self,
        challenge: &TrainingChallenge,
        pre: &Chess,
    ) -> Option<(Chess, Move, String)> {
        let ply = challenge.ply;
        if ply < 2 {
            return None;
        }
        let result = self.data().result().as_ref()?;
        let base: Chess = result
            .positions
            .get(ply - 2)?
            .fen
            .trim()
            .parse::<Fen>()
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()?;
        let played = result.moves.get(ply - 2)?;
        let m = played.played.uci.uci().to_move(&base).ok()?;
        let mut after = base.clone();
        after.play_unchecked(m);
        if !same_board(&after, pre) {
            return None;
        }
        let san = played.played.san.trim().to_owned();
        (!san.is_empty()).then_some((base, m, san))
    }

    fn load_training_challenge(&mut self) {
        let Some(challenge) = self.training.challenge().cloned() else {
            return;
        };
        let parsed: Option<Chess> = challenge
            .pre_fen
            .trim()
            .parse::<Fen>()
            .ok()
            .and_then(|fen| fen.into_position(CastlingMode::Standard).ok());
        let Some(position) = parsed else {
            self.training.position = None;
            self.training.phase = Phase::Gate;
            self.training.message = Some(GATE_INVALID.into());
            return;
        };
        let training = &mut self.training;
        training.position = Some(position.clone());
        training.phase = Phase::Concealed;
        training.message = None;
        training.feedback = None;
        training.attempt_uci = None;
        training.attempt_san = None;
        training.terminal = false;
        training.started_at = None;
        training.best_san = None;
        training.pv_san = None;
        training.engine_error = false;
        training.pv_positions.clear();
        training.pv_cursor = 0;
        training.animation = None;
        training.preceding_san = None;
        training.board.selected_square = None;
        training.board.promotion = None;

        // Begin from the position before the opponent's preceding move and
        // glide that piece into the challenge. Reduced motion skips it.
        if let Some((base, m, san)) = self.training_intro_source(&challenge, &position) {
            self.training.preceding_san = Some(san);
            if !self.preferences.reduced_motion {
                self.training.animation = build_animation(
                    &base,
                    m,
                    AnimationKind::Intro,
                    self.review.clock,
                    INTRO_SECONDS,
                );
            }
        }
    }

    /// Routes a board square press to attempt selection while training.
    pub(super) fn training_click_square(&mut self, index: usize) {
        if self.training.board.promotion.is_some() || self.training.intro_running() {
            return;
        }
        if !self.training.can_attempt() {
            return;
        }
        let Some(position) = self.training.position.clone() else {
            return;
        };
        let target = Square::new((index ^ 56) as u32);
        if let Some(from) = self.training.board.selected_square {
            let source = Square::new((from ^ 56) as u32);
            let m = position
                .legal_moves()
                .into_iter()
                .find(|m| m.from() == Some(source) && review_data::squares(*m).1 == index);
            if let Some(m) = m {
                if m.promotion().is_some() {
                    self.training.board.promotion = Some((from, index));
                    self.training.board.selected_square = None;
                    return;
                }
                let uci = m.to_uci(CastlingMode::Standard).to_string();
                self.training_attempt(&uci);
                return;
            }
        }
        self.training.board.selected_square = position
            .board()
            .piece_at(target)
            .filter(|piece| piece.color == position.turn())
            .map(|_| index);
    }

    /// Resolves a promotion choice into an attempt.
    pub(super) fn training_promote(&mut self, role: Role) {
        let Some((from, target)) = self.training.board.promotion.take() else {
            return;
        };
        if self.training.intro_running() {
            return;
        }
        let Some(position) = self.training.position.clone() else {
            return;
        };
        let source = Square::new((from ^ 56) as u32);
        if let Some(m) = position.legal_moves().into_iter().find(|m| {
            m.from() == Some(source)
                && review_data::squares(*m).1 == target
                && m.promotion() == Some(role)
        }) {
            let uci = m.to_uci(CastlingMode::Standard).to_string();
            self.training.board.selected_square = None;
            self.training_attempt(&uci);
        }
    }

    /// Scores a legal attempt from the stored result plus a fresh search of
    /// the resulting position, so any legal move is judged by the engine.
    pub fn training_attempt(&mut self, uci: &str) {
        if !self.training.can_attempt() {
            return;
        }
        let (Some(challenge), Some(position)) = (
            self.training.challenge().cloned(),
            self.training.position.clone(),
        ) else {
            return;
        };
        let Ok(parsed) = uci.parse::<UciMove>() else {
            return;
        };
        let Ok(m) = parsed.to_move(&position) else {
            return;
        };
        // A new legal attempt supersedes a terminal or failed one.
        self.training.terminal = false;
        self.training.engine_error = false;
        let attempt_uci = m.to_uci(CastlingMode::Standard).to_string();
        let san = SanPlus::from_move_and_play_unchecked(&mut position.clone(), m).to_string();
        // The attempt is scored from the challenge position itself, side by
        // side with the best and game moves in one restricted search.
        let fen = Fen::from_position(&position, EnPassantMode::Legal).to_string();
        let mut after = position;
        after.play_unchecked(m);
        self.training.attempt_uci = Some(attempt_uci.clone());
        self.training.attempt_san = Some(san);
        self.training.board.selected_square = None;
        self.training.board.promotion = None;
        self.training.feedback = None;

        // A mate or stalemate has no position to search.
        if after.legal_moves().is_empty() {
            let after_cp = if after.is_checkmate() {
                -TERMINAL_MATE_CP
            } else {
                0
            };
            let feedback = evaluate_attempt(&challenge, &attempt_uci, after_cp);
            if feedback.success {
                self.training.record(Outcome::Solved);
            }
            self.training.feedback = Some(feedback);
            self.training.terminal = true;
            self.training.phase = Phase::Feedback;
            self.invalidate_training_live();
            return;
        }

        let mut id = None;
        let mut request_id = 0;
        self.workspace.update_live(|data| {
            id = data.session.id().map(str::to_owned);
            request_id = data.session.invalidate_live();
            // A failure from an earlier request must not cancel this attempt.
            data.bridge_error = None;
            // The key names a review position; this search belongs to training.
            data.live_key = None;
            data.live_running = true;
            data.live_error = None;
        });
        self.training.request_fen = Some(fen.clone());
        self.training.started_at = Some(self.review.clock);
        self.training.phase = Phase::Evaluating;
        let (Some(id), Some(bridge)) = (id, &self.bridge) else {
            self.training_engine_error("Serviço de análise indisponível.".into());
            return;
        };
        let search_moves = comparison_moves(&attempt_uci, &challenge);
        // Scoring forces a search even when review preferences disable live
        // lines; one MultiPV line per compared move, never under two seconds
        // so short preferences do not turn the grade into noise.
        let settings = LiveSettings {
            search_seconds: self.preferences.search_seconds.max(MIN_SCORING_SECONDS) as u32,
            lines: search_moves.len() as u32,
            threads_auto: self.preferences.threads_auto,
            threads: self.preferences.threads.max(1) as u32,
            memory_mb: self.preferences.hash_mb.max(16) as u32,
            move_feedback_enabled: true,
            fast_pass: false,
        };
        let request = LiveRequest {
            fen,
            variation_node_id: None,
            source_fen: None,
            source_analysis: None,
            search_moves,
        };
        let sent = bridge.send(Command::AnalyzePosition {
            id,
            request_id,
            request,
            settings,
        });
        match sent {
            Ok(()) => {}
            Err(BackendError::Busy(_)) => {
                self.training_engine_error("Fila de análise ocupada".into());
            }
            Err(error) => self.training_engine_error(error.to_string()),
        }
    }

    /// Applies the live completion that matches the active request FEN.
    pub fn training_live_completed(&mut self, analysis: PositionAnalysis) {
        if !self.training.is_evaluating() || !self.training.matches_fen(&analysis.fen) {
            return;
        }
        let (Some(challenge), Some(attempt)) = (
            self.training.challenge().cloned(),
            self.training.attempt_uci.clone(),
        ) else {
            return;
        };
        self.training.request_fen = None;
        self.training.started_at = None;
        self.workspace.update_live(|data| data.live_running = false);
        let Some(scores) = move_scores(&analysis, &challenge, &attempt) else {
            self.training_engine_error("a análise não pontuou o seu lance".into());
            return;
        };
        let feedback = grade_attempt(&challenge, &attempt, scores);
        if feedback.success {
            self.training.record(Outcome::Solved);
        }
        self.training.feedback = Some(feedback);
        self.training.phase = Phase::Feedback;
    }

    /// Turns an engine failure into visible, retryable feedback.
    pub fn training_engine_error(&mut self, error: String) {
        if !self.training.is_active() {
            return;
        }
        // Bumping the request ID makes a late envelope fail `accepts`
        // instead of being scored, and the cancel releases the engine.
        self.invalidate_training_live();
        self.training.engine_error = true;
        let error = error.trim_end().trim_end_matches('.');
        self.training.feedback = Some(AttemptFeedback {
            success: false,
            message: format!(
                "Não foi possível avaliar o lance: {error}. Tente novamente ou revele a solução."
            ),
            grade: Grade::Miss,
        });
        self.training.phase = Phase::Feedback;
    }

    /// Clears the attempt and returns to the concealed challenge.
    pub fn training_retry(&mut self) {
        if self.training.phase != Phase::Feedback {
            return;
        }
        self.invalidate_training_live();
        self.training.feedback = None;
        self.training.engine_error = false;
        self.training.attempt_uci = None;
        self.training.attempt_san = None;
        self.training.terminal = false;
        self.training.phase = Phase::Concealed;
    }

    /// Repeats the same submitted attempt after an engine failure.
    pub fn training_reevaluate(&mut self) {
        if self.training.phase != Phase::Feedback || !self.training.engine_error {
            return;
        }
        let Some(uci) = self.training.attempt_uci.clone() else {
            return;
        };
        self.training.phase = Phase::Concealed;
        self.training_attempt(&uci);
    }

    /// Reveals the best move and its SAN line, replayed from the original
    /// challenge position. The first move is animated and committed.
    pub fn training_reveal(&mut self) {
        if !matches!(
            self.training.phase,
            Phase::Concealed | Phase::Evaluating | Phase::Feedback
        ) {
            return;
        }
        self.invalidate_training_live();
        self.training.animation = None;
        self.training.record(Outcome::Revealed);
        if let Some(challenge) = self.training.challenge().cloned() {
            let (best, pv) = san_pv(&challenge);
            self.training.best_san = Some(best);
            self.training.pv_san = Some(pv);
            let original: Option<Chess> = challenge
                .pre_fen
                .trim()
                .parse::<Fen>()
                .ok()
                .and_then(|fen| fen.into_position(CastlingMode::Standard).ok());
            let mut states = Vec::with_capacity(challenge.best_pv.len() + 1);
            if let Some(base) = original {
                states.push(base);
                for uci in &challenge.best_pv {
                    let last = states.last().expect("best-line states are built in order");
                    let Some(next) = uci
                        .parse::<UciMove>()
                        .ok()
                        .and_then(|parsed| parsed.to_move(last).ok())
                    else {
                        break;
                    };
                    let mut position = last.clone();
                    position.play_unchecked(next);
                    states.push(position);
                }
            }
            self.training.pv_positions = states;
            self.training.pv_cursor = usize::from(self.training.pv_positions.len() > 1);
            if !self.preferences.reduced_motion
                && self.training.pv_positions.len() > 1
                && let Some(m) = challenge.best_pv.first().and_then(|first| {
                    first
                        .parse::<UciMove>()
                        .ok()
                        .and_then(|parsed| parsed.to_move(&self.training.pv_positions[0]).ok())
                })
            {
                self.training.animation = build_animation(
                    &self.training.pv_positions[0],
                    m,
                    AnimationKind::Reveal,
                    self.review.clock,
                    REVEAL_SECONDS,
                );
            }
        }
        self.training.board.selected_square = None;
        self.training.board.promotion = None;
        self.training.phase = Phase::Revealed;
    }

    /// Steps forward along the revealed best line.
    pub fn training_pv_next(&mut self) {
        if self.training.phase == Phase::Revealed
            && self.training.pv_cursor + 1 < self.training.pv_positions.len()
        {
            self.training.animation = None;
            self.training.pv_cursor += 1;
        }
    }

    /// Steps back along the revealed best line.
    pub fn training_pv_previous(&mut self) {
        if self.training.phase == Phase::Revealed {
            self.training.animation = None;
            self.training.pv_cursor = self.training.pv_cursor.saturating_sub(1);
        }
    }

    /// Returns the revealed line to the original challenge position.
    pub fn training_pv_reset(&mut self) {
        if self.training.phase == Phase::Revealed {
            self.training.animation = None;
            self.training.pv_cursor = 0;
        }
    }

    /// Explicitly skips the current challenge and advances.
    pub fn training_skip(&mut self) {
        if !self.training.is_active() || matches!(self.training.phase, Phase::Summary | Phase::Gate)
        {
            return;
        }
        self.invalidate_training_live();
        self.training.record(Outcome::Skipped);
        self.advance_training();
    }

    /// Advances to the next challenge, or shows the final tally.
    pub fn training_next(&mut self) {
        if !self.training.can_skip() {
            return;
        }
        self.invalidate_training_live();
        if self.training.outcome(self.training.index) == Some(Outcome::Pending) {
            self.training.record(Outcome::Skipped);
        }
        self.advance_training();
    }

    fn advance_training(&mut self) {
        if self.training.is_last() {
            self.training.animation = None;
            self.training.phase = Phase::Summary;
            return;
        }
        self.training.index += 1;
        self.load_training_challenge();
    }
}

/// Shortest search used to grade an attempt, whatever the live preference.
const MIN_SCORING_SECONDS: usize = 2;

/// Root moves of the grading search: the attempt, the engine's best move and
/// the game move, without duplicates and in that order.
fn comparison_moves(attempt: &str, challenge: &TrainingChallenge) -> Vec<String> {
    let mut moves: Vec<String> = Vec::with_capacity(3);
    for uci in [attempt, &challenge.best_uci, &challenge.played_uci] {
        let uci = uci.trim().to_ascii_lowercase();
        if !uci.is_empty() && !moves.contains(&uci) {
            moves.push(uci);
        }
    }
    moves
}

/// Side-to-move scores of the compared root moves, read from the restricted
/// search lines. Lines are white-relative, so Black's scores are negated.
/// `None` when the search has no line for the attempt or the best move.
fn move_scores(
    analysis: &PositionAnalysis,
    challenge: &TrainingChallenge,
    attempt: &str,
) -> Option<MoveScores> {
    let white = challenge.side != "b";
    let score = |uci: &str| {
        let uci = uci.trim().to_ascii_lowercase();
        analysis
            .lines
            .iter()
            .find(|line| line.pv.first().is_some_and(|m| m.uci().to_string() == uci))
            .map(|line| {
                if white {
                    line.cp
                } else {
                    line.cp.saturating_neg()
                }
            })
    };
    Some(MoveScores {
        attempt: score(attempt)?,
        best: score(&challenge.best_uci)?,
        played: score(&challenge.played_uci),
    })
}
