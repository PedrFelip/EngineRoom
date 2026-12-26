use super::*;
use crate::{
    db::mode::Mode,
    review::{
        core,
        engine::{Cancellation, EnginePort, Task},
        types::*,
    },
};
use engineroom_application::db::history::{
    GameCursor, GameFilter, GameHistory, GamePage, GamePreview, StorageManagement, StorageStats,
};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct NoEngine;
impl EngineFactory for NoEngine {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        Box::pin(async {
            Err(ReviewError::new(
                ReviewErrorCode::EngineSpawn,
                "test.acquire",
                "unexpected engine acquisition",
            ))
        })
    }
}

#[derive(Default)]
struct MemoryRepo {
    drains: AtomicUsize,
}
impl Repository for MemoryRepo {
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
    fn save<'a>(&'a self, _: &'a ReviewConfig, _: &'a ReviewResult) -> Task<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn drain(&self) -> Task<'_, ()> {
        Box::pin(async {
            self.drains.fetch_add(1, Ordering::SeqCst);
        })
    }
}

struct WaitingProbe {
    started: mpsc::Sender<()>,
    stopped: Arc<AtomicUsize>,
}
struct WaitingPort(Arc<AtomicUsize>);
impl EngineFactory for WaitingProbe {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        let _ = self.started.send(());
        Box::pin(async { Ok(Box::new(WaitingPort(self.stopped.clone())) as Box<dyn EnginePort>) })
    }
}
impl EnginePort for WaitingPort {
    fn send<'a>(&'a mut self, _: &'a str) -> Task<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn next(&mut self) -> Task<'_, Result<String>> {
        Box::pin(std::future::pending())
    }
    fn shutdown(&mut self) -> Task<'_, ()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
}

/// History port whose listing blocks until the test releases it, used to
/// prove the history queue does not block the session actor.
struct GatedLibrary {
    release: Arc<tokio::sync::Notify>,
    entered: mpsc::Sender<()>,
}
impl GameHistory for GatedLibrary {
    fn list_games(
        &self,
        _limit: usize,
        _cursor: Option<GameCursor>,
        _filter: GameFilter,
    ) -> Task<'_, Result<GamePage>> {
        let _ = self.entered.send(());
        let release = self.release.clone();
        Box::pin(async move {
            release.notified().await;
            Ok(GamePage {
                games: Vec::new(),
                total: 0,
                next_cursor: None,
            })
        })
    }
    fn review_config(&self, _id: i64) -> Task<'_, Result<Option<ReviewConfig>>> {
        Box::pin(async { Ok(None) })
    }
    fn game_previews(&self, _ids: Vec<i64>) -> Task<'_, Result<Vec<GamePreview>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn delete_game(&self, _id: i64) -> Task<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn clear_games(&self) -> Task<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
impl StorageManagement for GatedLibrary {
    fn storage_stats(&self) -> Task<'_, Result<StorageStats>> {
        Box::pin(async {
            Ok(StorageStats {
                cache_bytes: 0,
                games_bytes: 0,
                db_bytes: 0,
            })
        })
    }
    fn clear_cache(&self) -> Task<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

fn config() -> ReviewConfig {
    let pgn = "1. e4 e5 *";
    let game = core::extract(pgn).expect("legal test PGN");
    let raw = game
        .fens
        .iter()
        .map(|f| core::terminal_raw(f, 0))
        .collect::<Vec<_>>();
    ReviewConfig {
        pgn: pgn.into(),
        meta: game.meta.clone(),
        engine: EngineTier {
            id: "test".into(),
            depth: 3,
            label: String::new(),
            hint: String::new(),
        },
        mode: Mode::Depth,
        analysis_kind: AnalysisKind::Manual,
        movetime_ms: None,
        lines: 1,
        initial_result: Some(core::build(&game, &raw).expect("valid restored review")),
    }
}

fn make_backend(
    factory: Arc<dyn EngineFactory>,
    history: Option<Arc<dyn Library>>,
) -> (Backend, mpsc::Receiver<()>) {
    backend_with_repo(factory, Arc::new(MemoryRepo::default()), history)
}

fn backend_with_repo(
    factory: Arc<dyn EngineFactory>,
    repository: Arc<dyn Repository>,
    history: Option<Arc<dyn Library>>,
) -> (Backend, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let mut config = Config::new(
        factory,
        repository,
        Arc::new(move || {
            let _ = tx.send(());
        }),
        Arc::new(crate::host::adapters::ChessComHttp::new().expect("test http")),
    );
    config.history = history;
    (Backend::new(config).expect("create backend"), rx)
}

/// Everything drained so far, split by category.
#[derive(Default)]
struct Seen {
    lifecycle: Vec<Lifecycle>,
    data: Vec<DataEvent>,
    files: Vec<std::result::Result<String, BackendError>>,
    reviews: Vec<Envelope>,
}

impl Seen {
    fn pull(&mut self, backend: &BackendHandle) {
        for event in backend.drain() {
            match event {
                BackendEvent::Lifecycle(event) => self.lifecycle.push(event),
                BackendEvent::Data(event) => self.data.push(event),
                BackendEvent::File(result) => self.files.push(result),
                BackendEvent::Review(envelope) => self.reviews.push(envelope),
                BackendEvent::Import(_) => {}
            }
        }
    }

    fn opened(&self, session: &str) -> usize {
        self.lifecycle
            .iter()
            .filter(|e| matches!(e, Lifecycle::Opened { id } if id == session))
            .count()
    }

    fn closed(&self, session: &str) -> usize {
        self.lifecycle
            .iter()
            .filter(|e| matches!(e, Lifecycle::Closed { id } if id == session))
            .count()
    }
}

fn wait_for(
    wake: &mpsc::Receiver<()>,
    backend: &BackendHandle,
    seen: &mut Seen,
    mut done: impl FnMut(&Seen) -> bool,
    what: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        seen.pull(backend);
        if done(seen) {
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for {what}");
        wake.recv_timeout(remaining)
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
    }
}

fn open(id: &str) -> Command {
    Command::OpenReview {
        id: id.into(),
        config: config(),
    }
}

fn close(id: &str) -> Command {
    Command::CloseReview { id: id.into() }
}

fn live(fen: &str) -> (LiveRequest, LiveSettings) {
    (
        LiveRequest {
            fen: fen.into(),
            variation_node_id: None,
            source_fen: None,
            source_analysis: None,
            search_moves: Vec::new(),
        },
        LiveSettings {
            search_seconds: 1,
            lines: 1,
            threads_auto: false,
            threads: 1,
            memory_mb: 16,
            move_feedback_enabled: false,
            fast_pass: false,
        },
    )
}

