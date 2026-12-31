//! "Find the best move" behaviour on the per-review workspace: selection,
//! forced live scoring through the review session, request invalidation,
//! the board guards and the entry/reveal animations. The real-Stockfish
//! cases drive the production bridge end to end.
use super::*;
use crate::{
    bridge::Bridge,
    features::training::{
        AnimationKind, MAX_CHALLENGES, Outcome, Phase, PieceMotion, build_animation, cta_label,
        eligible_count_for, focus_identity_hint, infer_chesscom_focus, suggested_focus,
    },
    fixtures,
};
use engineroom_backend::{
    db::mode::Mode,
    review::{
        engine::{Cancellation, EngineFactory, EnginePort, Task},
        repository::Repository,
        training::{Grade, TrainingChallenge},
        types::{
            Classification, Envelope, Event, FocusIdentity, FocusSide, LearningFocus,
            PositionAnalysis, RawPosition, Result, ReviewError, ReviewErrorCode,
        },
    },
};
use shakmaty::{CastlingMode, fen::Fen, uci::UciMove};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

struct NoEngine;
impl EngineFactory for NoEngine {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        Box::pin(async {
            Err(ReviewError::new(
                ReviewErrorCode::EngineSpawn,
                "test.acquire",
                "test engine is never acquired",
            ))
        })
    }
}

struct EmptyRepo;
impl Repository for EmptyRepo {
    fn lookup<'a>(
        &'a self,
        fens: &'a [String],
        _: Mode,
        _: u32,
        _: u32,
    ) -> Task<'a, Result<Vec<Option<RawPosition>>>> {
        Box::pin(async move { Ok(vec![None; fens.len()]) })
    }
    fn put<'a>(&'a self, _: &'a [RawPosition], _: Mode, _: u32, _: u32) -> Task<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn save<'a>(
        &'a self,
        _: &'a engineroom_backend::review::types::ReviewConfig,
        _: &'a engineroom_backend::review::types::ReviewResult,
    ) -> Task<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn drain(&self) -> Task<'_, ()> {
        Box::pin(async {})
    }
}

fn with_bridge(state: &mut State) {
    let (wake, _rx) = mpsc::channel();
    state.bridge = Some(
        Bridge::with_ports(
            Arc::new(NoEngine),
            Arc::new(EmptyRepo),
            Arc::new(move || {
                let _ = wake.send(());
            }),
        )
        .expect("test bridge"),
    );
}

/// Root, cursor and length of every variation, to prove training leaves
/// the review's exploration untouched.
fn variation_fingerprint(state: &State) -> Vec<(usize, usize, usize)> {
    state
        .variations()
        .iter()
        .map(|v| (v.root_ply, v.cursor, v.len()))
        .collect()
}

fn active_state() -> State {
    let mut state = State::training_fixture();
    state.page = Page::Review;
    state.data_mut().session.open("training-test".into());
    state.data_mut().session.acquired("training-test");
    state
}

fn request_id(state: &State) -> u64 {
    state.data().session.request_id()
}

fn envelope(state: &State, sequence: u64, event: Event) -> Envelope {
    Envelope {
        session_id: state
            .data()
            .session
            .id()
            .expect("active session")
            .to_owned(),
        sequence,
        request_id: Some(request_id(state)),
        event,
    }
}

fn analysis_at(base: &PositionAnalysis, fen: &str, cp: i32) -> PositionAnalysis {
    let mut analysis = base.clone();
    analysis.fen = fen.to_owned();
    analysis.cp = cp;
    if let Some(line) = analysis.lines.first_mut() {
        line.cp = cp;
    }
    analysis
}

fn parse(fen: &str) -> Chess {
    fen.trim()
        .parse::<Fen>()
        .expect("fixture FEN")
        .into_position(CastlingMode::Standard)
        .expect("fixture position")
}

fn mate_challenge() -> TrainingChallenge {
    TrainingChallenge {
        ply: 1,
        pre_fen: "6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1".into(),
        side: "w".into(),
        played_uci: "a1a2".into(),
        played_san: "Ra2".into(),
        best_uci: "a1a8".into(),
        best_pv: vec!["a1a8".into()],
        best_cp: 99_999,
        win_pct_loss: 45.0,
        cp_loss: 400,
    }
}

/// Installs a single concealed challenge on an explicit board.
fn install(state: &mut State, challenge: TrainingChallenge) {
    state.training.key = state.workspace.active;
    state.training.position = Some(parse(&challenge.pre_fen));
    state.training.challenges = vec![challenge];
    state.training.outcomes = vec![Outcome::Pending];
    state.training.index = 0;
    state.training.phase = Phase::Concealed;
}

fn clean_moves(result: &mut engineroom_backend::review::types::ReviewResult, side: Option<&str>) {
    for move_ in &mut result.moves {
        if side.is_none_or(|side| move_.played.color == side) {
            move_.classification = Classification::Bom;
            move_.win_pct_loss = 0.0;
            move_.best_uci = Some(move_.played.uci.to_string());
        }
    }
}

#[test]
fn gates_incomplete_and_empty_reviews() {
    let mut state = active_state();
    state.data_mut().set_result(None);
    state.start_training();
    assert_eq!(state.training.phase, Phase::Gate);
    assert!(
        state
            .training
            .message
            .as_deref()
            .is_some_and(|m| m.contains("Conclua"))
    );
    state.exit_training();

    let mut result = fixtures::result();
    clean_moves(&mut result, None);
    state.data_mut().set_result(Some(result));
    state.start_training();
    assert_eq!(state.training.phase, Phase::Gate);
    assert!(
        state
            .training
            .message
            .as_deref()
            .is_some_and(|m| m.contains("Não há erros"))
    );
    assert!(state.training.challenges.is_empty());
    state.exit_training();
    assert!(!state.training.is_active());
}

