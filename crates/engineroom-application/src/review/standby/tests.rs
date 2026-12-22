use super::*;
use crate::review::types::{ReviewError, ReviewErrorCode};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, AtomicUsize},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

#[derive(Default)]
struct Counters {
    spawned: AtomicUsize,
    terminated: AtomicUsize,
    /// New processes never answer `isready`.
    deaf: AtomicBool,
}

/// One fake process holding one share of a single-slot lease.
struct FakePort {
    counters: Arc<Counters>,
    replies: VecDeque<String>,
    deaf: bool,
    _permit: OwnedSemaphorePermit,
}

impl EnginePort for FakePort {
    fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, Result<()>> {
        Box::pin(async move {
            if command == "isready" && !self.deaf {
                self.replies.push_back("readyok".into());
            }
            Ok(())
        })
    }

    fn next(&mut self) -> Task<'_, Result<String>> {
        Box::pin(async move {
            match self.replies.pop_front() {
                Some(line) => Ok(line),
                None => std::future::pending().await,
            }
        })
    }

    fn shutdown(&mut self) -> Task<'_, ()> {
        Box::pin(async move {
            self.counters.terminated.fetch_add(1, Ordering::SeqCst);
        })
    }
}

struct FakeFactory {
    counters: Arc<Counters>,
    lease: Arc<Semaphore>,
}

impl EngineFactory for FakeFactory {
    fn acquire<'a>(&'a self, cancel: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        Box::pin(async move {
            let permit = tokio::select! {
                _ = cancel.cancelled() => return Err(ReviewError::cancelled()),
                permit = self.lease.clone().acquire_owned() => permit.map_err(|e| {
                    ReviewError::new(ReviewErrorCode::EngineSpawn, "fake", e)
                })?,
            };
            self.counters.spawned.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(FakePort {
                counters: self.counters.clone(),
                replies: VecDeque::new(),
                deaf: self.counters.deaf.load(Ordering::SeqCst),
                _permit: permit,
            }) as Box<dyn EnginePort>)
        })
    }
}

fn setup(idle: Duration) -> (Arc<Standby>, Arc<Counters>) {
    let counters = Arc::new(Counters::default());
    let factory = Arc::new(FakeFactory {
        counters: counters.clone(),
        lease: Arc::new(Semaphore::new(1)),
    });
    (Standby::new(factory, idle), counters)
}

fn open() -> (watch::Sender<bool>, Cancellation) {
    let (tx, closed) = watch::channel(false);
    (
        tx,
        Cancellation {
            closed,
            revision: None,
        },
    )
}

fn count(counter: &AtomicUsize) -> usize {
    counter.load(Ordering::SeqCst)
}

#[tokio::test]
async fn play_requests_reuse_one_process() {
    let (standby, counters) = setup(Duration::from_secs(60));
    let play = standby.reusing();
    let (_tx, cancel) = open();
    for _ in 0..3 {
        let mut port = play.acquire(&cancel).await.unwrap();
        port.shutdown().await;
    }
    assert_eq!(count(&counters.spawned), 1);
    assert_eq!(count(&counters.terminated), 0);
    assert!(standby.is_parked());
}

#[tokio::test]
async fn other_owners_evict_the_parked_process_and_get_its_lease() {
    let (standby, counters) = setup(Duration::from_secs(60));
    let (_tx, cancel) = open();
    let mut port = standby.reusing().acquire(&cancel).await.unwrap();
    port.shutdown().await;
    // The single lease share is parked; a review must still get it.
    let mut review = tokio::time::timeout(
        Duration::from_secs(1),
        standby.evicting().acquire_pool(2, &cancel),
    )
    .await
    .expect("eviction frees the lease")
    .unwrap();
    assert_eq!(count(&counters.terminated), 1);
    assert_eq!(count(&counters.spawned), 2);
    assert!(!standby.is_parked());
    review[0].shutdown().await;
}

#[tokio::test]
async fn nothing_is_parked_while_another_owner_waits_for_the_lease() {
    let (standby, counters) = setup(Duration::from_secs(60));
    let (_tx, cancel) = open();
    let mut play = standby.reusing().acquire(&cancel).await.unwrap();
    let evicting = standby.evicting();
    let waiter_cancel = cancel.clone();
    let waiter = tokio::spawn(async move { evicting.acquire(&waiter_cancel).await });
    while count(&standby.waiting) == 0 {
        tokio::task::yield_now().await;
    }
    // The Play job ends while the review waits: its process must terminate.
    play.shutdown().await;
    let mut review = tokio::time::timeout(Duration::from_secs(1), waiter)
        .await
        .expect("waiter gets the lease")
        .unwrap()
        .unwrap();
    assert!(!standby.is_parked());
    assert_eq!(count(&counters.terminated), 1);
    review.shutdown().await;
}

#[tokio::test]
async fn unresponsive_processes_are_terminated_instead_of_parked() {
    let (standby, counters) = setup(Duration::from_secs(60));
    counters.deaf.store(true, Ordering::SeqCst);
    let (_tx, cancel) = open();
    let mut port = standby.reusing().acquire(&cancel).await.unwrap();
    port.shutdown().await;
    assert!(!standby.is_parked());
    assert_eq!(count(&counters.terminated), 1);
}

#[tokio::test]
async fn a_cancelled_job_still_parks_a_healthy_process() {
    let (standby, counters) = setup(Duration::from_secs(60));
    let (tx, cancel) = open();
    let mut port = standby.reusing().acquire(&cancel).await.unwrap();
    tx.send(true).unwrap();
    port.shutdown().await;
    assert!(standby.is_parked());
    assert_eq!(count(&counters.terminated), 0);
}

#[tokio::test]
async fn idle_processes_expire() {
    let (standby, counters) = setup(Duration::from_millis(20));
    let (_tx, cancel) = open();
    let mut port = standby.reusing().acquire(&cancel).await.unwrap();
    port.shutdown().await;
    assert!(standby.is_parked());
    tokio::time::timeout(Duration::from_secs(2), async {
        while count(&counters.terminated) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("idle process expires");
    assert!(!standby.is_parked());
}

#[tokio::test]
async fn reuse_restarts_the_idle_timer() {
    let (standby, counters) = setup(Duration::from_millis(80));
    let (_tx, cancel) = open();
    let play = standby.reusing();
    let mut port = play.acquire(&cancel).await.unwrap();
    port.shutdown().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let mut port = play.acquire(&cancel).await.unwrap();
    port.shutdown().await;
    // The first timer fires here but must not expire the re-parked process.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(standby.is_parked());
    assert_eq!(count(&counters.terminated), 0);
}

#[tokio::test]
async fn close_terminates_the_parked_process_and_stops_parking() {
    let (standby, counters) = setup(Duration::from_secs(60));
    let (_tx, cancel) = open();
    let play = standby.reusing();
    let mut first = play.acquire(&cancel).await.unwrap();
    first.shutdown().await;
    let mut second = play.acquire(&cancel).await.unwrap();
    standby.close().await;
    assert_eq!(
        count(&counters.terminated),
        0,
        "in-use process is untouched"
    );
    second.shutdown().await;
    assert!(!standby.is_parked());
    assert_eq!(count(&counters.terminated), 1);
}
