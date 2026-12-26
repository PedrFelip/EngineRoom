use super::{Appearance, HistoryOperation, ImportSource, State};
use crate::session_style::SessionKey;
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[test]
fn activating_missing_workspace_keeps_current_session_and_history_request() {
    let mut state = State::fixture();
    state.data_mut().session.open("active".into());
    state.data_mut().real_progress = Some((2, 10));
    let history_load_id = state.history.load_id;
    let active = state.workspace.active;

    state.activate_review(u64::MAX);

    assert_eq!(state.workspace.active, active);
    assert_eq!(state.data().session.id(), Some("active"));
    assert_eq!(
        state.data().session.phase,
        crate::review_session::Phase::Opening
    );
    assert_eq!(state.real_progress(), Some((2, 10)));
    assert_eq!(state.history.load_id, history_load_id);
}

#[test]
fn the_last_choice_between_the_field_and_the_list_is_the_game_to_analyse() {
    let mut state = State::default();
    state.navigate(super::Page::Start);
    state.import.pgn.replace_text("Jogador");
    state.study_edited();
    let idle = state.import.chess.request;
    assert!(!state.import.chess.listing(), "typing never searches");

    state.confirm_study();
    assert_eq!(
        state.page,
        super::Page::Home,
        "results live on the review page"
    );
    assert_eq!(state.import.source, ImportSource::ChessCom);
    assert_eq!(state.import.chess.searched_username, "Jogador");
    assert!(
        state.import.pgn.text.is_empty(),
        "the name moved to the list"
    );
    assert!(state.import.chess.request > idle && state.import.chess.listing());
    assert!(
        state.import.chess.error.is_some() && state.import.error.is_none(),
        "a failed search is told by the list, not by the field"
    );

    let mut state = State::default();
    crate::fixtures::chess_listing(&mut state);
    assert_eq!(
        state.import.chess.selected,
        Some(0),
        "the newest game is offered"
    );
    state.import.pgn.replace_text("1. e4 e5 *");
    state.study_edited();
    assert_eq!(state.import.chess.selected, None);
    assert_eq!(state.import.chess.games.len(), 20, "the list stays");
    state.press_chesscom(3);
    assert_eq!(state.import.chess.selected, Some(3));
    assert_eq!(
        state.import.pgn.text, "1. e4 e5 *",
        "the typed game is kept"
    );
    state.study_edited();
    assert_eq!(state.import.chess.selected, None);
    state.clear_study();
    assert_eq!(state.import.chess.selected, Some(0));
}

#[test]
fn a_failed_refresh_keeps_the_games_and_forgetting_drops_them() {
    let mut state = State::default();
    crate::fixtures::chess_listing(&mut state);
    state.search_username("JOGADOR");
    assert_eq!(state.import.chess.games.len(), 20);
    assert!(state.import.chess.error.is_some() && !state.import.chess.loading);
    state.search_username("outra");
    assert!(state.import.chess.games.is_empty(), "another username");

    crate::fixtures::chess_listing(&mut state);
    state.forget_chesscom();
    assert!(state.preferences.chess_username.is_empty());
    assert!(!state.import.chess.listing() && state.import.chess.username.text.is_empty());
}

#[test]
fn a_game_analysed_from_the_list_leaves_the_field_alone() {
    let mut state = State::default();
    crate::fixtures::chess_listing(&mut state);
    state.press_chesscom(1);
    assert_eq!(state.page, super::Page::Home);
    state.press_chesscom(1);
    assert_eq!(state.page, super::Page::Review, "pressed twice in a row");
    assert_eq!(state.game().white, "cavaleiro77");
    assert!(state.import.pgn.text.is_empty());
    assert_eq!(state.import.chess.games.len(), 20);
}

#[test]
fn confirming_the_study_field_starts_a_game_or_explains_the_text() {
    let mut state = State::default();
    state.navigate(super::Page::Start);
    state.confirm_study();
    assert_eq!(state.page, super::Page::Start);
    assert!(state.import.error.is_none(), "an empty field does nothing");

    state.import.pgn.replace_text("1. e4 e5 2. Ke5 *");
    state.study_edited();
    assert!(
        state.import.error.is_none(),
        "errors wait for the confirmation"
    );
    state.confirm_study();
    assert!(state.import.error.is_some());
    assert_eq!(state.page, super::Page::Start);

    state.import.pgn.replace_text("1. e4 e5 *");
    state.study_edited();
    assert!(state.import.error.is_none());
    state.confirm_study();
    assert_eq!(state.page, super::Page::Review);
    assert_eq!(state.workspace.reviews.len(), 1);
}

