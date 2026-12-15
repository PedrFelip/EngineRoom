//! Opt-in runtime metrics: intake occupancy and cancellation/close/shutdown latency.
//!
//! Drives a real [`Backend`] (actors, mailboxes, outbox, `ReviewSessions`)
//! through the public [`Command`] API with an in-process engine whose searches
//! never finish on their own, so every measured teardown is caused by the
//! command under test. No Stockfish process is started: the latencies cover
//! the backend's own path up to the engine port, not process exit (the real
//! process gate is `engineroom-uci`'s `real_process_lifecycle`).
//!
//! Endpoints: `live-cancel` stops when the pending engine read is dropped,
//! before the session discards its pipeline and shuts the port down;
//! `close-after-cancel` is the close sent right after that, so it also covers
//! the rest of the cancellation; `close-searching` and `shutdown-*` end at
//! the backend's `Closed`/shutdown acknowledgement.
//!
//! ```sh
//! ENGINE_ROOM_METRICS_OUT=metrics.jsonl cargo test --release --locked \
//!   -p engineroom-backend runtime_metrics -- --ignored --test-threads=1
//! ```
use crate::{
    db::mode::Mode,
    review::{
        core,
        engine::{Cancellation, EngineFactory, EnginePort, Task},
        repository::Repository,
        types::{
            AnalysisKind, EngineTier, LiveRequest, LiveSettings, RawPosition, Result, ReviewConfig,
            ReviewResult,
        },
    },
    runtime::{Backend, BackendError, BackendEvent, Command, Config, Lifecycle},
};
use engineroom_metrics::{Kind, Report, Samples};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Hang detector only; a healthy run never waits this long.
const WATCHDOG: Duration = Duration::from_secs(10);
const FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// What the fake engine reports to the measuring thread.
enum Signal {
    /// A `go` reached the port.
    Searching,
    /// The pending search read was abandoned (cancellation took effect).
    Abandoned(Instant),
    /// The port was shut down.
    Shutdown,
}

#[derive(Clone)]
struct Engine {
    signals: Arc<Mutex<mpsc::Sender<Signal>>>,
    ports: Arc<AtomicUsize>,
}

impl Engine {
    fn send(&self, signal: Signal) {
        let _ = self.signals.lock().expect("signal lock").send(signal);
    }
}

struct Port {
    engine: Engine,
    last: String,
}

/// Dropped with the pending search read: the moment cancellation reached the port.
struct Abandon(Engine);

impl Drop for Abandon {
    fn drop(&mut self) {
        self.0.send(Signal::Abandoned(Instant::now()));
    }
}

impl EngineFactory for Engine {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        self.ports.fetch_add(1, Ordering::SeqCst);
        let engine = self.clone();
        Box::pin(async move {
            Ok(Box::new(Port {
                engine,
                last: String::new(),
            }) as Box<dyn EnginePort>)
        })
    }
}

impl EnginePort for Port {
    fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, Result<()>> {
        if command.starts_with("go ") {
            self.engine.send(Signal::Searching);
        }
        self.last = command.to_owned();
        Box::pin(async { Ok(()) })
    }
    fn next(&mut self) -> Task<'_, Result<String>> {
        let reply = match self.last.as_str() {
            "uci" => Some("uciok"),
            "isready" => Some("readyok"),
            "stop" => Some("bestmove e2e4"),
            _ => None,
        };
        let engine = self.engine.clone();
        Box::pin(async move {
            match reply {
                Some(reply) => Ok(reply.to_owned()),
                None if self.last.starts_with("go ") => {
                    let _abandon = Abandon(engine);
                    std::future::pending().await
                }
                None => std::future::pending().await,
            }
        })
    }
    fn shutdown(&mut self) -> Task<'_, ()> {
        self.engine.send(Signal::Shutdown);
        Box::pin(async {})
    }
}

struct NoCache;
impl Repository for NoCache {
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
        Box::pin(async {})
    }
}

/// The harness never imports from Chess.com; any request is a harness bug.
struct NoHttp;
impl crate::imports::Http for NoHttp {
    fn get<'a>(
        &'a self,
        url: &'a str,
        _: usize,
    ) -> Pin<Box<dyn Future<Output = crate::imports::Result<Vec<u8>>> + Send + 'a>> {
        unreachable!("runtime metrics never request {url}")
    }
}