#[test]
fn selects_up_to_five_challenges_and_never_touches_review_navigation() {
    let mut state = active_state();
    state.go_to(6);
    state.data_mut().board.flipped = true;
    state.set_review_tab(ReviewTab::Summary);
    state.explore_candidate();
    let ply = state.ply();
    let tab = state.review_tab();
    let variations = variation_fingerprint(&state);
    let active_variation = state.active_variation();

    state.choose_player(FocusSide::Black);
    state.start_training();
    assert!(state.training.is_active());
    assert!(state.training.challenges.len() <= MAX_CHALLENGES);
    assert!(state.training.challenges.iter().all(|c| c.side == "b"));
    assert!(state.concealed());
    // Training owns its own board: the review board keeps its orientation.
    assert!(state.flipped(), "black player trains from the bottom");
    assert!(state.data().board.flipped);

    for check in [false, true] {
        if check {
            state.exit_training();
            assert!(!state.training.is_active());
        }
        assert_eq!(state.ply(), ply);
        assert!(state.data().board.flipped);
        assert_eq!(state.review_tab(), tab);
        assert_eq!(state.active_variation(), active_variation);
        assert_eq!(variation_fingerprint(&state), variations);
    }
    assert!(state.data().live_key.is_none());
}

#[test]
fn training_board_flip_and_selection_never_persist_to_the_review() {
    let mut state = active_state();
    state.start_training();
    state.finish_training_animation();
    let before = state.data().board.flipped;
    state.flip_board();
    assert_ne!(state.flipped(), before, "the training board flips");
    assert_eq!(state.data().board.flipped, before, "the review does not");
    state.exit_training();
    assert_eq!(state.flipped(), before);
}

#[test]
fn arbitrary_attempt_is_evaluated_by_forced_live_search() {
    let mut state = active_state();
    with_bridge(&mut state);
    state.preferences.live_engine = false;
    state.preferences.feedback = false;
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    state.training_attempt(&challenge.played_uci);
    assert_eq!(state.training.phase, Phase::Evaluating);
    assert!(state.data().live_running);
    let fen = state.training.request_fen.clone().expect("request FEN");

    let base = fixtures::result().positions[0].clone();
    // A completion for a different FEN is not the training search.
    state.apply_review_envelope(envelope(
        &state,
        1,
        Event::LiveCompleted {
            fen: "wrong position".into(),
            analysis: analysis_at(&base, "wrong position", 0),
        },
    ));
    assert_eq!(state.training.phase, Phase::Evaluating);
    // A completion with a stale request ID is rejected.
    let mut stale = envelope(
        &state,
        2,
        Event::LiveCompleted {
            fen: fen.clone(),
            analysis: analysis_at(&base, &fen, -900),
        },
    );
    stale.request_id = Some(request_id(&state) + 9);
    state.apply_review_envelope(stale);
    assert_eq!(state.training.phase, Phase::Evaluating);
    // The exact active request and FEN produce real feedback.
    state.apply_review_envelope(envelope(
        &state,
        3,
        Event::LiveCompleted {
            fen: fen.clone(),
            analysis: analysis_at(&base, &fen, -900),
        },
    ));
    assert_eq!(state.training.phase, Phase::Feedback);
    assert!(!state.data().live_running);
    assert!(state.training.feedback.is_some());
    assert!(state.training.request_fen.is_none());
    assert!(
        state.data().live_results.is_empty(),
        "a training search never lands in the review's live cache"
    );
}

#[test]
fn terminal_attempt_finishes_without_a_live_search() {
    let mut state = active_state();
    install(&mut state, mate_challenge());
    let before = request_id(&state);
    state.training_attempt("a1a8");
    assert_eq!(state.training.phase, Phase::Feedback);
    assert!(state.training.terminal);
    assert!(state.training.feedback.as_ref().is_some_and(|f| f.success));
    assert!(state.training.request_fen.is_none());
    assert!(request_id(&state) >= before);
    assert!(!state.data().live_running);
}

/// The stored forced-mate score is deliberately stale: `h6h7` really
/// stalemates, so the terminal branch must accept the improved outcome.
#[test]
fn terminal_stalemate_saves_stale_forced_losing_mate() {
    let mut state = active_state();
    install(
        &mut state,
        TrainingChallenge {
            ply: 1,
            pre_fen: "7k/8/6KP/8/8/8/8/8 w - - 0 1".to_owned(),
            side: "w".to_owned(),
            played_uci: "g6f6".to_owned(),
            played_san: "Kf6".to_owned(),
            best_uci: "g6f6".to_owned(),
            best_pv: vec!["g6f6".to_owned()],
            best_cp: -99_000,
            win_pct_loss: 45.0,
            cp_loss: 400,
        },
    );
    let mut after = state.training.position.clone().expect("position");
    let stalemating = "h6h7"
        .parse::<UciMove>()
        .expect("UCI")
        .to_move(&after)
        .expect("legal stalemate move");
    after.play_unchecked(stalemating);
    assert!(after.legal_moves().is_empty() && !after.is_checkmate());

    state.training_attempt("h6h7");
    assert_eq!(state.training.phase, Phase::Feedback);
    assert!(state.training.terminal);
    assert!(!state.data().live_running);
    let feedback = state.training.feedback.clone().expect("feedback");
    assert!(feedback.success, "stalemate escape rejected: {feedback:?}");
    assert!(
        !feedback.message.contains("g6f6"),
        "feedback spoils the best move: {}",
        feedback.message
    );
}