#[test]
fn a_file_fills_the_field_of_the_page_that_opened_it() {
    for page in [super::Page::Start, super::Page::Home] {
        for (pgn, fails) in [("1. e4 e5 *", false), ("nada aqui", true)] {
            let mut state = State::default();
            state.navigate(page);
            state.import.file.context = Some(state.import.context(page));
            state.apply_file_read(Ok(pgn.into()));
            assert_eq!(state.page, page);
            assert_eq!(state.import.pgn.text, pgn);
            assert_eq!(state.import.error.is_some(), fails, "{pgn}");
        }
    }
}

#[test]
fn playback_intent_restarts_finished_variation_and_clears_selection() {
    let mut state = State::fixture();
    state.explore_candidate();
    let index = state.active_variation().expect("fixture has a candidate");
    state.review.playing = false;
    let len = state.variations()[index].len();
    state.data_mut().variations[index].cursor = len;
    state.board_mut().selected_square = Some(1);
    state.data_mut().selected_candidate = 1;
    state.review.clock = 4.0;
    state.toggle_playback();
    assert!(state.review.playing);
    assert_eq!(state.variations()[index].cursor, 0);
    assert_eq!(state.selected_square(), None);
    assert_eq!(state.selected_candidate(), 0);
    assert_eq!(state.review.next_step, 4.65);
    state.toggle_playback();
    assert!(!state.review.playing);
    state.set_appearance(Appearance::Light);
    state.toggle_live_engine();
    assert_eq!(state.preferences.appearance, Appearance::Light);
    assert!(!state.preferences.live_engine);
}

#[test]
fn history_retry_keeps_the_failed_operation_and_cursor() {
    let mut state = State::default();
    state.history.cursor = Some(engineroom_backend::db::games::GameCursor {
        created_at: "2025-01-01".into(),
        id: 42,
    });
    state.next_history();
    let page = HistoryOperation::Page {
        created_at: "2025-01-01".into(),
        id: 42,
    };
    assert_eq!(state.history.operation, Some(page.clone()));
    state.history.cursor.as_mut().unwrap().id = 99;
    state.retry_history();
    assert_eq!(state.history.operation, Some(page));
    assert_eq!(state.history.cursor.as_ref().unwrap().id, 99);
    for reanalyze in [false, true] {
        state.history_open(7, reanalyze);
        state.apply_history_load(
            state.history.load_id,
            Err("database failed".into()),
            reanalyze,
        );
        assert_eq!(state.history.error.as_deref(), Some("database failed"));
        state.retry_history();
        assert_eq!(
            state.history.operation,
            Some(HistoryOperation::Open { id: 7, reanalyze })
        );
    }
    state.refresh_history();
    state.retry_history();
    assert_eq!(state.history.operation, Some(HistoryOperation::List));
}