fn analyze(id: &str, request_id: u64) -> SessionIntent {
    let (request, settings) = live("fen");
    SessionIntent::Analyze {
        id: id.into(),
        request_id,
        live: Box::new((request, settings)),
    }
}

#[test]
fn closed_session_queue_does_not_leave_a_registration() {
    let (backend, _wake) = make_backend(Arc::new(NoEngine), None);
    backend.inner.sessions.close();
    assert!(matches!(
        backend.send(open("session")),
        Err(BackendError::Closed)
    ));
    assert!(backend.inner.registered("session").is_none());
    assert_eq!(BackendError::Closed.to_string(), CLOSED);
}

#[test]
fn lifecycle_and_generation_registration_survive_close_and_reopen() {
    let repo = Arc::new(MemoryRepo::default());
    let (backend, wake) = backend_with_repo(Arc::new(NoEngine), repo.clone(), None);
    let mut seen = Seen::default();
    backend.send(open("session")).expect("open");
    assert!(
        matches!(
            backend.send(open("session")),
            Err(BackendError::SessionExists)
        ),
        "duplicate open must be rejected without replacing the registration"
    );
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("session") == 1,
        "opened",
    );

    // Closing immediately must filter envelopes from the closed generation.
    backend.send(open("cancelled")).expect("open second");
    backend.send(close("cancelled")).expect("close second");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.closed("cancelled") == 1,
        "closed acknowledgement",
    );
    assert!(
        seen.reviews.iter().all(|e| e.session_id == "session"),
        "closed generation leaked an envelope"
    );

    // The same ID can be reopened after close, as a new generation. (The
    // first open may or may not have been acknowledged before its close.)
    let opened_before = seen.opened("cancelled");
    backend.send(open("cancelled")).expect("reopen");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("cancelled") > opened_before,
        "reopened",
    );
    backend.send(close("cancelled")).expect("close");
    backend.send(close("session")).expect("close");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.closed("cancelled") == 2 && s.closed("session") == 1,
        "both sessions closed",
    );
    assert!(repo.drains.load(Ordering::SeqCst) >= 2);
}

#[test]
fn missing_history_port_reports_unavailable_without_touching_sessions() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    backend.send(open("session")).expect("open");
    backend
        .query(Query::ListGames(GameList::default()))
        .expect("enqueue listing");
    backend.query(Query::StorageStats).expect("enqueue stats");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.data.len() == 2,
        "unavailable history results",
    );
    for event in &seen.data {
        match event {
            DataEvent::Games {
                result: Err(error),
                append: false,
                ..
            } => {
                assert!(matches!(error, BackendError::Unavailable(Service::History)));
                assert_eq!(error.to_string(), "Histórico indisponível");
            }
            DataEvent::Storage(Err(error)) => {
                assert!(matches!(error, BackendError::Unavailable(Service::Storage)));
                assert_eq!(error.to_string(), "Armazenamento indisponível");
            }
            other => panic!("unexpected event {other:?}"),
        }
    }
    backend.send(close("session")).expect("close");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.closed("session") == 1,
        "session close after history failure",
    );
}

#[test]
fn blocked_history_listing_does_not_delay_session_open() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let library = Arc::new(GatedLibrary {
        release: Arc::new(tokio::sync::Notify::new()),
        entered: entered_tx,
    });
    let release = library.release.clone();
    let history: Arc<dyn Library> = library;
    let (backend, wake) = make_backend(Arc::new(NoEngine), Some(history));
    let mut seen = Seen::default();
    backend
        .query(Query::ListGames(GameList::default()))
        .expect("enqueue listing");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("history listing started");

    backend
        .send(open("session"))
        .expect("open while history blocked");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("session") == 1,
        "opened while history blocked",
    );

    release.notify_one();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            s.data.iter().any(|e| {
                matches!(
                    e,
                    DataEvent::Games {
                        result: Ok(_),
                        append: false,
                        ..
                    }
                )
            })
        },
        "history result after release",
    );
    backend.send(close("session")).expect("close");
}

#[test]
fn saturated_history_queue_rejects_without_blocking_and_delivers_admitted_work() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let library = Arc::new(GatedLibrary {
        release: Arc::new(tokio::sync::Notify::new()),
        entered: entered_tx,
    });
    let release = library.release.clone();
    let history: Arc<dyn Library> = library;
    let (backend, wake) = make_backend(Arc::new(NoEngine), Some(history));
    let mut seen = Seen::default();
    backend
        .query(Query::ListGames(GameList::default()))
        .expect("enqueue listing");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("history listing started");

    // The actor is blocked: fill the queue with distinct mutations.
    let capacity = i64::try_from(HISTORY_CAPACITY).expect("small capacity");
    for id in 0..capacity {
        backend.send(Command::DeleteGame(id)).expect("admitted");
    }
    let started = Instant::now();
    let rejected = backend.send(Command::DeleteGame(capacity));
    assert!(matches!(rejected, Err(BackendError::Busy(Queue::History))));
    assert_eq!(
        rejected.unwrap_err().to_string(),
        "Fila do histórico ocupada; tente novamente."
    );
    assert!(
        matches!(
            backend.query(Query::StorageStats),
            Err(BackendError::Busy(Queue::History))
        ),
        "a read never jumps ahead of queued mutations"
    );
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "rejection must not wait"
    );

    // Other queues are isolated from the saturated one.
    backend
        .send(open("session"))
        .expect("session queue unaffected");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("session") == 1,
        "opened while history is saturated",
    );

    release.notify_one();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            s.data
                .iter()
                .filter(|e| matches!(e, DataEvent::Deleted(_, Ok(()))))
                .count()
                == HISTORY_CAPACITY
        },
        "every admitted mutation result",
    );
    let deleted: Vec<_> = seen
        .data
        .iter()
        .filter_map(|e| match e {
            DataEvent::Deleted(id, _) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(deleted, (0..capacity).collect::<Vec<_>>(), "FIFO delivery");
    backend
        .query(Query::StorageStats)
        .expect("space again after draining");
}

/// Repository whose drain (run when a session closes) waits for a release.
struct GatedRepo {
    gated: std::sync::atomic::AtomicBool,
    entered: Mutex<mpsc::Sender<()>>,
    release: Arc<tokio::sync::Notify>,
}
impl Repository for GatedRepo {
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
    fn save<'a>(&'a self, _: &'a ReviewConfig, _: &'a ReviewResult) -> Task<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn drain(&self) -> Task<'_, ()> {
        let gated = self.gated.swap(false, Ordering::SeqCst);
        if gated {
            let _ = lock(&self.entered).send(());
        }
        let release = self.release.clone();
        Box::pin(async move {
            if gated {
                release.notified().await;
            }
        })
    }
}