#[test]
fn engine_error_becomes_visible_feedback() {
    let mut state = active_state();
    with_bridge(&mut state);
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    state.training_attempt(&challenge.played_uci);
    assert_eq!(state.training.phase, Phase::Evaluating);
    state.apply_review_envelope(envelope(
        &state,
        1,
        Event::Error {
            error: ReviewError::new(
                ReviewErrorCode::EngineSpawn,
                "test.spawn",
                "motor indisponível",
            ),
            fen: Some("any".into()),
        },
    ));
    assert_eq!(state.training.phase, Phase::Feedback);
    assert!(!state.data().live_running);
    assert!(
        state
            .training
            .feedback
            .as_ref()
            .is_some_and(|f| f.message.contains("Não foi possível avaliar"))
    );
}

#[test]
fn silent_engine_times_out_and_ignores_the_late_envelope() {
    let mut state = active_state();
    with_bridge(&mut state);
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    state.training_attempt(&challenge.played_uci);
    let fen = state.training.request_fen.clone().expect("request FEN");
    let stale_request = request_id(&state);

    let started = state.training.started_at.expect("watchdog start");
    state.tick(started + 20.0);
    assert_eq!(state.training.phase, Phase::Feedback);
    let message = state.training.feedback.clone().expect("feedback").message;
    assert!(message.contains("não respondeu"));
    let after_error = request_id(&state);
    assert!(after_error > stale_request);
    assert!(state.training.request_fen.is_none());
    assert!(state.training.started_at.is_none());
    assert!(!state.data().live_running);

    // A late completion of the superseded request cannot rescore or cache.
    let base = fixtures::result().positions[0].clone();
    let mut late = envelope(
        &state,
        1_000,
        Event::LiveCompleted {
            fen: fen.clone(),
            analysis: analysis_at(&base, &fen, -900),
        },
    );
    late.request_id = Some(stale_request);
    state.apply_review_envelope(late);
    assert_eq!(state.training.phase, Phase::Feedback);
    assert_eq!(request_id(&state), after_error);
    assert!(state.data().live_results.is_empty());
    assert_eq!(state.training.feedback.expect("feedback").message, message);
}

#[test]
fn transitions_invalidate_live_request_ids() {
    let mut state = active_state();
    state.start_training();
    let entered = request_id(&state);
    state.training.phase = Phase::Feedback;
    state.training_retry();
    let retried = request_id(&state);
    assert!(retried > entered);
    state.training_reveal();
    let revealed = request_id(&state);
    assert!(revealed > retried);
    state.training_next();
    let advanced = request_id(&state);
    assert!(advanced > revealed);
    state.exit_training();
    assert!(request_id(&state) > advanced);
    assert!(!state.training.is_active());
}

#[test]
fn review_navigation_and_playback_cannot_escape_concealed_mode() {
    let mut state = active_state();
    state.go_to(4);
    let ply = state.ply();
    state.start_training();
    state.next();
    state.previous();
    state.first();
    state.last();
    state.go_to(10);
    state.next_critical();
    state.explore_candidate();
    state.toggle_playback();
    state.tick(5.0);
    assert_eq!(state.ply(), ply);
    assert!(state.variations().is_empty());
    assert!(!state.review.playing);
    assert_eq!(state.active_variation(), None);
}

/// Feeds a completed restricted search whose lines carry white-relative
/// scores per root move, as the review core reports them.
fn graded_feedback(side: &str, attempt_uci: &str, lines: &[(&str, i32)]) -> State {
    let (pre_fen, best_uci, played_uci) = if side == "w" {
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "e2e4",
            "e2e3",
        )
    } else {
        (
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR b KQkq - 0 1",
            "e7e5",
            "e7e6",
        )
    };
    let mut state = active_state();
    install(
        &mut state,
        TrainingChallenge {
            ply: 1,
            pre_fen: pre_fen.to_owned(),
            side: side.to_owned(),
            played_uci: played_uci.to_owned(),
            played_san: "test".to_owned(),
            best_uci: best_uci.to_owned(),
            best_pv: vec![best_uci.to_owned()],
            best_cp: 200,
            win_pct_loss: 5.0,
            cp_loss: 30,
        },
    );
    state.training.phase = Phase::Evaluating;
    state.training.request_fen = Some(pre_fen.to_owned());
    state.training.attempt_uci = Some(attempt_uci.to_owned());
    let mut analysis = fixtures::result().positions[0].clone();
    analysis.fen = pre_fen.to_owned();
    let template = analysis.lines.first().expect("principal line").clone();
    analysis.lines = lines
        .iter()
        .enumerate()
        .map(|(index, (uci, cp))| {
            let mut line = template.clone();
            line.multipv = index as u32 + 1;
            line.cp = *cp;
            line.pv = vec![uci.parse().expect("fixture UCI")];
            line
        })
        .collect();
    state.training_live_completed(analysis);
    assert_eq!(state.training.phase, Phase::Feedback);
    state
}

fn grade_of(side: &str, attempt_uci: &str, lines: &[(&str, i32)]) -> Grade {
    graded_feedback(side, attempt_uci, lines)
        .training
        .feedback
        .expect("attempt feedback")
        .grade
}

#[test]
fn attempts_are_graded_from_one_search_in_the_side_to_move_perspective() {
    // White to move: lines are already from White's side.
    let lines = [("d2d4", 180), ("e2e4", 200), ("e2e3", -100)];
    assert_eq!(grade_of("w", "d2d4", &lines), Grade::Equivalent);
    let lines = [("g1f3", -300), ("e2e4", 200), ("e2e3", -100)];
    assert_eq!(grade_of("w", "g1f3", &lines), Grade::Miss);
    // Black to move: White-relative -200 means +200 for Black. A move that
    // is +200 for White must fail even though it is the larger number.
    let lines = [("d7d5", 200), ("e7e5", -200), ("e7e6", 100)];
    assert_eq!(grade_of("b", "d7d5", &lines), Grade::Miss);
    let lines = [("d7d5", -180), ("e7e5", -200), ("e7e6", 100)];
    assert_eq!(grade_of("b", "d7d5", &lines), Grade::Equivalent);
}