/// A live Analyze/Cancel failure is recoverable: it must surface through the
/// live-error state without showing the fatal banner (or the sidebar "Erro"
/// badge) or closing a healthy session, and the completed result stays usable.
#[test]
fn recoverable_live_error_keeps_session_banner_and_results() {
    let (bridge, wake) = crate::bridge::tests::bridge(
        Arc::new(crate::bridge::tests::NoEngine),
        Arc::new(crate::bridge::tests::MemoryRepo::default()),
    );
    let mut state = State::fixture();
    state.bridge = Some(bridge);
    // The fixture carries a completed result, so resuming its workspace opens a
    // session that immediately completes and stays Running for live requests.
    let key = state.workspace.active.expect("fixture workspace");
    state.activate_review(key);

    let settle = |state: &mut State| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            state.poll_bridge();
            if matches!(
                state.data().session.phase,
                crate::review_session::Phase::Running
            ) && state.real_result().is_some()
            {
                return;
            }
            let _ = wake.recv_timeout(Duration::from_millis(20));
        }
    };
    settle(&mut state);
    assert_eq!(
        state.data().session.phase,
        crate::review_session::Phase::Running,
        "fixture session should be running"
    );
    let progress = state.real_progress();

    // Invalid live settings make analyze_position reject the request. The bridge
    // reports that failure as a lifecycle Error while the session is still alive.
    state.preferences.lines = 0;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && state.live_error().is_none() {
        state.poll_bridge();
        let _ = wake.recv_timeout(Duration::from_millis(20));
    }
    assert!(
        state.live_error().is_some(),
        "invalid live settings should surface as a live error"
    );
    assert!(
        state.bridge_error.is_none(),
        "a recoverable live error must not show the fatal banner"
    );
    assert_eq!(
        state.data().session.phase,
        crate::review_session::Phase::Running,
        "a recoverable live error must not close the session"
    );
    assert_eq!(
        state.real_progress(),
        progress,
        "a recoverable live error must keep the review result"
    );
    assert!(state.real_result().is_some());

    // Correcting the settings changes the live key, so the next poll submits a
    // fresh request. With the failing engine it produces a live error; the point
    // is that the request is accepted at all (a Closed phase would skip it).
    state.preferences.lines = 3;
    state.data_mut().live_error = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && state.live_error().is_none() {
        state.poll_bridge();
        let _ = wake.recv_timeout(Duration::from_millis(20));
    }
    assert!(
        state.live_error().is_some(),
        "a valid live request after the recoverable error must be submitted"
    );
    assert!(state.bridge_error.is_none());
}

/// SessionClosed (even with a live origin) and fatal origins still end the
/// session and surface the fatal error instead of the live-error state.
#[test]
fn fatal_and_session_closed_lifecycle_errors_still_close_the_session() {
    use crate::bridge::LifecycleOrigin;
    use engineroom_backend::review::types::{ReviewError, ReviewErrorCode};

    for (origin, code) in [
        (LifecycleOrigin::Analyze, ReviewErrorCode::SessionClosed),
        (LifecycleOrigin::Cancel, ReviewErrorCode::SessionClosed),
        (LifecycleOrigin::Open, ReviewErrorCode::EngineSpawn),
    ] {
        let mut state = State::fixture();
        state.data_mut().session.open("live".into());
        state.data_mut().session.acquired("live");
        state.data_mut().real_progress = Some((1, 9));
        let key = super::council_regressions::live_key(&state);
        state.data_mut().live_key = Some(key);
        let error = ReviewError::new(code, "analyze", "fatal");
        assert!(
            state.apply_lifecycle(crate::bridge::BridgeLifecycle::Error {
                id: "live".into(),
                error,
                origin,
            })
        );
        assert_eq!(
            state.data().session.phase,
            crate::review_session::Phase::Closed,
            "{origin:?}/{code:?} must close the session"
        );
        assert!(state.review_error().is_some());
        assert_eq!(state.real_progress(), None);
        assert!(state.live_error().is_none());
    }
}