#[test]
fn closing_one_session_does_not_block_the_others_and_reopen_waits_in_order() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let repo = Arc::new(GatedRepo {
        gated: std::sync::atomic::AtomicBool::new(true),
        entered: Mutex::new(entered_tx),
        release: Arc::new(tokio::sync::Notify::new()),
    });
    let release = repo.release.clone();
    let (backend, wake) = backend_with_repo(Arc::new(NoEngine), repo, None);
    let mut seen = Seen::default();
    backend.send(open("a")).expect("open a");
    backend.send(open("b")).expect("open b");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("a") == 1 && s.opened("b") == 1,
        "both opened",
    );

    // A's teardown blocks inside the repository drain.
    backend.send(close("a")).expect("close a");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("close of a started its teardown");

    // Reopening A is accepted (its registration is gone) but waits for the
    // teardown; other sessions open, analyze and close meanwhile.
    backend.send(open("a")).expect("reopen a");
    backend.send(open("c")).expect("open c");
    let (request, settings) = live("8/8/8/8/8/8/8/K6k w - - 0 1");
    backend
        .send(Command::CancelLive {
            id: "b".into(),
            request_id: 1,
        })
        .expect("cancel b");
    backend.send(close("b")).expect("close b");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("c") == 1 && s.closed("b") == 1,
        "other sessions progress while a is closing",
    );
    assert_eq!(seen.closed("a"), 0, "a is still tearing down");
    assert_eq!(seen.opened("a"), 1, "the reopen waits for the close");
    // Intents for the closing ID queue behind the reopen, in order.
    backend
        .send(Command::AnalyzePosition {
            id: "a".into(),
            request_id: 1,
            request,
            settings,
        })
        .expect("analyze a after reopen");

    release.notify_one();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("a") == 2,
        "reopen after teardown",
    );
    let order: Vec<_> = seen
        .lifecycle
        .iter()
        .filter_map(|e| match e {
            Lifecycle::Opened { id } if id == "a" => Some("opened"),
            Lifecycle::Closed { id } if id == "a" => Some("closed"),
            Lifecycle::Error { id, .. } if id == "a" => Some("error"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["opened", "closed", "opened"]);
    backend.send(close("a")).expect("close a");
    backend.send(close("c")).expect("close c");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.closed("a") == 2 && s.closed("c") == 1,
        "final closes",
    );
}

#[test]
fn intents_waiting_on_a_stuck_close_stay_bounded_and_every_open_is_acknowledged() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let repo = Arc::new(GatedRepo {
        gated: std::sync::atomic::AtomicBool::new(true),
        entered: Mutex::new(entered_tx),
        release: Arc::new(tokio::sync::Notify::new()),
    });
    let release = repo.release.clone();
    let (backend, wake) = backend_with_repo(Arc::new(NoEngine), repo, None);
    let mut seen = Seen::default();
    backend.send(open("a")).expect("open a");
    wait_for(&wake, &backend, &mut seen, |s| s.opened("a") == 1, "opened");
    backend.send(close("a")).expect("close a");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("teardown started");

    // Unblock the teardown even if an assertion fails, so dropping the
    // backend never waits forever on the gated close.
    struct Release(Arc<tokio::sync::Notify>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.notify_one();
        }
    }
    let release = Release(release);

    // While the teardown is stuck, a host churns open/analyze/close on the
    // same ID far beyond the mailbox capacity. A busy mailbox is retried,
    // as a host would; the waiting queue absorbs the rest because each
    // close supersedes the work before it.
    let submit = |command: &dyn Fn() -> Command| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match backend.send(command()) {
                Ok(()) => return,
                Err(BackendError::Busy(Queue::Sessions)) => {
                    assert!(Instant::now() < deadline, "session mailbox stayed busy");
                    std::thread::yield_now();
                }
                Err(error) => panic!("unexpected rejection: {error}"),
            }
        }
    };
    for request_id in 1..=(SESSION_CAPACITY as u64 * 2) {
        submit(&|| open("a"));
        submit(&|| {
            let (request, settings) = live("8/8/8/8/8/8/8/K6k w - - 0 1");
            Command::AnalyzePosition {
                id: "a".into(),
                request_id,
                request,
                settings,
            }
        });
        submit(&|| Command::CancelLive {
            id: "a".into(),
            request_id,
        });
        submit(&|| close("a"));
    }
    // Let the actor move everything into the waiting queue first, so all of
    // it is superseded by the same teardown.
    let deadline = Instant::now() + Duration::from_secs(10);
    while backend.inner.sessions.len() > 0 {
        assert!(Instant::now() < deadline, "session mailbox never drained");
        std::thread::yield_now();
    }
    drop(release);
    // The stuck close and the coalesced pending close each acknowledge once;
    // the superseded opens never start, and no intent reports an error.
    wait_for(&wake, &backend, &mut seen, |s| s.closed("a") == 2, "closes");
    backend.send(open("a")).expect("open after churn");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.opened("a") == 2,
        "final open",
    );
    assert!(
        !seen
            .lifecycle
            .iter()
            .any(|e| matches!(e, Lifecycle::Error { .. })),
        "superseded intents must not surface as errors"
    );
    assert_eq!(seen.closed("a"), 2);
}

#[test]
fn shutdown_awaits_in_flight_closes() {
    let (entered_tx, entered_rx) = mpsc::channel();
    let repo = Arc::new(GatedRepo {
        gated: std::sync::atomic::AtomicBool::new(true),
        entered: Mutex::new(entered_tx),
        release: Arc::new(tokio::sync::Notify::new()),
    });
    let release = repo.release.clone();
    let (backend, wake) = backend_with_repo(Arc::new(NoEngine), repo, None);
    let mut seen = Seen::default();
    backend.send(open("a")).expect("open a");
    wait_for(&wake, &backend, &mut seen, |s| s.opened("a") == 1, "opened");
    backend.send(close("a")).expect("close a");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("teardown started");
    let handle = backend.handle();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        release.notify_one();
    });
    drop(backend);
    releaser.join().expect("releaser");
    let mut seen = Seen::default();
    seen.pull(&handle);
    assert_eq!(seen.closed("a"), 1, "drop waited for the close to finish");
    assert!(matches!(handle.send(open("b")), Err(BackendError::Closed)));
}

