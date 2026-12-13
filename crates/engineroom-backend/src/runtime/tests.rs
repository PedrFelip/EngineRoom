use super::*;
use crate::{
    db::mode::Mode,
    review::{
        core,
        engine::{EnginePort, Task},
        types::*,
    },
};
use engineroom_application::db::history::{
    GameCursor, GameHistory, GamePage, StorageManagement, StorageStats,
};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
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
    fn list_games(&self, _limit: usize, _cursor: Option<GameCursor>) -> Task<'_, Result<GamePage>> {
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
        Arc::new(crate::imports::ChessComHttp::new().expect("test http")),
    );
    config.history = history;
    (Backend::new(config).expect("create backend"), rx)
}

fn wait_until(wake: &mpsc::Receiver<()>, mut drain: impl FnMut() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if drain() {
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for {what}");
        wake.recv_timeout(remaining)
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
    }
}

#[test]
fn closed_session_queue_does_not_leave_a_registration() {
    let (mut backend, _wake) = make_backend(Arc::new(NoEngine), None);
    backend.session_intents.take();
    assert_eq!(backend.open("session", config()).unwrap_err(), CLOSED);
    assert!(!lock(&backend.registrations).contains_key("session"));
}

#[test]
fn lifecycle_and_generation_registration_survive_close_and_reopen() {
    let repo = Arc::new(MemoryRepo::default());
    let (backend, wake) = backend_with_repo(Arc::new(NoEngine), repo.clone(), None);
    backend.open("session", config()).expect("open");
    assert!(
        backend.open("session", config()).is_err(),
        "duplicate open must be rejected without replacing the registration"
    );
    wait_until(
        &wake,
        || {
            backend
                .drain_lifecycle()
                .iter()
                .any(|e| matches!(e, Lifecycle::Opened { id } if id == "session"))
        },
        "opened",
    );

    // Closing immediately must filter envelopes from the closed generation.
    backend.open("cancelled", config()).expect("open second");
    backend.close("cancelled".into());
    let mut saw_closed = false;
    wait_until(
        &wake,
        || {
            let events = backend.drain();
            assert!(
                events.iter().all(|e| e.session_id == "session"),
                "closed generation leaked an envelope"
            );
            saw_closed |= backend
                .drain_lifecycle()
                .iter()
                .any(|e| matches!(e, Lifecycle::Closed { id } if id == "cancelled"));
            saw_closed
        },
        "closed acknowledgement",
    );

    // The same ID can be reopened after close, as a new generation.
    backend.open("cancelled", config()).expect("reopen");
    wait_until(
        &wake,
        || {
            backend
                .drain_lifecycle()
                .iter()
                .any(|e| matches!(e, Lifecycle::Opened { id } if id == "cancelled"))
        },
        "reopened",
    );
    backend.close("cancelled".into());
    backend.close("session".into());
    let mut closed_count = 0;
    wait_until(
        &wake,
        || {
            closed_count += backend
                .drain_lifecycle()
                .into_iter()
                .filter(|e| matches!(e, Lifecycle::Closed { .. }))
                .count();
            closed_count >= 2
        },
        "both sessions closed",
    );
    assert!(repo.drains.load(Ordering::SeqCst) >= 2);
}