/// The preference checkpoint advances on the worker's saved-snapshot ACK, not at
/// enqueue, and a transient failure is retried on the worker without the UI
/// re-enqueueing (which would spin).
#[test]
fn preference_checkpoint_advances_only_on_ack_without_ui_retry_loop() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let path = std::env::temp_dir().join(format!(
        "engineroom-pref-state-{}-{}.json",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let attempts = Arc::new(AtomicUsize::new(0));
    let seen = attempts.clone();
    let (wake_tx, wake_rx) = mpsc::channel();
    let (store, initial) = crate::preferences::Store::open_with(
        path.clone(),
        move || {
            let _ = wake_tx.send(());
        },
        move |p, preferences| {
            if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                Err(crate::preferences::WriteError::transient(
                    "falha transitória",
                ))
            } else {
                crate::preferences::write(p, preferences)
            }
        },
        crate::preferences::Retry::immediate(),
    );
    assert_eq!(initial.unwrap(), Some(super::Preferences::default()));

    let mut state = State::default();
    state.set_preference_store(store);
    // setup_preferences normally applies the synchronous initial read.
    state.preference_sync.saved = Some(super::Preferences::default());
    let desired = super::Preferences {
        hash_mb: 512,
        ..super::Preferences::default()
    };
    state.preferences = desired.clone();

    // Enqueue alone must not advance the checkpoint.
    state.poll_preferences();
    assert_eq!(
        state.preference_sync.saved.as_ref(),
        Some(&super::Preferences::default())
    );
    assert_eq!(state.preference_sync.queued.as_ref(), Some(&desired));

    // The worker fails once, then retries the same snapshot and acknowledges it.
    wake_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("worker wake");
    state.poll_preferences();
    assert_eq!(state.preference_sync.saved.as_ref(), Some(&desired));
    assert_eq!(state.preference_sync.error, None);
    assert_eq!(state.preference_sync.queued, None);
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        2,
        "one failure and one retry, with no UI-side re-enqueue loop"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reverting_preferences_while_a_save_is_pending_persists_the_latest_value() {
    let (started, first_write) = std::sync::mpsc::channel();
    let (release, resume) = std::sync::mpsc::channel();
    let (written, snapshots) = std::sync::mpsc::channel();
    let mut first = true;
    let (store, _) = crate::preferences::Store::open_with(
        std::env::temp_dir().join("engineroom-preference-revert-test.json"),
        || {},
        move |_, preferences| {
            if first {
                first = false;
                started.send(()).unwrap();
                resume.recv().unwrap();
            }
            written.send(preferences.clone()).unwrap();
            Ok(())
        },
        crate::preferences::Retry::immediate(),
    );
    let original = super::Preferences::default();
    let mut state = State::default();
    state.set_preference_store(store);
    state.preference_sync.saved = Some(original.clone());
    state.preferences.hash_mb = 512;
    state.poll_preferences();
    first_write
        .recv_timeout(Duration::from_secs(5))
        .expect("pending write started");
    state.preferences = original.clone();
    state.poll_preferences();
    let queued = state.preference_sync.queued.clone();
    release.send(()).unwrap();
    drop(state);
    let saved: Vec<_> = snapshots.try_iter().collect();
    assert_eq!(
        queued,
        Some(original.clone()),
        "reverting must supersede the pending write"
    );
    assert_eq!(
        saved.last(),
        Some(&original),
        "last snapshot on disk must match the UI"
    );
}

#[test]
fn new_and_history_reviews_start_unfiled_without_changing_existing_sessions() {
    use crate::{session_style::SessionColor, state::Page};
    let mut state = State::fixture();
    let first = state.workspace.reviews[0].key;
    let config = state.workspace.reviews[0].config.clone();
    crate::fixtures::file_session(&mut state, first, SessionColor::Blue);
    state.navigate(Page::Home);
    state.import.pgn.replace_text(&config.pgn);
    state.prepare();
    state.start_review();
    assert!(
        state
            .session_folder(SessionKey::Review(state.workspace.active.unwrap()))
            .is_none()
    );
    assert_eq!(
        state.session_folder(SessionKey::Review(first)).unwrap().id,
        "fixture-blue"
    );
    for reanalyze in [false, true] {
        state.navigate(Page::History);
        state.history_open(7, reanalyze);
        state.apply_history_load(
            state.history.load_id,
            Ok(Some(Box::new(config.clone()))),
            reanalyze,
        );
        assert!(
            state
                .session_folder(SessionKey::Review(state.workspace.active.unwrap()))
                .is_none()
        );
        assert_eq!(
            state.session_folder(SessionKey::Review(first)).unwrap().id,
            "fixture-blue"
        );
    }
}

#[test]
fn starting_a_prepared_review_moves_the_imported_game_and_keeps_its_avatar() {
    let mut state = State::fixture();
    let previous = state.workspace.active.unwrap();
    state.navigate(crate::state::Page::Home);
    state.import.pgn.replace_text("1. d4 d5 2. c4 e6 *");
    state.prepare();
    state.data_mut().game.avatar_key = Some("imported".into());
    let moves = state.game().moves.as_ptr();
    state.start_review();
    let current = state.workspace.active.unwrap();
    assert_ne!(current, previous);
    state.close_review(previous);
    assert_eq!(state.workspace.active, Some(current));
    assert_eq!(state.game().moves.as_ptr(), moves);
    assert_eq!(state.game().avatar_key.as_deref(), Some("imported"));
}

#[test]
fn closing_last_review_keeps_analysis_settings_for_checkpoint_and_next_game() {
    let mut state = State::fixture();
    state.page = crate::state::Page::Review;
    state.set_profile(super::Profile::Manual);
    state.set_depth(27);
    state.set_manual_time(true);
    state.close_review(state.workspace.active.unwrap());
    let saved = state.workspace_document();
    assert_eq!(saved.globals.active_review, None);
    assert_eq!(saved.globals.profile, super::Profile::Manual);
    assert_eq!(saved.globals.depth, 27);
    assert!(saved.globals.manual_time);
    state.import.pgn.replace_text("1. d4 d5 *");
    state.prepare();
    state.start_review();
    assert_eq!(state.profile(), super::Profile::Manual);
    assert_eq!(state.depth(), 27);
    assert!(state.manual_time());
}

// ---------------------------------------------------------------------------
// Exportação de PGN ponta a ponta: `State` → Bridge/Backend → `poll_bridge`.
// Fica neste módulo (descendente de `crate::state`) porque `apply_export_pick`
// só é visível para a subárvore de `state` que contém `review_actions`.
// ---------------------------------------------------------------------------

fn export_fixture_state() -> (State, mpsc::Receiver<()>) {
    let (bridge, wake) = crate::bridge::tests::bridge(
        Arc::new(crate::bridge::tests::NoEngine),
        Arc::new(crate::bridge::tests::MemoryRepo::default()),
    );
    let mut state = State::fixture();
    state.bridge = Some(bridge);
    (state, wake)
}

fn export_temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "engineroom-export-qa-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Arms the fixture review as the export's `Picking` snapshot, mirroring what
/// `export_pgn` captures once the dialog closes.
fn begin_fixture_export(state: &mut State) -> u64 {
    let key = state.workspace.active.expect("fixture review is active");
    assert!(state.can_export_pgn(), "fixture review must be exportable");
    let pgn = state
        .workspace
        .reviews
        .iter()
        .find(|entry| entry.key == key)
        .expect("fixture entry")
        .config
        .pgn
        .clone();
    let review = state.real_result().clone().expect("fixture review result");
    assert!(
        state.export.begin(
            key,
            crate::features::export::Snapshot {
                pgn,
                review: Box::new(review),
                policy: Default::default(),
            },
        ),
        "fixture export must start"
    );
    key
}

fn await_export_outcome(
    state: &mut State,
    wake: &mpsc::Receiver<()>,
) -> std::result::Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        state.poll_bridge();
        if let Some(outcome) = state.export_outcome() {
            return outcome.clone();
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "export outcome timeout");
        wake.recv_timeout(remaining)
            .expect("export wake before deadline");
    }
}