#[test]
fn session_mailbox_keeps_latest_navigation_and_prioritizes_cancellation() {
    let mailbox = Mailbox::new(Queue::Sessions, 3);
    mailbox.push(analyze("a", 1)).expect("a1");
    mailbox.push(analyze("b", 1)).expect("b1");
    // Latest navigation replaces the pending request in place.
    mailbox.push(analyze("a", 2)).expect("a2");
    mailbox.push(analyze("a", 3)).expect("a3");
    // An older request than the pending one is absorbed.
    mailbox.push(analyze("a", 2)).expect("stale a");
    assert_eq!(mailbox.len(), 2);
    mailbox.push(analyze("c", 2)).expect("c2");
    assert!(matches!(
        mailbox.push(analyze("d", 1)),
        Err(BackendError::Busy(Queue::Sessions))
    ));
    // Cancellations and closes are admitted at capacity and served ahead
    // of other sessions, but never ahead of their own session's work (a
    // cancellation of an older request leaves C's newer request in place).
    mailbox
        .push(SessionIntent::Cancel {
            id: "c".into(),
            request_id: 1,
        })
        .expect("cancel c");
    mailbox
        .push(SessionIntent::Close { id: "d".into() })
        .expect("close d");
    // Closing B drops its pending live work.
    mailbox
        .push(SessionIntent::Close { id: "b".into() })
        .expect("close b");

    let order: Vec<_> = std::iter::from_fn(|| mailbox.try_pop())
        .map(|intent| match intent {
            SessionIntent::Analyze { id, request_id, .. } => format!("analyze {id} {request_id}"),
            SessionIntent::Cancel { id, .. } => format!("cancel {id}"),
            SessionIntent::Close { id } => format!("close {id}"),
            SessionIntent::Open { id, .. } => format!("open {id}"),
        })
        .collect();
    assert_eq!(
        order,
        [
            "close d",
            "close b",
            "analyze a 3",
            "analyze c 2",
            "cancel c"
        ]
    );
}

#[test]
fn alternating_navigation_and_cancellation_stays_bounded() {
    let cancel = |request_id| SessionIntent::Cancel {
        id: "a".into(),
        request_id,
    };
    let mailbox = Mailbox::new(Queue::Sessions, 4);
    for request_id in 1..=(SESSION_CAPACITY as u64 * 2) {
        mailbox.push(analyze("a", request_id)).expect("analyze");
        mailbox.push(cancel(request_id)).expect("cancel");
    }
    mailbox.push(analyze("a", 1_000)).expect("latest analyze");
    // Each cancellation drops the request it covers and replaces the
    // previous cancellation; only the latest of each remains, in order.
    let order: Vec<_> = std::iter::from_fn(|| mailbox.try_pop())
        .map(|intent| match intent {
            SessionIntent::Analyze { request_id, .. } => format!("analyze {request_id}"),
            SessionIntent::Cancel { request_id, .. } => format!("cancel {request_id}"),
            _ => "other".into(),
        })
        .collect();
    assert_eq!(
        order,
        [
            format!("cancel {}", SESSION_CAPACITY * 2),
            "analyze 1000".into()
        ]
    );
}

#[test]
fn reopen_between_requests_is_never_merged_across() {
    let mailbox = Mailbox::new(Queue::Sessions, 8);
    mailbox.push(analyze("a", 1)).expect("a1");
    mailbox
        .push(SessionIntent::Close { id: "a".into() })
        .expect("close");
    mailbox
        .push(SessionIntent::Open {
            id: "a".into(),
            config: Box::new(config()),
            generation: 2,
        })
        .expect("open");
    mailbox.push(analyze("a", 2)).expect("a2");
    let order: Vec<_> = std::iter::from_fn(|| mailbox.try_pop())
        .map(|intent| match intent {
            SessionIntent::Analyze { request_id, .. } => format!("analyze {request_id}"),
            SessionIntent::Close { .. } => "close".into(),
            SessionIntent::Open { .. } => "open".into(),
            SessionIntent::Cancel { .. } => "cancel".into(),
        })
        .collect();
    // The close dropped the stale request; the new one stays after the reopen.
    assert_eq!(order, ["close", "open", "analyze 2"]);
}

#[test]
fn import_mailbox_replaces_searches_and_cancel_drops_the_pending_one() {
    let search = |id: &str| {
        ImportIntent::Search(imports::SearchRequest {
            owner: OWNER.into(),
            request_id: id.into(),
            username: "user".into(),
            cursor: None,
        })
    };
    let mailbox = Mailbox::new(Queue::Imports, IMPORT_CAPACITY);
    mailbox.push(search("1")).expect("first");
    mailbox.push(search("2")).expect("replace");
    assert_eq!(mailbox.len(), 1);
    mailbox
        .push(ImportIntent::Cancel("2".into()))
        .expect("cancel");
    mailbox
        .push(ImportIntent::Cancel("2".into()))
        .expect("duplicate cancel");
    assert_eq!(mailbox.len(), 1);
    assert!(matches!(
        mailbox.try_pop(),
        Some(ImportIntent::Cancel(id)) if id == "2"
    ));
}

#[test]
fn history_reads_keep_submission_order_and_repeated_closes_coalesce() {
    let mailbox = Mailbox::new(Queue::History, HISTORY_CAPACITY);
    mailbox
        .push(HistoryIntent::LoadGame(1, false, 1))
        .expect("load 1");
    mailbox.push(HistoryIntent::StorageStats).expect("stats");
    mailbox
        .push(HistoryIntent::LoadGame(2, false, 2))
        .expect("load 2");
    let order: Vec<_> = std::iter::from_fn(|| mailbox.try_pop())
        .map(|intent| match intent {
            HistoryIntent::LoadGame(id, ..) => format!("load {id}"),
            HistoryIntent::StorageStats => "stats".into(),
            _ => "other".into(),
        })
        .collect();
    assert_eq!(order, ["load 1", "stats", "load 2"]);

    let sessions = Mailbox::new(Queue::Sessions, 8);
    sessions
        .push(SessionIntent::Close { id: "a".into() })
        .expect("close");
    sessions
        .push(SessionIntent::Close { id: "a".into() })
        .expect("repeated close");
    assert_eq!(sessions.len(), 1);
}

#[test]
fn history_mailbox_coalesces_reads_but_not_across_mutations() {
    let mailbox = Mailbox::new(Queue::History, HISTORY_CAPACITY);
    mailbox
        .push(HistoryIntent::LoadGame(1, false, 1))
        .expect("load 1");
    mailbox
        .push(HistoryIntent::LoadGame(2, false, 2))
        .expect("load 2");
    mailbox.push(HistoryIntent::StorageStats).expect("stats");
    mailbox.push(HistoryIntent::ClearCache).expect("clear");
    mailbox
        .push(HistoryIntent::ClearCache)
        .expect("duplicate clear");
    mailbox
        .push(HistoryIntent::StorageStats)
        .expect("stats after clear");
    let order: Vec<_> = std::iter::from_fn(|| mailbox.try_pop())
        .map(|intent| match intent {
            HistoryIntent::LoadGame(id, ..) => format!("load {id}"),
            HistoryIntent::StorageStats => "stats".into(),
            HistoryIntent::ClearCache => "clear".into(),
            _ => "other".into(),
        })
        .collect();
    assert_eq!(order, ["load 2", "stats", "clear", "stats"]);
}