#[test]
fn missing_history_port_reports_unavailable_without_touching_sessions() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    backend.open("session", config()).expect("open");
    backend.list_games(None).expect("enqueue listing");
    backend.storage_stats().expect("enqueue stats");
    let mut saw_games = false;
    let mut saw_storage = false;
    wait_until(
        &wake,
        || {
            for event in backend.drain_data() {
                match event {
                    DataEvent::Games(Err(error), false) => {
                        assert_eq!(error, "Histórico indisponível");
                        saw_games = true;
                    }
                    DataEvent::Storage(Err(error)) => {
                        assert_eq!(error, "Armazenamento indisponível");
                        saw_storage = true;
                    }
                    _ => {}
                }
            }
            saw_games && saw_storage
        },
        "unavailable history results",
    );
    backend.close("session".into());
    wait_until(
        &wake,
        || {
            backend
                .drain_lifecycle()
                .iter()
                .any(|e| matches!(e, Lifecycle::Closed { id } if id == "session"))
        },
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
    backend.list_games(None).expect("enqueue listing");
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("history listing started");

    backend
        .open("session", config())
        .expect("open while history blocked");
    wait_until(
        &wake,
        || {
            backend
                .drain_lifecycle()
                .iter()
                .any(|e| matches!(e, Lifecycle::Opened { id } if id == "session"))
        },
        "opened while history blocked",
    );

    release.notify_one();
    wait_until(
        &wake,
        || {
            backend
                .drain_data()
                .into_iter()
                .any(|e| matches!(e, DataEvent::Games(Ok(_), false)))
        },
        "history result after release",
    );
    backend.close("session".into());
}

#[test]
fn file_queue_reads_and_reports_missing_files() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    let path = std::env::temp_dir().join(format!(
        "engineroom-backend-file-{}-{}.pgn",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos()
    ));
    std::fs::write(&path, "1. e4 e5 *").expect("write test PGN");
    backend.read_file(path.clone()).expect("enqueue read");
    wait_until(&wake, || !backend.drain_files().is_empty(), "file result");
    // The result above was consumed by the wait predicate; enqueue the
    // missing-file read and check its error through a fresh backend read.
    std::fs::remove_file(&path).expect("remove test PGN");
    backend.read_file(path).expect("enqueue missing read");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let results = backend.drain_files();
        if let Some(result) = results.into_iter().next() {
            assert!(result.is_err(), "missing file must fail");
            break;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "missing file read timed out");
        wake.recv_timeout(remaining).expect("missing file wake");
    }
}

#[test]
fn play_jobs_publish_unless_cancelled_and_drop_awaits_them() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    backend.spawn_play_move(1, |_factory, _cancel| async move { Ok("e2e4".to_string()) });
    backend.spawn_play_move(2, |_factory, cancel| async move {
        cancel.cancelled().await;
        Ok("d2d4".to_string())
    });
    backend.cancel_play(2);
    let mut events = Vec::new();
    wait_until(
        &wake,
        || {
            events.extend(backend.drain_data());
            events
                .iter()
                .any(|e| matches!(e, DataEvent::PlayMove(1, Ok(m)) if m == "e2e4"))
        },
        "uncancelled move",
    );
    // Observe all publications, including those in the first drain.
    let cancelled = lock(&backend.play_tasks).remove(&2).unwrap();
    backend.runtime.block_on(cancelled.task).unwrap();
    events.extend(backend.drain_data());
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, DataEvent::PlayMove(2, _))),
        "cancelled play job must not publish"
    );

    let stopped = Arc::new(AtomicUsize::new(0));
    let stopped_job = stopped.clone();
    backend.spawn_play_aid(3, move |_factory, cancel| async move {
        cancel.cancelled().await;
        stopped_job.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    });
    drop(backend);
    assert_eq!(
        stopped.load(Ordering::SeqCst),
        1,
        "drop must cancel and await the in-flight play job"
    );
}

#[test]
fn probe_publishes_error_and_duplicate_start_keeps_single_teardown() {
    let (backend, wake) = make_backend(Arc::new(NoEngine), None);
    backend.start_probe();
    wait_until(
        &wake,
        || {
            backend
                .drain_data()
                .iter()
                .any(|e| matches!(e, DataEvent::Probe(Err(_))))
        },
        "probe error",
    );

    let (started_tx, started_rx) = mpsc::channel();
    let stopped = Arc::new(AtomicUsize::new(0));
    let (backend, _wake) = make_backend(
        Arc::new(WaitingProbe {
            started: started_tx,
            stopped: stopped.clone(),
        }),
        None,
    );
    backend.start_probe();
    started_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("probe started");
    backend.start_probe();
    drop(backend);
    assert_eq!(
        stopped.load(Ordering::SeqCst),
        1,
        "exactly one probe must be cancelled and awaited"
    );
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