/// Um PGN longo e coerente (cavalos indo e voltando) cuja exportação ocupa a
/// fila do backend por tempo bastante para a revisão ser fechada com a
/// exportação real ainda apenas enfileirada.
fn long_knight_shuffle_export() -> (String, Box<engineroom_backend::review::types::ReviewResult>) {
    use engineroom_backend::review::core;
    const CYCLES: usize = 20_000;
    let sans = ["Nf3", "Nf6", "Ng1", "Ng8"];
    let mut pgn = String::with_capacity(CYCLES * 4 * 8);
    for ply in 0..CYCLES * 4 {
        if ply % 2 == 0 {
            pgn.push_str(&format!("{}. ", ply / 2 + 1));
        }
        pgn.push_str(sans[ply % sans.len()]);
        pgn.push(' ');
    }
    pgn.push('*');
    let game = core::extract(&pgn).expect("legal long PGN");
    let raw: Vec<_> = game
        .fens
        .iter()
        .map(|fen| core::terminal_raw(fen, 0))
        .collect();
    let review = core::build(&game, &raw).expect("long review");
    (pgn, Box::new(review))
}

#[test]
fn export_pick_writes_annotated_pgn_and_poll_bridge_reports_ok() {
    let dir = export_temp_dir("ok");
    let path = dir.join("revisao.pgn");
    let (mut state, wake) = export_fixture_state();
    begin_fixture_export(&mut state);

    state.apply_export_pick(Ok(Some(path.clone())));
    assert!(state.export_busy(), "submitted export must be pending");

    let outcome = await_export_outcome(&mut state, &wake);
    assert_eq!(outcome, Ok(()));
    assert_eq!(state.export_outcome(), Some(&Ok(())));
    assert!(!state.export_busy(), "finished export frees the slot");

    let written = std::fs::read_to_string(&path).expect("backend wrote the export");
    assert!(
        written.contains("[Event \"Estudo de abertura\"]"),
        "fixture tags preserved: {written}"
    );
    assert!(
        written.contains("1. e4\n") && written.contains("1... e5"),
        "movetext annotated: {written}"
    );
    assert!(written.trim_end().ends_with('*'));

    drop(state);
    std::fs::remove_dir_all(dir).expect("remove temp dir");
}