#[test]
fn file_queue_reads_and_reports_missing_files() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    let path = std::env::temp_dir().join(format!(
        "engineroom-backend-file-{}-{}.pgn",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos()
    ));
    std::fs::write(&path, "1. e4 e5 *").expect("write test PGN");
    backend
        .send(Command::ReadFile(path.clone()))
        .expect("enqueue read");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.files.len() == 1,
        "file result",
    );
    assert_eq!(seen.files[0].as_deref().ok(), Some("1. e4 e5 *"));
    std::fs::remove_file(&path).expect("remove test PGN");
    backend
        .send(Command::ReadFile(path))
        .expect("enqueue missing read");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.files.len() == 2,
        "missing file",
    );
    assert!(matches!(seen.files[1], Err(BackendError::File(_))));
}

fn play_move(request: u64) -> Command {
    Command::PlayMove {
        request,
        opponent: crate::play::Opponent::Draw,
        moves: vec![],
    }
}

fn play_aid(request: u64) -> Command {
    Command::PlayAid {
        request,
        positions: vec![(
            0,
            crate::play::AidPosition::Fen(core::fen(&shakmaty::Chess::default())),
        )],
    }
}

#[test]
fn play_jobs_publish_unless_cancelled_and_drop_awaits_them() {
    let (started, rx) = mpsc::channel();
    let stopped = Arc::new(AtomicUsize::new(0));
    let (backend, wake) = make_backend(
        Arc::new(WaitingProbe {
            started,
            stopped: stopped.clone(),
        }),
        None,
    );
    let mut seen = Seen::default();
    backend
        .send(Command::PlayAid {
            request: 1,
            positions: vec![(3, crate::play::AidPosition::DecidedDraw)],
        })
        .unwrap();
    backend.send(play_move(2)).unwrap();
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    backend.send(play_aid(2)).unwrap();
    backend.send(Command::CancelPlay(2)).expect("cancel play");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            s.data
                .iter()
                .any(|e| matches!(e, DataEvent::PlayAid(1, Ok(scores)) if scores == &[(3,0)]))
        },
        "uncancelled aid",
    );
    // Observe all publications, including those in the first drain. The
    // supervisor removes the cancelled job once it has finished.
    let deadline = Instant::now() + Duration::from_secs(5);
    while backend.inner.play_tasks.contains_active(&2) {
        assert!(Instant::now() < deadline, "cancelled job never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
    seen.pull(&backend);
    assert!(
        !seen
            .data
            .iter()
            .any(|e| matches!(e, DataEvent::PlayMove(2, _) | DataEvent::PlayAid(2, _))),
        "neither the cancelled move nor its duplicate aid may publish"
    );

    assert_eq!(stopped.load(Ordering::SeqCst), 1);
    backend.send(play_aid(3)).unwrap();
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let handle = backend.handle();
    drop(backend);
    assert_eq!(
        stopped.load(Ordering::SeqCst),
        2,
        "drop must cancel and await the in-flight play job"
    );
    assert!(matches!(
        handle.send(play_move(4)),
        Err(BackendError::Closed)
    ));
}

#[test]
fn probe_publishes_error_and_duplicate_start_keeps_single_teardown() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    backend.send(Command::StartProbe).expect("probe");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| s.data.iter().any(|e| matches!(e, DataEvent::Probe(Err(_)))),
        "probe error",
    );
    let Some(DataEvent::Probe(Err(BackendError::Review(error)))) = seen.data.first() else {
        panic!("probe failures stay structured");
    };
    assert_eq!(error.code, ReviewErrorCode::EngineSpawn);

    let (started_tx, started_rx) = mpsc::channel();
    let stopped = Arc::new(AtomicUsize::new(0));
    let (backend, _wake) = make_backend(
        Arc::new(WaitingProbe {
            started: started_tx,
            stopped: stopped.clone(),
        }),
        None,
    );
    backend.send(Command::StartProbe).expect("probe");
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("probe started");
    backend.send(Command::StartProbe).expect("duplicate probe");
    let handle = backend.handle();
    drop(backend);
    assert_eq!(
        stopped.load(Ordering::SeqCst),
        1,
        "exactly one probe must be cancelled and awaited"
    );
    assert!(matches!(
        handle.send(Command::StartProbe),
        Err(BackendError::Closed)
    ));
}

#[test]
fn probe_run_always_shuts_down_the_port() {
    use crate::review::types::Result as ReviewResult;
    use std::sync::Mutex as StdMutex;
    struct Factory(Arc<StdMutex<Vec<String>>>, bool);
    struct Port(Arc<StdMutex<Vec<String>>>, bool);
    impl EngineFactory for Factory {
        fn acquire<'a>(
            &'a self,
            _: &'a Cancellation,
        ) -> Task<'a, ReviewResult<Box<dyn EnginePort>>> {
            Box::pin(async { Ok(Box::new(Port(self.0.clone(), self.1)) as Box<dyn EnginePort>) })
        }
    }
    impl EnginePort for Port {
        fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, ReviewResult<()>> {
            self.0.lock().expect("probe test lock").push(command.into());
            Box::pin(async { Ok(()) })
        }
        fn next(&mut self) -> Task<'_, ReviewResult<String>> {
            let last = self.0.lock().expect("probe test lock").last().cloned();
            let failed = self.1;
            Box::pin(async move {
                if failed {
                    return Err(ReviewError::new(
                        ReviewErrorCode::EngineSpawn,
                        "probe",
                        "failed",
                    ));
                }
                Ok(if last.as_deref() == Some("uci") {
                    "uciok"
                } else {
                    "readyok"
                }
                .into())
            })
        }
        fn shutdown(&mut self) -> Task<'_, ()> {
            self.0
                .lock()
                .expect("probe test lock")
                .push("shutdown".into());
            Box::pin(async {})
        }
    }

    let runtime = tokio::runtime::Runtime::new().expect("test runtime");
    let (_tx, closed) = tokio::sync::watch::channel(false);
    let cancel = Cancellation {
        closed,
        revision: None,
    };
    for failed in [false, true] {
        let commands = Arc::new(StdMutex::new(Vec::new()));
        let result = runtime.block_on(probe::run(&Factory(commands.clone(), failed), &cancel));
        assert_eq!(result.is_err(), failed);
        let commands = commands.lock().expect("probe test lock");
        assert_eq!(commands.last().map(String::as_str), Some("shutdown"));
        if !failed {
            assert_eq!(&commands[..], &["uci", "isready", "shutdown"]);
        }
    }
}

