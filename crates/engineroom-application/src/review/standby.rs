//! One idle engine kept between Play requests.
//!
//! Spawning Stockfish and completing its UCI handshake costs about 250 ms,
//! paid before every opponent move and every training-aid score. Play jobs
//! acquire through [`Standby::reusing`], whose ports park a healthy process
//! on `shutdown` instead of terminating it. The parked process keeps its
//! lease share, so every other owner acquires through [`Standby::evicting`],
//! which terminates the parked process (awaited) before asking the inner
//! factory. While such an acquisition waits, nothing is parked.
//!
//! The lease invariant is unchanged: a share is only released after its
//! process terminated. Play jobs must fully configure the engine for each
//! search, because a parked process keeps the previous job's options.
use super::{
    engine::{Cancellation, EngineFactory, EnginePort, Task},
    types::Result,
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// How long a parked process waits for `readyok` after `stop`.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(1);

pub struct Standby {
    inner: Arc<dyn EngineFactory>,
    idle: Duration,
    slot: Mutex<Slot>,
    /// Acquisitions blocked on the inner factory. While positive, released
    /// processes terminate so their lease share reaches the waiter.
    waiting: AtomicUsize,
}

#[derive(Default)]
struct Slot {
    port: Option<Box<dyn EnginePort>>,
    /// Identifies the parked process for its idle expiry.
    generation: u64,
    closed: bool,
}

impl Standby {
    /// Wraps `inner`; a parked process terminates after `idle`.
    pub fn new(inner: Arc<dyn EngineFactory>, idle: Duration) -> Arc<Self> {
        Arc::new(Self {
            inner,
            idle,
            slot: Mutex::default(),
            waiting: AtomicUsize::new(0),
        })
    }

    /// Factory for owners that must not reuse a Play process: it evicts
    /// the parked one first.
    pub fn evicting(self: &Arc<Self>) -> Arc<dyn EngineFactory> {
        Arc::new(Evicting(self.clone()))
    }

    /// Factory for Play jobs: it reuses the parked process and parks it
    /// again when the port is shut down.
    pub fn reusing(self: &Arc<Self>) -> Arc<dyn EngineFactory> {
        Arc::new(Reusing(self.clone()))
    }

    /// Terminates the parked process and stops parking. Await it during
    /// shutdown, after the Play jobs finished.
    pub async fn close(&self) {
        let port = {
            let mut slot = self.lock();
            slot.closed = true;
            slot.port.take()
        };
        if let Some(mut port) = port {
            port.shutdown().await;
        }
    }

    #[cfg(test)]
    fn is_parked(&self) -> bool {
        self.lock().port.is_some()
    }

    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take_parked(&self) -> Option<Box<dyn EnginePort>> {
        self.lock().port.take()
    }

    async fn evict(&self) {
        if let Some(mut port) = self.take_parked() {
            port.shutdown().await;
        }
    }

    async fn park(self: &Arc<Self>, mut port: Box<dyn EnginePort>) {
        if self.waiting.load(Ordering::SeqCst) > 0 || !settle(port.as_mut()).await {
            port.shutdown().await;
            return;
        }
        let rejected = {
            let mut slot = self.lock();
            // Checked under the lock that `evict` takes after a waiter
            // registers, so a parked process is always seen by that waiter.
            if slot.closed || slot.port.is_some() || self.waiting.load(Ordering::SeqCst) > 0 {
                Some(port)
            } else {
                slot.generation += 1;
                slot.port = Some(port);
                self.expire_later(slot.generation);
                None
            }
        };
        if let Some(mut port) = rejected {
            port.shutdown().await;
        }
    }

    fn expire_later(self: &Arc<Self>, generation: u64) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let standby: Weak<Self> = Arc::downgrade(self);
        let idle = self.idle;
        runtime.spawn(async move {
            tokio::time::sleep(idle).await;
            let Some(standby) = standby.upgrade() else {
                return;
            };
            let expired = {
                let mut slot = standby.lock();
                if slot.generation == generation {
                    slot.port.take()
                } else {
                    None
                }
            };
            if let Some(mut port) = expired {
                port.shutdown().await;
            }
        });
    }

    async fn acquire_inner(&self, cancel: &Cancellation) -> Result<Box<dyn EnginePort>> {
        let _waiting = Waiting::new(&self.waiting);
        self.evict().await;
        self.inner.acquire(cancel).await
    }
}

/// Stops any search and confirms the process still answers.
async fn settle(port: &mut dyn EnginePort) -> bool {
    let ready = async {
        port.send("stop").await?;
        port.send("isready").await?;
        loop {
            if port.next().await?.trim() == "readyok" {
                return Result::Ok(());
            }
        }
    };
    matches!(
        tokio::time::timeout(SETTLE_TIMEOUT, ready).await,
        Ok(Ok(()))
    )
}

/// Counts an acquisition blocked on the inner factory, also when cancelled.
struct Waiting<'a>(&'a AtomicUsize);

impl<'a> Waiting<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Evicting(Arc<Standby>);

impl EngineFactory for Evicting {
    fn artifact_signature(&self) -> Task<'_, Result<Option<String>>> {
        self.0.inner.artifact_signature()
    }

    fn acquire<'a>(&'a self, cancel: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        Box::pin(self.0.acquire_inner(cancel))
    }

    fn acquire_pool<'a>(
        &'a self,
        count: usize,
        cancel: &'a Cancellation,
    ) -> Task<'a, Result<Vec<Box<dyn EnginePort>>>> {
        Box::pin(async move {
            let _waiting = Waiting::new(&self.0.waiting);
            self.0.evict().await;
            self.0.inner.acquire_pool(count, cancel).await
        })
    }
}

struct Reusing(Arc<Standby>);

impl EngineFactory for Reusing {
    fn artifact_signature(&self) -> Task<'_, Result<Option<String>>> {
        self.0.inner.artifact_signature()
    }

    fn acquire<'a>(&'a self, cancel: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
        Box::pin(async move {
            cancel.check()?;
            let port = match self.0.take_parked() {
                Some(port) => port,
                None => self.0.acquire_inner(cancel).await?,
            };
            Ok(Box::new(Parking {
                port: Some(port),
                standby: self.0.clone(),
            }) as Box<dyn EnginePort>)
        })
    }
}

/// A Play port whose `shutdown` parks a healthy process.
struct Parking {
    port: Option<Box<dyn EnginePort>>,
    standby: Arc<Standby>,
}

impl Parking {
    fn port(&mut self) -> Result<&mut Box<dyn EnginePort>> {
        self.port.as_mut().ok_or_else(|| {
            super::types::ReviewError::new(
                super::types::ReviewErrorCode::EngineSpawn,
                "engine.parked",
                "Motor já devolvido.",
            )
        })
    }
}

impl EnginePort for Parking {
    fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, Result<()>> {
        Box::pin(async move { self.port()?.send(command).await })
    }

    fn next(&mut self) -> Task<'_, Result<String>> {
        Box::pin(async move { self.port()?.next().await })
    }

    fn shutdown(&mut self) -> Task<'_, ()> {
        Box::pin(async move {
            if let Some(port) = self.port.take() {
                self.standby.park(port).await;
            }
        })
    }
}

#[cfg(test)]
#[path = "standby/tests.rs"]
mod tests;