#[test]
fn export_pick_io_failure_is_reported_as_displayable_error() {
    let dir = export_temp_dir("io-fail");
    let path = dir.join("missing").join("revisao.pgn");
    let (mut state, wake) = export_fixture_state();
    begin_fixture_export(&mut state);

    state.apply_export_pick(Ok(Some(path.clone())));
    let outcome = await_export_outcome(&mut state, &wake);

    let Err(message) = outcome else {
        panic!("missing directory must fail the export");
    };
    assert!(!message.is_empty(), "I/O failure must be displayable");
    assert!(
        matches!(state.export_outcome(), Some(Err(_))),
        "poll_bridge must surface the exported error"
    );
    assert!(!state.export_busy(), "failed export frees the slot");
    assert!(!path.exists(), "failed export leaves no file behind");

    drop(state);
    std::fs::remove_dir_all(dir).expect("remove temp dir");
}

#[test]
fn closing_review_cancels_queued_export_without_showing_outcome() {
    use crate::bridge::{BackendError, BackendEvent, Command, DataEvent};

    let dir = export_temp_dir("close");
    let blocker_path = dir.join("blocker.pgn");
    let path = dir.join("cancelled.pgn");
    let (mut state, wake) = export_fixture_state();

    // A long export ahead occupies the single export actor, so the fixture
    // export below stays queued (not yet writing) when the review closes.
    let (long_pgn, long_review) = long_knight_shuffle_export();
    state
        .bridge
        .as_ref()
        .expect("bridge")
        .send(Command::ExportPgn {
            request_id: 9001,
            path: blocker_path.clone(),
            pgn: long_pgn,
            review: long_review,
            policy: Default::default(),
        })
        .expect("blocker export queued");

    let key = begin_fixture_export(&mut state);
    state.apply_export_pick(Ok(Some(path.clone())));
    assert!(state.export_busy(), "fixture export submitted");

    state.close_review(key);
    assert!(!state.export_busy(), "closing forgets the pending export");
    assert_eq!(
        state.export_outcome(),
        None,
        "closed review shows no outcome"
    );

    // Observe the backend acknowledgement directly: `poll_bridge` would
    // consume the `Cancelled` event without exposing it in `State`.
    let mut cancelled = false;
    let mut blocker_done = false;
    let deadline = Instant::now() + Duration::from_secs(20);
    // The urgent cancel may be acknowledged before the blocker finishes,
    // so wait for both events instead of assuming their order.
    while !cancelled || !blocker_done {
        let events: Vec<DataEvent> = state
            .bridge
            .as_ref()
            .expect("bridge")
            .drain()
            .into_iter()
            .filter_map(|event| match event {
                BackendEvent::Data(event) => Some(event),
                _ => None,
            })
            .collect();
        for event in events {
            if let DataEvent::PgnExport { request_id, result } = event {
                match (request_id, result) {
                    (9001, Ok(_)) => blocker_done = true,
                    (9001, Err(error)) => panic!("blocker export failed: {error}"),
                    (_, Err(BackendError::Cancelled)) => cancelled = true,
                    (_, Ok(_)) => {
                        panic!("fixture export finished instead of being cancelled")
                    }
                    (_, Err(error)) => panic!("fixture export failed instead: {error}"),
                }
            }
        }
        if !cancelled || !blocker_done {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "cancelled export acknowledgement timeout"
            );
            wake.recv_timeout(remaining)
                .expect("export wake before deadline");
        }
    }
    assert!(blocker_done, "blocker export must finish");
    assert!(blocker_path.exists(), "blocker export wrote its file");
    assert!(!path.exists(), "cancelled export writes no file");

    state.poll_bridge();
    assert_eq!(
        state.export_outcome(),
        None,
        "a cancelled export must never surface as a result"
    );

    drop(state);
    std::fs::remove_dir_all(dir).expect("remove temp dir");
}