/// Review construída de "1. e4 e5 *" pelos helpers existentes.
fn sample_review() -> Box<ReviewResult> {
    Box::new(config().initial_result.expect("built review"))
}

fn temp_pgn_path(name: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "engineroom-export-{name}-{}-{nanos}.pgn",
        std::process::id()
    ))
}

fn export_command(id: u64, path: std::path::PathBuf) -> Command {
    Command::ExportPgn {
        request_id: id,
        path,
        pgn: "1. e4 e5 *".into(),
        review: sample_review(),
        policy: Default::default(),
    }
}

fn export_event(
    seen: &Seen,
    request_id: u64,
) -> Option<&std::result::Result<std::path::PathBuf, BackendError>> {
    seen.data.iter().find_map(|event| match event {
        DataEvent::PgnExport {
            request_id: id,
            result,
        } if *id == request_id => Some(result),
        _ => None,
    })
}

#[test]
fn panicking_play_jobs_publish_task_failed() {
    let (backend, wake) = make_backend(Arc::new(PanickingFactory), None);
    let mut seen = Seen::default();
    backend.send(play_move(10)).unwrap();
    backend.send(play_aid(11)).unwrap();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            s.data.iter().any(|e| {
                matches!(
                    e,
                    DataEvent::PlayMove(10, Err(BackendError::TaskFailed(TaskKind::Play)))
                )
            }) && s.data.iter().any(|e| {
                matches!(
                    e,
                    DataEvent::PlayAid(11, Err(BackendError::TaskFailed(TaskKind::Aid)))
                )
            })
        },
        "falhas de tarefas de partida publicadas",
    );
    let failure = seen
        .data
        .iter()
        .find_map(|e| match e {
            DataEvent::PlayMove(10, Err(error)) => Some(error.to_string()),
            _ => None,
        })
        .expect("play failure");
    assert_eq!(failure, "A tarefa de partida falhou inesperadamente.");
}

struct PanickingFactory;
impl EngineFactory for PanickingFactory {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        panic!("boom na sonda")
    }
}

#[test]
fn panicking_probe_publishes_task_failed() {
    let (backend, wake) = make_backend(Arc::new(PanickingFactory), None);
    let mut seen = Seen::default();
    backend.send(Command::StartProbe).expect("probe");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            s.data.iter().any(|e| {
                matches!(
                    e,
                    DataEvent::Probe(Err(BackendError::TaskFailed(TaskKind::Probe)))
                )
            })
        },
        "falha da sonda publicada",
    );
    let failure = seen
        .data
        .iter()
        .find_map(|e| match e {
            DataEvent::Probe(Err(error)) => Some(error.to_string()),
            _ => None,
        })
        .expect("probe failure");
    assert_eq!(
        failure,
        "A tarefa de diagnóstico do motor falhou inesperadamente."
    );
}

#[test]
fn export_success_writes_file_and_publishes_ok_path() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    let path = temp_pgn_path("ok");
    backend
        .send(export_command(1, path.clone()))
        .expect("export");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| matches!(export_event(s, 1), Some(Ok(_))),
        "exportação concluída",
    );
    match export_event(&seen, 1) {
        Some(Ok(written)) => assert_eq!(written, &path),
        other => panic!("expected Ok(path), got {other:?}"),
    }
    let written = std::fs::read_to_string(&path).expect("exported file");
    assert!(written.contains("[Event"), "tags preservadas: {written}");
    assert!(written.contains("1. e4"), "movetext: {written}");
    assert!(written.trim_end().ends_with('*'));
    std::fs::remove_file(&path).expect("cleanup");
}

#[test]
fn export_io_failure_publishes_structured_export_error() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    let path = temp_pgn_path("missing").join("review.pgn");
    backend
        .send(export_command(2, path.clone()))
        .expect("export");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            matches!(
                export_event(s, 2),
                Some(Err(BackendError::Export(
                    crate::export::ExportError::Io { .. }
                )))
            )
        },
        "falha de exportação publicada",
    );
    let Some(Err(BackendError::Export(crate::export::ExportError::Io { kind, .. }))) =
        export_event(&seen, 2)
    else {
        panic!("expected structured Io export error")
    };
    assert_eq!(*kind, std::io::ErrorKind::NotFound);
    assert!(!path.exists());
}

#[test]
fn export_review_mismatch_publishes_structured_error() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    let path = temp_pgn_path("mismatch");
    backend
        .send(Command::ExportPgn {
            request_id: 3,
            path: path.clone(),
            pgn: "1. d4 d5 *".into(),
            review: sample_review(),
            policy: Default::default(),
        })
        .expect("export");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            matches!(
                export_event(s, 3),
                Some(Err(BackendError::Export(
                    crate::export::ExportError::ReviewMismatch
                )))
            )
        },
        "incompatibilidade publicada",
    );
    assert!(!path.exists());
}

fn worksheet_policy() -> crate::export::ExportPolicy {
    crate::export::ExportPolicy {
        annotations: crate::export::Annotations::Luau(crate::export::LuauPolicy::Custom {
            source: "return { annotations = { { ply = 2, commentBefore = 'Qual o lance?' } } }"
                .into(),
            engine_lines: false,
        }),
        focus_side: crate::review::types::FocusSide::Black,
    }
}

#[test]
fn luau_export_and_preview_run_on_the_export_queue_and_agree() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    let path = temp_pgn_path("luau");
    backend
        .send(Command::PreviewAnnotations {
            request_id: 9,
            pgn: "1. e4 e5 *".into(),
            review: sample_review(),
            policy: worksheet_policy(),
        })
        .expect("preview");
    backend
        .send(Command::ExportPgn {
            request_id: 4,
            path: path.clone(),
            pgn: "1. e4 e5 *".into(),
            review: sample_review(),
            policy: worksheet_policy(),
        })
        .expect("export");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            matches!(export_event(s, 4), Some(Ok(_)))
                && s.data
                    .iter()
                    .any(|event| matches!(event, DataEvent::AnnotationPreview { .. }))
        },
        "prévia e exportação Luau concluídas",
    );
    let preview = seen
        .data
        .iter()
        .find_map(|event| match event {
            DataEvent::AnnotationPreview {
                request_id: 9,
                result: Ok(annotated),
            } => Some(annotated),
            _ => None,
        })
        .expect("preview answered under its request ID");
    let written = std::fs::read_to_string(&path).expect("exported file");
    assert_eq!(written, preview.pgn, "file is the previewed PGN");
    assert!(written.contains("{Qual o lance?} e5"), "{written}");
    assert_eq!(
        preview.plies[1].comment_before.as_deref(),
        Some("Qual o lance?")
    );
    std::fs::remove_file(&path).expect("cleanup");
}