#[test]
fn exact_best_move_solves_and_partial_credit_does_not() {
    let state = graded_feedback("w", "e2e4", &[("e2e4", 150), ("e2e3", -100)]);
    assert_eq!(state.training.outcome(0), Some(Outcome::Solved));
    let state = graded_feedback("w", "d2d4", &[("d2d4", 100), ("e2e4", 300), ("e2e3", -250)]);
    let feedback = state.training.feedback.clone().expect("feedback");
    assert_eq!(feedback.grade, Grade::Improvement);
    assert_eq!(state.training.outcome(0), Some(Outcome::Pending));
}

#[test]
fn a_search_without_the_attempt_line_is_an_engine_error() {
    let state = graded_feedback("w", "d2d4", &[("e2e4", 200)]);
    assert!(state.training.engine_error);
}

#[test]
fn nonterminal_attempt_after_terminal_restores_retry_eligibility() {
    let mut state = active_state();
    with_bridge(&mut state);
    install(&mut state, mate_challenge());
    state.training_attempt("a1a8");
    assert!(state.training.terminal);
    state.training_attempt("a1a2");
    assert_eq!(state.training.phase, Phase::Evaluating);
    assert!(!state.training.terminal);
    let fen = state.training.request_fen.clone().expect("request FEN");
    let base = fixtures::result().positions[0].clone();
    state.apply_review_envelope(envelope(
        &state,
        1,
        Event::LiveCompleted {
            fen: fen.clone(),
            analysis: analysis_at(&base, &fen, 0),
        },
    ));
    assert_eq!(state.training.phase, Phase::Feedback);
    state.training_retry();
    assert_eq!(state.training.phase, Phase::Concealed);
    assert!(!state.training.terminal);
}

fn training_with_position(fen: &str, best_uci: &str) -> State {
    let mut state = active_state();
    install(
        &mut state,
        TrainingChallenge {
            ply: 1,
            pre_fen: fen.to_owned(),
            side: "w".to_owned(),
            played_uci: "a1a2".to_owned(),
            played_san: "a2".to_owned(),
            best_uci: best_uci.to_owned(),
            best_pv: vec![best_uci.to_owned()],
            best_cp: 900,
            win_pct_loss: 5.0,
            cp_loss: 30,
        },
    );
    state
}

#[test]
fn board_click_routes_a_regular_move_to_training_attempt() {
    let mut state = training_with_position("4k3/8/8/8/8/8/8/4K2R w - - 0 1", "h1h8");
    with_bridge(&mut state);
    // Board index = square XOR 56: h1 is 63, h8 is 7.
    state.click_square(63);
    assert_eq!(state.selected_square(), Some(63));
    assert_eq!(state.data().board.selected_square, None, "review untouched");
    state.click_square(7);
    assert_eq!(state.training.phase, Phase::Evaluating);
    assert_eq!(state.training.attempt_uci.as_deref(), Some("h1h8"));
    assert!(state.training.request_fen.is_some());
}

#[test]
fn board_click_opens_promotion_dialog_and_resolves_it() {
    let mut state = training_with_position("7k/P7/8/8/8/8/8/K7 w - - 0 1", "a7a8q");
    with_bridge(&mut state);
    state.click_square(8);
    state.click_square(0);
    assert_eq!(state.promotion_pending(), Some((8, 0)));
    assert!(state.selected_square().is_none());
    assert_eq!(state.training.phase, Phase::Concealed);
    state.click_square(8);
    assert_eq!(state.promotion_pending(), Some((8, 0)), "dialog stays open");
    state.promote(Role::Queen);
    assert!(state.promotion_pending().is_none());
    assert_eq!(state.training.phase, Phase::Evaluating);
    assert_eq!(state.training.attempt_uci.as_deref(), Some("a7a8q"));
}

#[test]
fn leaving_review_exits_training_cancels_live_and_keeps_navigation() {
    let mut state = active_state();
    with_bridge(&mut state);
    state.go_to(6);
    state.set_review_tab(ReviewTab::Summary);
    let key = state.workspace.active.expect("review");
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    state.training_attempt(&challenge.played_uci);
    assert!(state.data().live_running);
    let before = request_id(&state);

    state.navigate(Page::History);
    assert!(!state.training.is_active());
    assert!(!state.data().live_running);
    assert!(state.data().live_key.is_none());
    assert!(request_id(&state) > before);

    state.activate_review(key);
    assert_eq!(state.ply(), 6);
    assert_eq!(state.review_tab(), ReviewTab::Summary);
    assert!(!state.training.is_active(), "training never resumes alone");
}

#[test]
fn board_flip_only_suggests_a_player_before_an_explicit_choice() {
    let mut state = State::fixture();
    state.page = Page::Review;
    state.data_mut().board.flipped = false;
    state.data_mut().focus = suggested_focus(false);
    assert_eq!(state.focus().side, FocusSide::White);
    assert_eq!(state.focus().identity, FocusIdentity::Unknown);

    state.flip_board();
    assert_eq!(state.focus().side, FocusSide::Black);
    assert_eq!(state.focus().identity, FocusIdentity::Unknown);

    state.choose_player(FocusSide::White);
    assert_eq!(state.focus().identity, FocusIdentity::Explicit);
    assert!(state.focus().explicit);
    state.flip_board();
    state.flip_board();
    state.flip_board();
    assert_eq!(
        state.focus().side,
        FocusSide::White,
        "flip never moves a choice"
    );
}