/// Semântica nova (`Pending::Abandoned`): fechar a revisão com o diálogo de
/// export ainda aberto mantém o slot ocupado até a resposta chegar; a
/// resposta tardia só libera o slot, sem submeter nada ao backend.
#[test]
fn closing_review_while_export_dialog_open_keeps_slot_until_answer_arrives() {
    let dir = export_temp_dir("abandoned");
    let path = dir.join("abandoned.pgn");
    let (mut state, _wake) = export_fixture_state();

    let key = begin_fixture_export(&mut state);
    assert!(state.export_busy(), "picking export owns the slot");

    state.close_review(key);
    assert!(
        state.export_busy(),
        "abandoned dialog still owns the slot until its answer arrives"
    );
    assert_eq!(
        state.export.pending_key(),
        None,
        "abandoned export no longer belongs to the closed review"
    );
    assert!(
        !state.export.begin(
            999,
            crate::features::export::Snapshot {
                pgn: "1. e4 *".into(),
                review: Box::new(crate::fixtures::result()),
                policy: Default::default(),
            },
        ),
        "a stale dialog answer must not be reusable by a new export"
    );

    state.apply_export_pick(Ok(Some(path.clone())));
    assert!(!state.export_busy(), "late answer only frees the slot");
    assert_eq!(
        state.export_outcome(),
        None,
        "abandoned answer shows no outcome"
    );
    assert!(
        !path.exists(),
        "abandoned answer submits nothing to the backend"
    );

    assert!(
        state.export.begin(
            999,
            crate::features::export::Snapshot {
                pgn: "1. e4 *".into(),
                review: Box::new(crate::fixtures::result()),
                policy: Default::default(),
            },
        ),
        "slot is free once the abandoned dialog answered"
    );
    assert!(state.export.picked(Ok(None)).is_none());
    assert!(!state.export_busy());

    drop(state);
    std::fs::remove_dir_all(dir).expect("remove temp dir");
}

#[test]
fn review_and_play_selection_share_the_page_transition_rules() {
    use super::{ImportSource, Page};
    let mut state = crate::fixtures::workspace_scene();
    state.start_play();
    let review = state.workspace.reviews[0].key;
    let play = state.play.active.expect("new match is selected");
    let context = || Some((Page::Home, ImportSource::File, "a.pgn".to_string()));

    for select_review in [true, false] {
        state.navigate(Page::History);
        state.history_open(9, false);
        let pending = state.history.load_id;
        state.import.file.context = context();
        state.review.playing = true;
        if select_review {
            state.activate_review(review);
            assert_eq!(state.page, Page::Review);
            assert_eq!(state.workspace.active, Some(review));
        } else {
            state.activate_play(play);
            assert_eq!(state.page, Page::Play);
            assert!(
                state.workspace.active.is_none(),
                "Play never shows a review"
            );
        }
        assert!(
            state.import.file.context.is_none(),
            "file context left its page"
        );
        assert_ne!(
            state.history.load_id, pending,
            "history load not invalidated"
        );
        assert!(!state.review.playing);
    }

    // Starting a match follows the same rules as selecting one.
    state.activate_review(review);
    state.navigate(Page::History);
    state.history_open(10, false);
    let pending = state.history.load_id;
    state.start_play();
    assert_eq!(state.page, Page::Play);
    assert!(state.workspace.active.is_none());
    assert_ne!(state.history.load_id, pending);
}

#[test]
fn a_review_that_cannot_be_read_has_a_card_without_a_board() {
    use engineroom_backend::db::games::GamePreview;
    let mut state = State::default();
    state.history.recent = crate::fixtures::saved_reviews();
    let ids: Vec<i64> = state.history.recent.iter().map(|game| game.id).collect();
    assert!(!state.history.missing_thumbs().is_empty());
    let preview = |id, pgn: &str| GamePreview {
        id,
        pgn: pgn.into(),
        lessons: None,
    };
    state.history.apply_previews(vec![
        preview(ids[0], "1. e4 e5 *"),
        preview(ids[1], "1. Ke5 nada"),
        preview(9_999, "1. d4 *"),
    ]);
    assert!(matches!(state.history.thumbs.get(&ids[0]), Some(Some(_))));
    assert!(matches!(state.history.thumbs.get(&ids[1]), Some(None)));
    assert!(!state.history.thumbs.contains_key(&9_999));
    assert!(
        !state.history.missing_thumbs().contains(&ids[1]),
        "not asked again"
    );
    assert!(state.history.error.is_none() && state.history.recent_error.is_none());
}
