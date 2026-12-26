use super::*;
use crate::review::{
    core,
    types::{Progress, ReviewError, ReviewErrorCode, WinPctUpdate},
};

fn envelope(session: &str, sequence: u64, request_id: Option<u64>, event: Event) -> Envelope {
    Envelope {
        session_id: session.into(),
        sequence,
        request_id,
        event,
    }
}

fn progress(completed: usize, update: Option<usize>) -> Event {
    Event::Progress {
        progress: Progress {
            stage: "review".into(),
            completed,
            total: 1_000,
            current_ply: completed,
            phase: None,
            cached_positions: 0,
            engine_positions: 0,
            remaining_budget_ms: None,
            update: update.map(|index| WinPctUpdate {
                index,
                win_pct: 50.0,
            }),
        },
    }
}

fn error() -> ReviewError {
    ReviewError::new(ReviewErrorCode::EngineExited, "test", "falhou")
}

fn completed() -> Event {
    let game = core::extract("1. e4 e5 *").expect("legal test PGN");
    let raw = game
        .fens
        .iter()
        .map(|fen| core::terminal_raw(fen, 0))
        .collect::<Vec<_>>();
    Event::Completed {
        result: core::build(&game, &raw).expect("valid result"),
    }
}

fn reviews(events: Vec<BackendEvent>) -> Vec<Envelope> {
    events
        .into_iter()
        .filter_map(|event| match event {
            BackendEvent::Review(envelope) => Some(envelope),
            _ => None,
        })
        .collect()
}

fn sequences(envelopes: &[Envelope]) -> Vec<u64> {
    envelopes.iter().map(|e| e.sequence).collect()
}

#[test]
fn progress_keeps_only_the_latest_value_per_slot_and_session() {
    let outbox = Outbox::default();
    outbox.push_review(1, envelope("a", 1, None, progress(1, None)));
    outbox.push_review(1, envelope("b", 2, None, progress(1, None)));
    outbox.push_review(1, envelope("a", 3, None, progress(2, Some(0))));
    outbox.push_review(1, envelope("a", 4, None, progress(3, None)));
    outbox.push_review(1, envelope("a", 5, None, progress(4, Some(0))));
    outbox.push_review(1, envelope("a", 6, None, progress(5, Some(1))));

    let drained = reviews(outbox.drain(|_| Some(1)));
    // Order and increasing sequences are preserved; superseded values go.
    assert_eq!(sequences(&drained), [2, 4, 5, 6]);
    assert_eq!(outbox.stats().coalesced, 2);
    let Event::Progress { progress } = &drained.last().expect("progress").event else {
        panic!("expected progress");
    };
    assert_eq!(progress.completed, 5, "the newest progress is delivered");
}

#[test]
fn newer_request_drops_superseded_live_results_but_keeps_warnings() {
    let outbox = Outbox::default();
    outbox.push_review(
        1,
        envelope("a", 1, Some(1), Event::LiveStarted { fen: "x".into() }),
    );
    outbox.push_review(1, envelope("a", 2, None, Event::Warning { error: error() }));
    outbox.push_review(
        1,
        envelope(
            "a",
            3,
            Some(1),
            Event::Error {
                error: error(),
                fen: Some("x".into()),
            },
        ),
    );
    outbox.push_review(
        1,
        envelope("b", 4, Some(1), Event::LiveStarted { fen: "y".into() }),
    );
    outbox.push_review(
        1,
        envelope("a", 5, Some(2), Event::LiveStarted { fen: "z".into() }),
    );

    let drained = reviews(outbox.drain(|_| Some(1)));
    assert_eq!(sequences(&drained), [2, 4, 5]);
    assert_eq!(outbox.stats().superseded, 2);
}