#[test]
fn chesscom_identity_requires_a_unique_case_insensitive_exact_match() {
    let mut focus = LearningFocus::default();
    assert!(infer_chesscom_focus(
        &mut focus,
        " JoGaDoR ",
        "Jogador",
        "Oponente"
    ));
    assert_eq!(focus.side, FocusSide::White);
    assert_eq!(focus.identity, FocusIdentity::Inferred);

    let mut ambiguous = LearningFocus::default();
    assert!(!infer_chesscom_focus(
        &mut ambiguous,
        "jogador",
        "Jogador",
        "JOGADOR"
    ));
    assert_eq!(ambiguous.identity, FocusIdentity::Unknown);

    let mut missing = LearningFocus::default();
    assert!(!infer_chesscom_focus(
        &mut missing,
        "outro",
        "Jogador",
        "Oponente"
    ));
    assert_eq!(missing.identity, FocusIdentity::Unknown);

    // A generic PGN import never presumes who the user is.
    let mut generic = State::default();
    generic.import.pgn.replace_text(crate::game::DEMO_PGN);
    generic.prepare();
    assert_eq!(generic.focus().identity, FocusIdentity::Unknown);
}

#[test]
fn cta_and_eligible_count_follow_the_same_capped_selector() {
    let mut state = active_state();
    let focus = state.focus();
    let result = state.data().result().clone().expect("fixture result");
    assert_eq!(cta_label(&focus), "Treinar lances das brancas");
    assert_eq!(focus_identity_hint(&focus), "");
    assert_eq!(
        state.data().training_count(focus.side),
        engineroom_backend::review::training::select(&result, Some("w"), MAX_CHALLENGES).len()
    );

    state.choose_player(FocusSide::Black);
    let focus = state.focus();
    assert_eq!(cta_label(&focus), "Treinar meus lances");
    assert_eq!(
        state.data().training_count(focus.side),
        engineroom_backend::review::training::select(&result, Some("b"), MAX_CHALLENGES).len()
    );
    assert_eq!(eligible_count_for(None, focus.side), 0);
    assert_eq!(
        eligible_count_for(Some(&result), FocusSide::Black),
        state.data().training_count(focus.side)
    );
    assert_eq!(eligible_count_for(None, focus.side.opposite()), 0);
    assert_eq!(focus_identity_hint(&focus), " (jogador escolhido)");
}

#[test]
fn training_counts_follow_the_result_and_are_independent_across_reviews() {
    let mut state = active_state();
    let original = state.data().result().clone();
    let side = FocusSide::Black;
    let count = state.data().training_count(side);
    assert!(count > 0);
    let snapshot = state.data().clone();
    clean_moves(state.data_mut().result_mut().unwrap(), Some("b"));
    assert_eq!(state.data().training_count(side), 0);
    assert_eq!(snapshot.training_count(side), count);
    state.data_mut().set_result(original);
    assert_eq!(state.data().training_count(side), count);
    state.data_mut().set_result(None);
    assert_eq!(state.data().training_count(side), 0);
}

#[test]
fn alternate_training_is_offered_only_when_the_other_side_has_challenges() {
    let mut state = active_state();
    state.choose_player(FocusSide::White);
    clean_moves(state.data_mut().result_mut().expect("result"), Some("w"));
    assert_eq!(state.data().training_count(state.focus().side), 0);
    assert!(state.data().training_count(state.focus().side.opposite()) > 0);
    state.start_training();
    assert_eq!(state.training.phase, Phase::Gate);
    state.start_training_opposite();
    assert_eq!(state.focus().side, FocusSide::Black);
    assert_eq!(state.training.phase, Phase::Concealed);

    state.exit_training();
    clean_moves(state.data_mut().result_mut().expect("result"), None);
    assert_eq!(
        0,
        state.data().training_count(state.focus().side.opposite())
    );
    state.start_training();
    assert_eq!(state.training.phase, Phase::Gate);
}

#[test]
fn focus_is_per_review_and_survives_checkpoint_restore() {
    let mut state = active_state();
    let key = state.workspace.active.expect("review");
    state.choose_player(FocusSide::Black);
    state.navigate(Page::History);
    state.activate_review(key);
    assert_eq!(state.focus().side, FocusSide::Black);
    assert_eq!(state.focus().identity, FocusIdentity::Explicit);

    let saved = state.active_review().expect("review").persisted();
    let restored = WorkspaceReview::restore(saved).expect("restore");
    assert_eq!(restored.data.focus, state.focus());
}

#[test]
fn outcomes_are_recorded_once_and_never_downgraded() {
    let mut state = active_state();
    state.start_training();
    assert_eq!(state.training.outcome(0), Some(Outcome::Pending));
    state.training.record(Outcome::Solved);
    state.training.record(Outcome::Skipped);
    state.training.record(Outcome::Revealed);
    assert_eq!(state.training.outcome(0), Some(Outcome::Solved));

    state.exit_training();
    state.start_training();
    state.training.record(Outcome::Skipped);
    state.training.record(Outcome::Revealed);
    assert_eq!(state.training.outcome(0), Some(Outcome::Revealed));
    state.training_reveal();
    let attempt = state
        .training
        .challenge()
        .expect("challenge")
        .played_uci
        .clone();
    state.training_attempt(&attempt);
    assert_eq!(state.training.outcome(0), Some(Outcome::Revealed));
}

#[test]
fn engine_failure_can_retry_the_same_move_without_duplicating_state() {
    let mut state = active_state();
    with_bridge(&mut state);
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    state.training_attempt(&challenge.played_uci);
    state.training_engine_error("motor indisponível.".into());
    assert!(
        state
            .training
            .feedback
            .as_ref()
            .unwrap()
            .message
            .contains("indisponível. Tente")
    );
    assert!(state.training.engine_error);
    let attempted = state.training.attempt_uci.clone();
    let total = state.training.challenges.len();
    state.training_reevaluate();
    assert_eq!(state.training.phase, Phase::Evaluating);
    assert!(!state.training.engine_error);
    assert_eq!(state.training.attempt_uci, attempted);
    assert_eq!(state.training.index, 0);
    assert_eq!(state.training.challenges.len(), total);
}