struct Harness {
    backend: Option<Backend>,
    wake: mpsc::Receiver<()>,
    signals: mpsc::Receiver<Signal>,
    lifecycle: Vec<Lifecycle>,
}

fn review_config() -> ReviewConfig {
    let pgn = "1. e4 e5 *";
    let game = core::extract(pgn).expect("legal PGN");
    let raw = game
        .fens
        .iter()
        .map(|fen| core::terminal_raw(fen, 0))
        .collect::<Vec<_>>();
    ReviewConfig {
        pgn: pgn.into(),
        meta: game.meta.clone(),
        engine: EngineTier {
            id: "metrics".into(),
            depth: 3,
            label: String::new(),
            hint: String::new(),
        },
        mode: Mode::Depth,
        analysis_kind: AnalysisKind::Manual,
        movetime_ms: None,
        lines: 1,
        // Restored review: opening never starts a full analysis.
        initial_result: Some(core::build(&game, &raw).expect("valid review")),
    }
}

fn analyze(id: &str, request_id: u64) -> Command {
    Command::AnalyzePosition {
        id: id.into(),
        request_id,
        request: LiveRequest {
            fen: FEN.into(),
            variation_node_id: None,
            source_fen: None,
            source_analysis: None,
            search_moves: Vec::new(),
        },
        settings: LiveSettings {
            // The longest valid search: a measured teardown is never its timeout.
            search_seconds: 30,
            lines: 1,
            threads_auto: false,
            threads: 1,
            memory_mb: 16,
            move_feedback_enabled: false,
            fast_pass: false,
        },
    }
}

impl Harness {
    fn new() -> Self {
        let (signal_tx, signals) = mpsc::channel();
        let engine = Engine {
            signals: Arc::new(Mutex::new(signal_tx)),
            ports: Arc::new(AtomicUsize::new(0)),
        };
        let (wake_tx, wake) = mpsc::channel();
        let config = Config::new(
            Arc::new(engine),
            Arc::new(NoCache),
            Arc::new(move || {
                let _ = wake_tx.send(());
            }),
            Arc::new(NoHttp),
        );
        Self {
            backend: Some(Backend::new(config).expect("backend")),
            wake,
            signals,
            lifecycle: Vec::new(),
        }
    }

    fn backend(&self) -> &Backend {
        self.backend.as_ref().expect("backend running")
    }

    fn send(&self, command: Command) {
        self.backend().send(command).expect("command admitted");
    }

    fn pull(&mut self) -> usize {
        let events = self.backend().drain();
        let drained = events.len();
        for event in events {
            if let BackendEvent::Lifecycle(event) = event {
                self.lifecycle.push(event);
            }
        }
        drained
    }

    fn wait_lifecycle(&mut self, what: &str, done: impl Fn(&Lifecycle) -> bool) -> Instant {
        let deadline = Instant::now() + WATCHDOG;
        loop {
            self.pull();
            if let Some(index) = self.lifecycle.iter().position(&done) {
                self.lifecycle.remove(index);
                return Instant::now();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "watchdog: {what}");
            let _ = self.wake.recv_timeout(left);
        }
    }

    fn open(&mut self, id: &str) {
        self.send(Command::OpenReview {
            id: id.into(),
            config: review_config(),
        });
        self.wait_lifecycle(
            "opened",
            |e| matches!(e, Lifecycle::Opened { id: x } if x == id),
        );
    }

    fn close(&mut self, id: &str) -> Duration {
        let start = Instant::now();
        self.send(Command::CloseReview { id: id.into() });
        let end = self.wait_lifecycle(
            "closed",
            |e| matches!(e, Lifecycle::Closed { id: x } if x == id),
        );
        end - start
    }

    fn signal(&self, what: &str, wanted: impl Fn(&Signal) -> Option<Instant>) -> Instant {
        let deadline = Instant::now() + WATCHDOG;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let signal = self
                .signals
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("watchdog: {what}"));
            if let Some(at) = wanted(&signal) {
                return at;
            }
        }
    }

    fn searching(&self) {
        let now = Instant::now();
        self.signal("search start", |s| {
            matches!(s, Signal::Searching).then_some(now)
        });
    }

    fn drain_signals(&self) {
        while self.signals.try_recv().is_ok() {}
    }
}

fn micros(duration: Duration) -> u64 {
    duration.as_micros() as u64
}