#[test]
fn terminal_events_survive_progress_saturation() {
    let outbox = Outbox::default();
    outbox.push_review(1, envelope("a", 1, None, Event::Warning { error: error() }));
    let total = SESSION_LIMIT as u64 + 50;
    for sequence in 2..total {
        let index = usize::try_from(sequence).expect("small index");
        outbox.push_review(
            1,
            envelope("a", sequence, None, progress(index, Some(index))),
        );
    }
    outbox.push_review(1, envelope("a", total, None, completed()));
    outbox.push_review(
        1,
        envelope(
            "a",
            total + 1,
            None,
            Event::Error {
                error: error(),
                fen: None,
            },
        ),
    );

    let drained = reviews(outbox.drain(|_| Some(1)));
    let progress = drained
        .iter()
        .filter(|e| matches!(e.event, Event::Progress { .. }))
        .count();
    assert_eq!(progress, SESSION_LIMIT, "progress backlog is bounded");
    assert_eq!(outbox.stats().evicted, 48);
    assert!(matches!(drained[0].event, Event::Warning { .. }));
    assert!(matches!(
        drained[drained.len() - 2].event,
        Event::Completed { .. }
    ));
    assert!(matches!(
        drained[drained.len() - 1].event,
        Event::Error { fen: None, .. }
    ));
    assert!(
        sequences(&drained).windows(2).all(|w| w[0] < w[1]),
        "sequences stay increasing"
    );
}

#[test]
fn drain_orders_categories_and_filters_stale_generations() {
    let outbox = Outbox::default();
    outbox.push_review(1, envelope("old", 1, None, completed()));
    outbox.push_review(2, envelope("live", 1, None, completed()));
    outbox.push_lifecycle(Lifecycle::Opened { id: "live".into() });
    outbox.push_file(Err(BackendError::File("x".into())));
    outbox.push_data(DataEvent::Deleted(1, Ok(())));
    outbox.push_import(imports::Event {
        request_id: "r".into(),
        body: imports::EventBody::Error {
            error: imports::ImportError::new(imports::ErrorCode::Cancelled, "Busca cancelada."),
        },
    });

    let drained = outbox.drain(|id| (id == "live").then_some(2));
    let kinds: Vec<_> = drained
        .iter()
        .map(|event| match event {
            BackendEvent::Import(_) => "import",
            BackendEvent::Data(_) => "data",
            BackendEvent::File(_) => "file",
            BackendEvent::Lifecycle(_) => "lifecycle",
            BackendEvent::Review(envelope) => {
                assert_eq!(envelope.session_id, "live");
                "review"
            }
        })
        .collect();
    assert_eq!(kinds, ["import", "data", "file", "lifecycle", "review"]);
    assert!(outbox.drain(|_| Some(2)).is_empty());
}

/// Minimal keyed intent: `(key, urgent)`; same keys replace each other.
#[derive(Debug, PartialEq)]
struct Item(&'static str, u32, bool);

impl Intent for Item {
    fn merge(&self, newer: &Self) -> Merge {
        if self.0 != newer.0 {
            Merge::Keep
        } else if self.2 || newer.2 {
            Merge::Stop
        } else {
            Merge::Replace
        }
    }
    fn urgent(&self) -> bool {
        self.2
    }
    fn follows(&self, earlier: &Self) -> bool {
        self.0 == earlier.0
    }
}

#[test]
fn mailbox_rejects_ordinary_work_when_full_but_admits_urgent_and_merges() {
    let mailbox = Mailbox::new(Queue::History, 2);
    mailbox.push(Item("a", 1, false)).expect("first");
    mailbox.push(Item("b", 1, false)).expect("second");
    assert!(matches!(
        mailbox.push(Item("c", 1, false)),
        Err(BackendError::Busy(Queue::History))
    ));
    // A superseding intent replaces in place even at capacity.
    mailbox.push(Item("a", 2, false)).expect("replace");
    // Urgent intents are always admitted.
    mailbox.push(Item("c", 1, true)).expect("urgent");
    assert_eq!(mailbox.len(), 3);
    assert_eq!(mailbox.try_pop(), Some(Item("c", 1, true)));
    assert_eq!(mailbox.try_pop(), Some(Item("a", 2, false)));
    assert_eq!(mailbox.try_pop(), Some(Item("b", 1, false)));
    mailbox.close();
    assert!(matches!(
        mailbox.push(Item("d", 1, true)),
        Err(BackendError::Closed)
    ));
}

#[test]
fn urgent_work_never_overtakes_earlier_work_of_its_own_key() {
    let mailbox = Mailbox::new(Queue::Sessions, 8);
    mailbox.push(Item("a", 1, false)).expect("a");
    mailbox.push(Item("b", 1, false)).expect("b");
    mailbox.push(Item("a", 2, true)).expect("urgent a");
    mailbox.push(Item("c", 1, true)).expect("urgent c");
    let order: Vec<_> = std::iter::from_fn(|| mailbox.try_pop()).collect();
    assert_eq!(
        order,
        [
            Item("c", 1, true),
            Item("a", 1, false),
            Item("a", 2, true),
            Item("b", 1, false),
        ]
    );
}

#[test]
fn closed_mailbox_delivers_queued_intents_before_ending() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    let mailbox = Mailbox::new(Queue::Files, 2);
    mailbox.push(Item("a", 1, false)).expect("queued");
    mailbox.close();
    runtime.block_on(async {
        assert_eq!(mailbox.recv().await, Some(Item("a", 1, false)));
        assert_eq!(mailbox.recv().await, None);
    });
}

