use super::*;
use crate::puzzles::{
    Attempt, History, Loaded, Overview, Puzzle, PuzzleStore, Recent, Score, StoreResult,
    UpdateSource,
};
use std::sync::{Mutex, atomic::AtomicBool};

/// Logs calls. `history` blocks until released and `update` until cancelled.
#[derive(Default)]
struct FakeStore {
    log: Mutex<Vec<String>>,
    released: AtomicBool,
    /// `update` ignores its cancellation, like a stuck download.
    stuck: bool,
}
impl FakeStore {
    fn note(&self, call: impl Into<String>) {
        self.log.lock().unwrap().push(call.into());
    }
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn await_call(&self, call: &str) {
        for _ in 0..1000 {
            if self.log().iter().any(|c| c == call) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{call} never ran");
    }
}
impl PuzzleStore for FakeStore {
    fn load(&self) -> StoreResult<Loaded> {
        panic!("broken store")
    }
    fn next(&self, _: i32, _: Option<&str>, _: &Recent) -> StoreResult<Puzzle> {
        self.note("next");
        Err("vazia".into())
    }
    fn overview(&self, _: History) -> StoreResult<Overview> {
        self.note("overview");
        Err("sem perfil".into())
    }
    fn history(&self, page: usize) -> StoreResult<Vec<Attempt>> {
        self.note(format!("history {page}"));
        while !self.released.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(Vec::new())
    }
    fn record(&self, score: Score, _: &Attempt, _: Option<i64>) -> StoreResult<()> {
        self.note(format!("record {}", score.tries));
        Ok(())
    }
    fn set_goal(&self, solves: u32) -> StoreResult<()> {
        self.note(format!("goal {solves}"));
        Ok(())
    }
    fn update(
        &self,
        _: &UpdateSource,
        progress: &dyn Fn(usize),
        cancel: &AtomicBool,
    ) -> StoreResult<Option<usize>> {
        self.note("update");
        progress(4096);
        while self.stuck || !cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Err("interrompida".into())
    }
}

fn backend(store: Option<Arc<FakeStore>>) -> (Backend, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    let (started, _) = mpsc::channel();
    let mut config = Config::new(
        Arc::new(WaitingProbe {
            started,
            stopped: Arc::default(),
        }),
        Arc::new(MemoryRepo::default()),
        Arc::new(move || {
            let _ = tx.send(());
        }),
        Arc::new(crate::host::adapters::ChessComHttp::new().expect("test http")),
    );
    config.puzzles = store.map(|store| store as Arc<dyn PuzzleStore>);
    (Backend::new(config).expect("create backend"), rx)
}
fn record(tries: i64) -> Command {
    Command::RecordPuzzle {
        score: Score {
            tries,
            ..Default::default()
        },
        attempt: Attempt {
            id: "a".into(),
            difficulty: 1500,
            outcome: "Acerto".into(),
            seconds: 1,
            delta: 1,
            xp: 1,
            date: String::new(),
        },
        daily: None,
    }
}
fn events(seen: &Seen, matches: impl Fn(&PuzzleEvent) -> bool) -> usize {
    seen.data
        .iter()
        .filter(|e| matches!(e, DataEvent::Puzzle(e) if matches(e)))
        .count()
}

#[test]
fn a_full_puzzle_queue_refuses_reads_but_never_an_attempt() {
    let store = Arc::new(FakeStore::default());
    let (backend, _wake) = backend(Some(store.clone()));
    backend.query(Query::PuzzleHistory { page: 0 }).unwrap();
    store.await_call("history 0");
    for _ in 0..PUZZLE_CAPACITY {
        backend
            .query(Query::PuzzleOverview(History::default()))
            .unwrap();
    }
    assert!(matches!(
        backend.query(Query::PuzzleOverview(History::default())),
        Err(BackendError::Busy(Queue::Puzzles))
    ));
    for tries in 1..=3 {
        backend.send(record(tries)).unwrap();
    }
    backend.send(Command::SetPuzzleGoal(20)).unwrap();
    store.released.store(true, Ordering::SeqCst);
    store.await_call("overview");
    assert_eq!(
        store.log()[..6],
        [
            "history 0",
            "record 1",
            "record 2",
            "record 3",
            "goal 20",
            "overview"
        ]
    );
}

#[test]
fn shutdown_saves_attempts_and_skips_reads() {
    let store = Arc::new(FakeStore::default());
    let (backend, _wake) = backend(Some(store.clone()));
    let handle = backend.handle();
    backend.query(Query::PuzzleHistory { page: 0 }).unwrap();
    store.await_call("history 0");
    backend
        .query(Query::PuzzleOverview(History::default()))
        .unwrap();
    backend.send(record(1)).unwrap();
    let release = store.clone();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        release.released.store(true, Ordering::SeqCst);
    });
    drop(backend);
    releaser.join().unwrap();
    assert_eq!(store.log(), ["history 0", "record 1"]);
    assert!(matches!(handle.send(record(2)), Err(BackendError::Closed)));
    assert!(matches!(
        handle.send(Command::UpdatePuzzles(UpdateSource::Lichess)),
        Err(BackendError::Closed)
    ));
}