#[test]
fn finishing_keeps_per_side_counts_and_opening_a_challenge_jumps_to_review() {
    let mut state = active_state();
    state.go_to(2);
    state.data_mut().board.flipped = true;
    state.set_review_tab(ReviewTab::Summary);
    state.choose_player(FocusSide::White);
    state.start_training();
    let ply = state.training.challenge().expect("challenge").ply;
    let side = state.training.challenge().expect("challenge").side.clone();
    assert!(!state.flipped(), "chosen white player is at the bottom");

    let total = state.training.challenges.len();
    state.training.record(Outcome::Solved);
    while state.training.phase != Phase::Summary {
        state.training_skip();
    }
    let counts = state.side_counts();
    assert_eq!(counts.iter().map(|side| side[3]).sum::<usize>(), 1);
    assert_eq!(counts.iter().map(|side| side[1]).sum::<usize>(), total - 1);
    assert_eq!(counts[usize::from(side != "w")][3], 1);

    state.open_challenge_in_review(0);
    assert!(!state.training.is_active());
    assert_eq!(
        state.ply(),
        ply,
        "explicit open jumps to the original moment"
    );
    assert_eq!(state.review_tab(), ReviewTab::Moves);
    assert!(state.flipped(), "the review kept its own orientation");
}

fn same_as_fen(fen: &str, position: &Chess) -> bool {
    let parsed = parse(fen);
    crate::variation::board(&parsed) == crate::variation::board(position)
        && parsed.turn() == position.turn()
}

#[test]
fn entry_animates_opponent_preceding_move_and_settles_on_challenge_board() {
    let mut state = active_state();
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    assert!(challenge.ply >= 2);
    let animation = state.training.animation.clone().expect("entry animation");
    assert_eq!(animation.kind, AnimationKind::Intro);
    assert!(!animation.motions.is_empty(), "a real piece must glide");
    let result = state.data().result().clone().expect("result");
    assert!(same_as_fen(
        &result.positions[challenge.ply - 2].fen,
        &animation.base
    ));
    assert!(!same_as_fen(&challenge.pre_fen, &animation.base));
    assert_eq!(
        state.training.preceding_san.as_deref(),
        Some(result.moves[challenge.ply - 2].played.san.as_str())
    );
    assert!(
        crate::variation::board(&animation.base) == crate::variation::board(state.board_position())
    );
    state.tick(animation.started_at + animation.duration / 2.0);
    assert!(state.training.intro_running());
    state.tick(animation.started_at + animation.duration + 0.01);
    assert!(!state.training.animation_running());
    assert!(same_as_fen(&challenge.pre_fen, state.board_position()));
}

#[test]
fn entry_inputs_are_guarded_until_the_intro_settles() {
    let mut state = active_state();
    state.start_training();
    assert!(state.training.intro_running());
    state.click_square(0);
    state.click_square(7);
    assert_eq!(
        state.selected_square(),
        None,
        "clicks are ignored mid intro"
    );
    assert!(state.training.attempt_uci.is_none());
    assert_eq!(state.training.phase, Phase::Concealed);
    assert!(!state.data().live_running);
    assert!(state.training.concealed());
}

#[test]
fn first_ply_challenge_has_no_predecessor_and_settles_immediately() {
    let mut result = fixtures::result();
    clean_moves(&mut result, None);
    result.positions[0].pv = vec!["d2d4".parse().expect("UCI")];
    result.moves[0].best_uci = Some("d2d4".into());
    result.moves[0].classification = Classification::Erro;
    result.moves[0].win_pct_loss = 12.0;
    let mut state = active_state();
    state.data_mut().set_result(Some(result));
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    assert_eq!(challenge.ply, 1);
    assert!(state.training.animation.is_none());
    assert!(state.training.preceding_san.is_none());
    assert!(same_as_fen(&challenge.pre_fen, state.board_position()));
}

#[test]
fn reduced_motion_skips_the_transition_and_commits_immediately() {
    let mut state = active_state();
    state.preferences.reduced_motion = true;
    state.start_training();
    let challenge = state.training.challenge().expect("challenge").clone();
    assert!(state.training.animation.is_none());
    assert!(same_as_fen(&challenge.pre_fen, state.board_position()));
    state.training_reveal();
    assert!(state.training.animation.is_none());
    assert_eq!(state.training.pv_cursor, 1);
    assert!(
        crate::variation::board(state.board_position())
            == crate::variation::board(&state.training.pv_positions[1])
    );
}

#[test]
fn entry_and_reveal_animations_cancel_on_next_and_exit() {
    let mut state = active_state();
    with_bridge(&mut state);
    state.start_training();
    assert!(state.training.animation_running());
    state.training.phase = Phase::Feedback;
    state.training_next();
    assert_eq!(
        state.training.animation.as_ref().expect("next intro").kind,
        AnimationKind::Intro
    );
    state.exit_training();
    assert!(state.training.animation.is_none());

    state.start_training();
    state.training_reveal();
    assert_eq!(
        state.training.animation.as_ref().expect("reveal").kind,
        AnimationKind::Reveal
    );
    state.navigate(Page::History);
    assert!(state.training.animation.is_none());
}