#[test]
fn failing_luau_preview_reports_a_structured_script_error() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let mut seen = Seen::default();
    backend
        .send(Command::PreviewAnnotations {
            request_id: 1,
            pgn: "1. e4 e5 *".into(),
            review: sample_review(),
            policy: crate::export::ExportPolicy {
                annotations: crate::export::Annotations::Luau(crate::export::LuauPolicy::Custom {
                    source: "while true do end".into(),
                    engine_lines: false,
                }),
                focus_side: Default::default(),
            },
        })
        .expect("preview");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            s.data.iter().any(|event| {
                matches!(
                    event,
                    DataEvent::AnnotationPreview {
                        request_id: 1,
                        result: Err(BackendError::Export(crate::export::ExportError::Limit(_))),
                    }
                )
            })
        },
        "limite da prévia publicado",
    );
}

fn gated_export_backend(ignore_cancel: bool) -> (Backend, mpsc::Receiver<()>, Arc<ExportGate>) {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let gate = ExportGate::new(ignore_cancel);
    backend.inner.set_export_gate(Some(gate.clone()));
    (backend, wake, gate)
}

#[test]
fn full_export_queue_rejects_with_busy_exports_without_blocking() {
    let (backend, wake, gate) = gated_export_backend(false);
    let mut seen = Seen::default();
    let mut paths = Vec::new();
    for id in 1..=3 {
        let path = temp_pgn_path(&format!("busy{id}"));
        paths.push(path.clone());
        backend.send(export_command(id, path)).expect("export");
        // A primeira exportação passa a rodar (bloqueada no gate) antes
        // das próximas: as outras duas ocupam a fila limitada.
        if id == 1 {
            gate.wait_entered();
        }
    }
    let rejected = backend.send(export_command(4, temp_pgn_path("busy4")));
    assert!(matches!(rejected, Err(BackendError::Busy(Queue::Exports))));
    assert_eq!(
        rejected.unwrap_err().to_string(),
        "Fila de exportação ocupada; tente novamente."
    );
    gate.release();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| (1..=3).all(|id| matches!(export_event(s, id), Some(Ok(_)))),
        "exportações admitidas concluídas",
    );
    for path in &paths {
        assert!(path.exists());
        std::fs::remove_file(path).expect("cleanup");
    }
}

#[test]
fn cancelling_a_queued_export_publishes_cancelled_and_writes_no_file() {
    let (backend, wake, gate) = gated_export_backend(false);
    let mut seen = Seen::default();
    let path1 = temp_pgn_path("queued1");
    let path2 = temp_pgn_path("queued2");
    let path3 = temp_pgn_path("queued3");
    backend
        .send(export_command(1, path1.clone()))
        .expect("export 1");
    gate.wait_entered();
    backend
        .send(export_command(2, path2.clone()))
        .expect("export 2");
    backend
        .send(export_command(3, path3.clone()))
        .expect("export 3");
    backend
        .send(Command::CancelExport { request_id: 2 })
        .expect("cancel queued");
    gate.release();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            matches!(export_event(s, 1), Some(Ok(_)))
                && matches!(export_event(s, 2), Some(Err(BackendError::Cancelled)))
                && matches!(export_event(s, 3), Some(Ok(_)))
        },
        "cancelamento da enfileirada publicado",
    );
    assert!(path1.exists() && path3.exists());
    assert!(!path2.exists(), "exportação cancelada não grava arquivo");
    std::fs::remove_file(&path1).expect("cleanup");
    std::fs::remove_file(&path3).expect("cleanup");
}

#[test]
fn cancelling_a_running_export_publishes_cancelled_without_persisting() {
    let (backend, wake, gate) = gated_export_backend(false);
    let mut seen = Seen::default();
    let path = temp_pgn_path("running");
    backend
        .send(export_command(1, path.clone()))
        .expect("export");
    gate.wait_entered();
    backend
        .send(Command::CancelExport { request_id: 1 })
        .expect("cancel running");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| matches!(export_event(s, 1), Some(Err(BackendError::Cancelled))),
        "cancelamento em execução publicado",
    );
    std::thread::sleep(Duration::from_millis(50));
    assert!(!path.exists(), "cancelada antes de persistir não grava");
}

#[test]
fn export_mailbox_cancel_replaces_the_queued_start() {
    let mailbox = Mailbox::new(Queue::Exports, EXPORT_CAPACITY);
    mailbox
        .push(ExportIntent::Start {
            request_id: 7,
            path: temp_pgn_path("merge"),
            pgn: "1. e4 e5 *".into(),
            review: sample_review(),
            policy: Default::default(),
        })
        .expect("start");
    mailbox
        .push(ExportIntent::Cancel(7))
        .expect("cancel replaces");
    assert_eq!(mailbox.len(), 1);
    assert!(matches!(mailbox.try_pop(), Some(ExportIntent::Cancel(7))));
}

/// Fábrica falsa que registra cada porta criada e cada `shutdown`.
#[derive(Default)]
struct TrackingFactory {
    acquired: Arc<AtomicUsize>,
    shutdowns: Arc<AtomicUsize>,
    searches: Arc<AtomicUsize>,
    flags: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
}

struct TrackingPort {
    last: String,
    flag: Arc<AtomicBool>,
    shutdowns: Arc<AtomicUsize>,
    searches: Arc<AtomicUsize>,
}

impl EngineFactory for TrackingFactory {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        let flag = Arc::new(AtomicBool::new(false));
        self.flags.lock().expect("tracking lock").push(flag.clone());
        self.acquired.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Ok(Box::new(TrackingPort {
                last: String::new(),
                flag,
                shutdowns: self.shutdowns.clone(),
                searches: self.searches.clone(),
            }) as Box<dyn EnginePort>)
        })
    }
}

impl EnginePort for TrackingPort {
    fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, Result<()>> {
        self.last = command.to_owned();
        if command.starts_with("go ") {
            self.searches.fetch_add(1, Ordering::SeqCst);
        }
        Box::pin(async { Ok(()) })
    }
    fn next(&mut self) -> Task<'_, Result<String>> {
        let last = self.last.clone();
        Box::pin(async move {
            match last.as_str() {
                "uci" => Ok("uciok".into()),
                "isready" => Ok("readyok".into()),
                _ => std::future::pending().await,
            }
        })
    }
    fn shutdown(&mut self) -> Task<'_, ()> {
        self.flag.store(true, Ordering::SeqCst);
        self.shutdowns.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {})
    }
}