/// Eight reviews publishing while the UI cannot drain. Each emits enough
/// distinct ply updates to exercise both replacement and eviction.
#[test]
#[ignore = "opt-in runtime metrics"]
fn runtime_metrics_progress_backlog() {
    use engineroom_metrics::{Kind, Report, Samples};
    let mut samples = Samples::default();
    let sessions = ["a", "b", "c", "d", "e", "f", "g", "h"];
    for round in 0..12 {
        let outbox = Outbox::default();
        let start = std::time::Instant::now();
        for ply in 0..SESSION_LIMIT + 32 {
            for id in sessions {
                for step in 0..2 {
                    outbox.push_review(
                        1,
                        envelope(id, (2 * ply + step) as u64, None, progress(ply, Some(ply))),
                    );
                }
            }
        }
        let events = outbox.drain(|_| Some(1));
        let elapsed = start.elapsed();
        assert_eq!(events.len(), sessions.len() * SESSION_LIMIT);
        assert_eq!(outbox.stats().evicted, 32 * sessions.len() as u64);
        assert_eq!(
            outbox.stats().coalesced,
            ((SESSION_LIMIT + 32) * sessions.len()) as u64
        );
        if round >= 2 {
            samples.push(elapsed.as_micros() as u64);
        }
    }
    Report::from_env("runtime").summary(
        "progress-backlog-8",
        "publish_and_drain",
        "us",
        Kind::Timing,
        &samples.summary(),
    );
}

#[test]
fn replacing_progress_at_capacity_does_not_evict_another_slot_or_generation() {
    let outbox = Outbox::default();
    for i in 0..SESSION_LIMIT {
        outbox.push_review(1, envelope("a", i as u64, None, progress(i, Some(i))));
    }
    outbox.push_review(2, envelope("a", 1, None, progress(1, Some(0))));
    outbox.push_review(1, envelope("a", 300, None, progress(300, Some(0))));
    assert_eq!(outbox.stats().coalesced, 1);
    assert_eq!(outbox.stats().evicted, 0);
    outbox.push_review(1, envelope("a", 301, None, progress(301, None)));
    let events = reviews(outbox.drain(|_| Some(1)));
    assert_eq!(events.len(), SESSION_LIMIT);
    assert_eq!(events[0].sequence, 2);
    assert_eq!(events[SESSION_LIMIT - 2].sequence, 300);
    assert_eq!(outbox.stats().evicted, 1);
}

#[tokio::test]
async fn ready_mailbox_shares_the_executor_without_losing_work() {
    let mailbox = Mailbox::new(Queue::Sessions, 512);
    for i in 0..512 {
        mailbox.push(Item("same", i, true)).unwrap();
    }
    let sibling = tokio::spawn(async {});
    let mut shared = false;
    for i in 0..512 {
        assert_eq!(mailbox.recv().await, Some(Item("same", i, true)));
        shared |= sibling.is_finished();
    }
    assert!(shared, "other tasks should run before the backlog empties");
    sibling.await.unwrap();
}