#[test]
fn reveal_from_any_phase_cancels_analysis_and_plays_first_pv_move() {
    for phase in [Phase::Concealed, Phase::Evaluating, Phase::Feedback] {
        let mut state = active_state();
        with_bridge(&mut state);
        state.start_training();
        state.finish_training_animation();
        let challenge = state.training.challenge().expect("challenge").clone();
        if phase != Phase::Concealed {
            state.training_attempt(&challenge.played_uci);
            if phase == Phase::Feedback {
                state.training_engine_error("test failure".into());
            }
        }
        state.training_reveal();
        assert_eq!(state.training.phase, Phase::Revealed);
        assert!(!state.data().live_running);
        assert!(state.training.request_fen.is_none());
        assert_eq!(state.training.pv_cursor, 1);
        assert_eq!(state.training.outcome(0), Some(Outcome::Revealed));
        let animation = state.training.animation.clone().expect("reveal animation");
        assert_eq!(animation.kind, AnimationKind::Reveal);
        assert!(same_as_fen(&challenge.pre_fen, &animation.base));
        assert!(
            crate::variation::board(state.board_position())
                == crate::variation::board(&animation.base)
        );
        state.tick(animation.started_at + animation.duration + 0.01);
        assert!(state.training.animation.is_none());
        assert!(
            crate::variation::board(state.board_position())
                == crate::variation::board(&state.training.pv_positions[1])
        );
    }
}

#[test]
fn reveal_replays_original_position_even_after_an_attempt() {
    let mut state = active_state();
    state.start_training();
    state.finish_training_animation();
    let challenge = state.training.challenge().expect("challenge").clone();
    state.training.position = Some(parse("4k3/8/8/8/8/8/8/4K3 w - - 0 1"));
    state.training_reveal();
    assert!(same_as_fen(
        &challenge.pre_fen,
        &state.training.pv_positions[0]
    ));
}

#[test]
fn reveal_cursor_steps_and_resets_for_one_move_and_long_lines() {
    let mut state = active_state();
    state.start_training();
    state.finish_training_animation();
    let best = state
        .training
        .challenge()
        .expect("challenge")
        .best_pv
        .clone();
    assert!(!best.is_empty());
    state.training.challenges[0].best_pv = vec![best[0].clone()];
    state.training_reveal();
    assert_eq!(state.training.pv_positions.len(), 2);
    assert_eq!(state.training.pv_cursor, 1);
    state.training_pv_next();
    assert_eq!(
        state.training.pv_cursor, 1,
        "one move leaves no forward step"
    );
    state.training_pv_previous();
    assert_eq!(state.training.pv_cursor, 0);
    state.training_pv_previous();
    assert_eq!(state.training.pv_cursor, 0);
    state.training_pv_reset();
    state.training_pv_next();
    assert_eq!(state.training.pv_cursor, 1);

    let mut longer = active_state();
    longer.start_training();
    longer.finish_training_animation();
    let challenge = longer.training.challenge().expect("challenge").clone();
    let position = parse(&challenge.pre_fen);
    let m = challenge
        .best_uci
        .parse::<UciMove>()
        .expect("UCI")
        .to_move(&position)
        .expect("legal first move");
    let mut after = position;
    after.play_unchecked(m);
    let reply = after
        .legal_moves()
        .iter()
        .next()
        .map(|m| m.to_uci(CastlingMode::Standard).to_string())
        .expect("a legal reply");
    longer.training.challenges[0].best_pv = vec![challenge.best_uci.clone(), reply];
    longer.training_reveal();
    assert_eq!(longer.training.pv_cursor, 1);
    assert_eq!(longer.training.pv_positions.len(), 3);
    longer.training_pv_next();
    assert_eq!(longer.training.pv_cursor, 2);
    longer.training_pv_previous();
    assert_eq!(longer.training.pv_cursor, 1);
    longer.training_pv_reset();
    assert_eq!(longer.training.pv_cursor, 0);
}

#[test]
fn special_moves_are_replayed_with_exact_piece_motions() {
    let now = 10.0;
    let castle = parse("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
    let m = "e1g1"
        .parse::<UciMove>()
        .expect("UCI")
        .to_move(&castle)
        .expect("legal castle");
    let anim = build_animation(&castle, m, AnimationKind::Intro, now, 0.5).expect("castling");
    let motions: Vec<_> = anim
        .motions
        .iter()
        .map(|motion| (motion.piece, motion.from, motion.to))
        .collect();
    assert!(motions.contains(&('K', 60, 62)), "{motions:?}");
    assert!(motions.contains(&('R', 63, 61)), "{motions:?}");

    let promo = parse("7k/P7/8/8/8/8/8/K7 w - - 0 1");
    let m = "a7a8q"
        .parse::<UciMove>()
        .expect("UCI")
        .to_move(&promo)
        .expect("legal promotion");
    let anim = build_animation(&promo, m, AnimationKind::Reveal, now, 0.4).expect("promotion");
    assert_eq!(
        anim.motions,
        vec![PieceMotion {
            piece: 'Q',
            from: 8,
            to: 0
        }]
    );

    let ep = parse("7k/8/8/3pP3/8/8/8/K7 w - d6 0 1");
    let m = "e5d6"
        .parse::<UciMove>()
        .expect("UCI")
        .to_move(&ep)
        .expect("legal en passant");
    let anim = build_animation(&ep, m, AnimationKind::Intro, now, 0.5).expect("en passant");
    assert_eq!(
        anim.motions,
        vec![PieceMotion {
            piece: 'P',
            from: 28,
            to: 19
        }]
    );
    assert!(
        anim.suppress.contains(&27),
        "the captured d5 pawn is hidden"
    );
}

#[test]
fn closing_the_trained_review_drops_training_and_its_preview() {
    let mut state = active_state();
    state.start_training();
    assert!(state.training.is_active());
    state.cancel_review();
    assert!(!state.training.is_active());
    assert!(state.export.preview.is_none());
}

// -- Real Stockfish -----------------------------------------------------------

/// A State over the production bridge and native engine factory, running
/// one real review of `pgn` to completion through `poll_bridge`.
fn real_review(pgn: &str, depth: usize, search_seconds: usize) -> (State, mpsc::Receiver<()>) {
    let path = std::env::var_os("ENGINE_ROOM_STOCKFISH").expect("set real Stockfish path");
    let (tx, wake) = mpsc::channel();
    let bridge = Bridge::with_ports(
        Arc::new(engineroom_backend::host::adapters::NativeEngineFactory::new(path.into())),
        Arc::new(EmptyRepo),
        Arc::new(move || {
            let _ = tx.send(());
        }),
    )
    .expect("native training bridge");
    let mut state = State {
        bridge: Some(bridge),
        ..State::default()
    };
    state.import.pgn.replace_text(pgn);
    state.prepare();
    state.set_profile(Profile::Manual);
    state.set_manual_time(false);
    state.set_depth(depth);
    // Training forces its own search; no review live search competes.
    state.preferences.live_engine = false;
    state.preferences.lines = 1;
    state.preferences.threads_auto = false;
    state.preferences.threads = 1;
    state.preferences.hash_mb = 16;
    state.preferences.search_seconds = search_seconds;
    state.start_review();
    pump(&mut state, &wake, |s| s.data().result().is_some());
    (state, wake)
}

/// Polls the bridge exactly as the app does until `done` holds.
fn pump(state: &mut State, wake: &mpsc::Receiver<()>, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        state.poll_bridge();
        assert!(
            state.data().bridge_error.is_none(),
            "real engine failed: {:?}",
            state.data().bridge_error
        );
        if done(state) {
            return;
        }
        assert!(Instant::now() < deadline, "real training timeout");
        let _ = wake.recv_timeout(Duration::from_millis(100));
    }
}