#[test]
fn an_update_runs_alone_reports_progress_and_can_be_cancelled() {
    let store = Arc::new(FakeStore::default());
    let (backend, wake) = backend(Some(store.clone()));
    let update = || backend.send(Command::UpdatePuzzles(UpdateSource::Lichess));
    update().unwrap();
    assert!(matches!(
        update(),
        Err(BackendError::Busy(Queue::PuzzleUpdates))
    ));
    // The other queue keeps working during the update.
    backend.send(record(1)).unwrap();
    let mut seen = Seen::default();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            events(s, |e| matches!(e, PuzzleEvent::Saved(Ok(())))) == 1
                && events(s, |e| matches!(e, PuzzleEvent::UpdateProgress(4096))) == 1
        },
        "progress and save",
    );
    backend.send(Command::CancelPuzzleUpdate).unwrap();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            events(s, |e| {
                matches!(e, PuzzleEvent::Updated(Err(BackendError::Cancelled)))
            }) == 1
        },
        "cancelled update",
    );
    // The slot is free again and shutdown stops the second one.
    update().expect("a new update after the outcome");
}

#[test]
fn a_stuck_download_does_not_hold_the_shutdown() {
    let store = Arc::new(FakeStore {
        stuck: true,
        ..Default::default()
    });
    let (backend, _wake) = backend(Some(store.clone()));
    backend
        .send(Command::UpdatePuzzles(UpdateSource::Lichess))
        .unwrap();
    store.await_call("update");
    let start = Instant::now();
    drop(backend);
    assert!(start.elapsed() < PUZZLE_UPDATE_GRACE + Duration::from_secs(2));
}

#[test]
fn failures_are_typed_and_the_actor_survives_a_panic() {
    let store = Arc::new(FakeStore::default());
    let (backend, wake) = backend(Some(store));
    backend.query(Query::LoadPuzzles).unwrap();
    backend
        .query(Query::NextPuzzle {
            rating: 1500,
            topic: Some("fork"),
            recent: Box::default(),
        })
        .unwrap();
    let mut seen = Seen::default();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            events(s, |e| {
                matches!(
                    e,
                    PuzzleEvent::Loaded(Err(BackendError::TaskFailed(TaskKind::Puzzles)))
                )
            }) == 1
                && events(
                    s,
                    |e| matches!(e, PuzzleEvent::Next { topic: Some("fork"), result: Err(BackendError::Puzzle(m)) } if m == "vazia"),
                ) == 1
        },
        "typed failures",
    );
}

#[test]
fn a_host_without_puzzles_reports_them_unavailable() {
    let (backend, wake) = backend(None);
    assert!(matches!(
        backend.send(Command::UpdatePuzzles(UpdateSource::Lichess)),
        Err(BackendError::Unavailable(Service::Puzzles))
    ));
    backend.query(Query::LoadPuzzles).unwrap();
    let mut seen = Seen::default();
    wait_for(
        &wake,
        &backend,
        &mut seen,
        |s| {
            events(s, |e| {
                matches!(
                    e,
                    PuzzleEvent::Loaded(Err(BackendError::Unavailable(Service::Puzzles)))
                )
            }) == 1
        },
        "unavailable",
    );
}

#[test]
fn a_slow_host_sees_only_the_latest_progress() {
    let outbox = super::super::queue::Outbox::default();
    for n in [1, 2, 3] {
        outbox.push_data(DataEvent::Puzzle(PuzzleEvent::UpdateProgress(n)));
    }
    outbox.push_data(DataEvent::Puzzle(PuzzleEvent::Updated(Ok(None))));
    let events = outbox.drain(|_| None);
    assert!(matches!(
        events[..],
        [
            BackendEvent::Data(DataEvent::Puzzle(PuzzleEvent::UpdateProgress(3))),
            BackendEvent::Data(DataEvent::Puzzle(PuzzleEvent::Updated(Ok(None)))),
        ]
    ));
}