#[test]
#[ignore = "opt-in runtime metrics"]
fn runtime_metrics_cancel_close_and_shutdown() {
    const ROUNDS: usize = 64;
    let report = Report::from_env("runtime");
    let mut harness = Harness::new();
    let mut cancel = Samples::with_capacity(ROUNDS);
    let mut close_after_cancel = Samples::with_capacity(ROUNDS);
    let mut close_busy = Samples::with_capacity(ROUNDS);
    for round in 0..ROUNDS {
        // Cancellation of an in-flight live search, up to the abandoned read.
        let id = format!("cancel-{round}");
        harness.open(&id);
        harness.send(analyze(&id, 1));
        harness.searching();
        let start = Instant::now();
        harness.send(Command::CancelLive {
            id: id.clone(),
            request_id: 2,
        });
        let at = harness.signal("cancel", |s| match s {
            Signal::Abandoned(at) => Some(*at),
            _ => None,
        });
        cancel.push(micros(at.saturating_duration_since(start)));
        close_after_cancel.push(micros(harness.close(&id)));
        harness.drain_signals();

        // Closing a session whose search is still running.
        let id = format!("close-{round}");
        harness.open(&id);
        harness.send(analyze(&id, 1));
        harness.searching();
        close_busy.push(micros(harness.close(&id)));
        harness.drain_signals();
    }
    report.summary(
        "live-cancel",
        "latency",
        "us",
        Kind::Timing,
        &cancel.summary(),
    );
    report.summary(
        "close-after-cancel",
        "latency",
        "us",
        Kind::Timing,
        &close_after_cancel.summary(),
    );
    report.summary(
        "close-searching",
        "latency",
        "us",
        Kind::Timing,
        &close_busy.summary(),
    );

    // Shutdown with eight sessions searching: `Drop` returns only after every
    // engine port was shut down.
    const SESSIONS: usize = 8;
    let mut shutdown = Samples::with_capacity(8);
    for _ in 0..8 {
        let mut harness = Harness::new();
        for session in 0..SESSIONS {
            let id = format!("s{session}");
            harness.open(&id);
            harness.send(analyze(&id, 1));
            harness.searching();
        }
        harness.drain_signals();
        let backend = harness.backend.take().expect("backend");
        let start = Instant::now();
        drop(backend);
        shutdown.push(micros(start.elapsed()));
        let ports = std::iter::from_fn(|| harness.signals.try_recv().ok())
            .filter(|s| matches!(s, Signal::Shutdown))
            .count();
        assert_eq!(ports, SESSIONS, "every searching port is shut down by Drop");
    }
    report.summary(
        "shutdown-8-searching",
        "latency",
        "us",
        Kind::Timing,
        &shutdown.summary(),
    );
}

#[test]
#[ignore = "opt-in runtime metrics"]
fn runtime_metrics_intake_occupancy() {
    // Eight windows navigating quickly: each keystroke sends a newer live
    // request, which replaces the same session's queued one.
    const SESSIONS: usize = 8;
    const STEPS: u64 = 200;
    let report = Report::from_env("runtime");
    let mut harness = Harness::new();
    let ids: Vec<String> = (0..SESSIONS).map(|i| format!("nav-{i}")).collect();
    for id in &ids {
        harness.open(id);
    }
    let mut occupancy = Samples::with_capacity(SESSIONS * STEPS as usize);
    let mut drained = Samples::with_capacity(STEPS as usize);
    let mut busy = 0_u64;
    for step in 1..=STEPS {
        for id in &ids {
            match harness.backend().send(analyze(id, step)) {
                Ok(()) => {}
                Err(BackendError::Busy(_)) => busy += 1,
                Err(error) => panic!("navigation rejected: {error}"),
            }
            occupancy.push(harness.backend().handle.inner.sessions.len() as u64);
        }
        drained.push(harness.pull() as u64);
        harness.drain_signals();
    }
    report.summary(
        "navigate-8x200",
        "session_queue_depth",
        "intents",
        Kind::Scheduling,
        &occupancy.summary(),
    );
    report.summary(
        "navigate-8x200",
        "outbox_events_per_drain",
        "events",
        Kind::Scheduling,
        &drained.summary(),
    );
    report.value(
        "navigate-8x200",
        "busy_rejections",
        "count",
        Kind::Scheduling,
        busy,
    );
    let capacity = super::super::SESSION_CAPACITY as u64;
    assert!(
        occupancy.summary().max <= capacity,
        "the session mailbox never exceeds its capacity"
    );
    for id in &ids {
        harness.close(id);
    }
}