/// White misses a mate in one with `Ra2` instead of `Ra8#`.
const REAL_TRAINING_PGN: &str =
    "[SetUp \"1\"]\n[FEN \"6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1\"]\n\n1. Ra2 *";

#[test]
#[ignore = "requires ENGINE_ROOM_STOCKFISH"]
fn real_stockfish_training_attempt_feedback_and_stale_rejection() {
    let (mut state, wake) = real_review(REAL_TRAINING_PGN, 4, 1);
    state.choose_player(FocusSide::White);
    state.start_training();
    state.finish_training_animation();
    assert_eq!(state.training.phase, Phase::Concealed);
    let challenge = state.training.challenge().expect("real challenge").clone();
    assert!(challenge.best_cp >= 90_000, "{challenge:?}");
    assert_ne!(challenge.played_uci, challenge.best_uci);

    // A bad alternative is scored against the best and game moves in one
    // genuine restricted search of the challenge position.
    state.data_mut().bridge_error = Some("Erro de uma operação anterior".into());
    state.training_attempt("a1b1");
    assert_eq!(state.training.phase, Phase::Evaluating);
    let requested = state.training.request_fen.clone().expect("request FEN");
    pump(&mut state, &wake, |s| s.training.phase == Phase::Feedback);
    assert!(
        !state.training.engine_error,
        "{:?}",
        state.training.feedback
    );
    assert!(!state.data().live_running);
    let bad = state.training.feedback.clone().expect("feedback");
    assert!(!bad.success, "bad move rewarded: {bad:?}");
    assert!(bad.message.contains("mate"), "{:?}", bad.message);
    assert_eq!(
        requested,
        challenge.pre_fen.trim(),
        "scored from the challenge position"
    );

    // Late results for the same FEN cannot rescore a settled attempt.
    let base = state.data().result().clone().expect("result").positions[0].clone();
    let active = request_id(&state);
    let mut late = envelope(
        &state,
        10_000,
        Event::LiveCompleted {
            fen: requested.clone(),
            analysis: analysis_at(&base, &requested, 99_999),
        },
    );
    late.request_id = Some(active);
    state.apply_review_envelope(late);
    assert_eq!(state.training.phase, Phase::Feedback);
    assert!(state.training.best_san.is_none());

    // The mate is terminal: scored without a search.
    state.training_retry();
    state.training_attempt(&challenge.best_uci);
    assert!(state.training.terminal);
    assert!(state.training.feedback.as_ref().is_some_and(|f| f.success));

    state.training_reveal();
    assert_eq!(state.training.phase, Phase::Revealed);
    state.training_next();
    assert_eq!(state.training.phase, Phase::Summary);
    state.exit_training();
    assert!(!state.training.is_active());
    state.cancel_review();
}

/// White can win a queen with `Rxd5` but plays `Kf2`.
const REAL_NONTERMINAL_PGN: &str =
    "[SetUp \"1\"]\n[FEN \"4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1\"]\n\n1. Kf2 *";

#[test]
#[ignore = "requires ENGINE_ROOM_STOCKFISH"]
fn real_stockfish_successful_nonterminal_attempt() {
    let (mut state, wake) = real_review(REAL_NONTERMINAL_PGN, 5, 2);
    state.choose_player(FocusSide::White);
    state.start_training();
    state.finish_training_animation();
    let challenge = state.training.challenge().expect("challenge").clone();
    assert_eq!(challenge.best_uci, "d1d5", "{challenge:?}");
    assert!(challenge.best_cp >= 400, "{challenge:?}");
    state.training_attempt(&challenge.best_uci);
    assert_eq!(state.training.phase, Phase::Evaluating);
    pump(&mut state, &wake, |s| s.training.phase == Phase::Feedback);
    assert!(!state.training.terminal);
    let good = state.training.feedback.clone().expect("feedback");
    assert!(good.success, "correct attempt rejected: {good:?}");
    assert_eq!(good.grade, Grade::Best);

    // The game move, scored in the same kind of search, never solves it.
    state.training_retry();
    state.training_attempt(&challenge.played_uci);
    pump(&mut state, &wake, |s| s.training.phase == Phase::Feedback);
    assert!(
        !state.training.engine_error,
        "{:?}",
        state.training.feedback
    );
    let played = state.training.feedback.clone().expect("feedback");
    assert_eq!(played.grade, Grade::Miss, "{played:?}");
    state.cancel_review();
}