#[test]
fn drop_under_load_finishes_bounded_and_shuts_down_every_port() {
    let factory = Arc::new(TrackingFactory::default());
    let factory_port: Arc<dyn EngineFactory> = factory.clone();
    let (backend, _wake) = make_backend(factory_port, None);
    let gate = ExportGate::new(false);
    backend.inner.set_export_gate(Some(gate.clone()));

    // Sessões analisando ao vivo (busca pendente na porta falsa).
    for id in ["a", "b", "c"] {
        backend.send(open(id)).expect("open");
    }
    let (request, settings) = live("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    for id in ["a", "b", "c"] {
        backend
            .send(Command::AnalyzePosition {
                id: id.into(),
                request_id: 1,
                request: request.clone(),
                settings,
            })
            .expect("analyze");
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while factory.searches.load(Ordering::SeqCst) < 3 {
        assert!(Instant::now() < deadline, "live searches never started");
        std::thread::sleep(Duration::from_millis(5));
    }

    // Partidas em andamento aguardando cancelamento.
    backend.send(play_move(20)).unwrap();
    backend.send(play_aid(21)).unwrap();
    // Exportação em andamento, bloqueada no gate cooperativo.
    let export_path = temp_pgn_path("load");
    backend
        .send(export_command(99, export_path.clone()))
        .expect("export");
    gate.wait_entered();

    // Os jobs de partida adquirem a porta de forma assíncrona.
    let deadline = Instant::now() + Duration::from_secs(10);
    while factory.acquired.load(Ordering::SeqCst) < 5 {
        assert!(Instant::now() < deadline, "play jobs never acquired a port");
        std::thread::sleep(Duration::from_millis(5));
    }
    let acquired_before = factory.acquired.load(Ordering::SeqCst);
    let started = Instant::now();
    drop(backend);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "drop sob carga demorou {:?}",
        started.elapsed()
    );
    let flags = factory.flags.lock().expect("tracking lock").clone();
    assert_eq!(flags.len(), acquired_before);
    assert!(
        flags.iter().all(|flag| flag.load(Ordering::SeqCst)),
        "toda porta adquirida deve receber shutdown antes do drop retornar"
    );
}

#[test]
fn drop_with_stuck_blocking_export_respects_the_grace_deadline() {
    let (backend, _wake, gate) = gated_export_backend(true);
    backend
        .send(export_command(1, temp_pgn_path("stuck")))
        .expect("export");
    gate.wait_entered();
    let handle = backend.handle();
    let started = Instant::now();
    drop(backend);
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "drop com spawn_blocking travado demorou {:?}",
        started.elapsed()
    );
    assert!(matches!(
        handle.send(export_command(2, temp_pgn_path("stuck2"))),
        Err(BackendError::Closed)
    ));
}

#[test]
fn drop_bounds_an_engine_job_that_ignores_cancellation() {
    struct StuckFactory(mpsc::Sender<()>);
    impl EngineFactory for StuckFactory {
        fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
            self.0.send(()).unwrap();
            Box::pin(std::future::pending())
        }
    }
    let (started, acquired) = mpsc::channel();
    let (backend, _wake) = make_backend(Arc::new(StuckFactory(started)), None);
    backend.send(play_move(1)).unwrap();
    // Cancellation before acquisition would bypass the uncooperative factory.
    acquired
        .recv_timeout(Duration::from_secs(5))
        .expect("acquisition started");
    let started = std::time::Instant::now();
    drop(backend);
    let elapsed = started.elapsed();
    assert!(
        elapsed >= ENGINE_SHUTDOWN_GRACE.saturating_sub(Duration::from_secs(1))
            && elapsed < ENGINE_SHUTDOWN_GRACE + Duration::from_secs(3),
        "o encerramento deve esperar o motor só até o prazo: {elapsed:?}"
    );
}

#[test]
fn export_panic_publishes_a_single_task_failed() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    backend.inner.set_export_gate(Some(ExportGate::panicking()));
    let mut seen = Seen::default();
    let path = temp_pgn_path("panic");
    backend
        .send(export_command(1, path.clone()))
        .expect("export");
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            matches!(
                export_event(s, 1),
                Some(Err(BackendError::TaskFailed(TaskKind::Export)))
            )
        },
        "falha de exportação publicada",
    );
    backend
        .send(Command::CancelExport { request_id: 1 })
        .expect("late cancel");
    std::thread::sleep(Duration::from_millis(100));
    for event in backend.drain() {
        assert!(
            !matches!(event, BackendEvent::Data(DataEvent::PgnExport { .. })),
            "um único desfecho por exportação: {event:?}"
        );
    }
    assert!(!path.exists());
}

mod puzzles;

#[test]
fn shutdown_cancels_other_searches_before_waiting_on_a_stuck_close() {
    let (entered, started) = mpsc::channel();
    let gate = Arc::new(tokio::sync::Notify::new());
    let repo = Arc::new(GatedRepo {
        gated: AtomicBool::new(true),
        entered: Mutex::new(entered),
        release: gate.clone(),
    });
    let factory = Arc::new(TrackingFactory::default());
    let (backend, wake) = backend_with_repo(factory.clone(), repo, None);
    let mut seen = Seen::default();
    for id in ["a", "b"] {
        backend.send(open(id)).unwrap();
        wait_for(&wake, &backend, &mut seen, |s| s.opened(id) == 1, "opened");
    }
    let (request, settings) = live("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1");
    backend
        .send(Command::AnalyzePosition {
            id: "b".into(),
            request_id: 1,
            request,
            settings,
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while factory.searches.load(Ordering::SeqCst) == 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    backend.send(close("a")).unwrap();
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    let dropping = std::thread::spawn(move || drop(backend));
    let deadline = Instant::now() + Duration::from_secs(3);
    while factory.shutdowns.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    let stopped = factory.shutdowns.load(Ordering::SeqCst);
    gate.notify_one();
    dropping.join().unwrap();
    assert_eq!(stopped, 1, "B should stop while A is still draining");
}

#[test]
fn history_shutdown_skips_waiting_queries_but_preserves_writes() {
    let (entered, started) = mpsc::channel();
    let release = Arc::new(tokio::sync::Notify::new());
    let library = Arc::new(GatedLibrary {
        entered,
        release: release.clone(),
    });
    let (backend, _wake) = make_backend(Arc::new(NoEngine), Some(library));
    backend
        .query(Query::ListGames(GameList::default()))
        .unwrap();
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    backend
        .query(Query::LoadGame {
            id: 1,
            reanalyze: false,
            request_id: 1,
        })
        .unwrap();
    backend.query(Query::StorageStats).unwrap();
    backend.send(Command::DeleteGame(1)).unwrap();
    let handle = backend.handle();
    handle.inner.history.close();
    release.notify_one();
    drop(backend);
    let mut seen = Seen::default();
    seen.pull(&handle);
    assert!(matches!(
        seen.data.as_slice(),
        [
            DataEvent::Games {
                result: Ok(_),
                append: false,
                ..
            },
            DataEvent::Deleted(1, Ok(()))
        ]
    ));
}
