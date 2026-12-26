//! Replacement of the puzzle library: one tracked task at a time.
//!
//! The work runs on its own thread, not on the runtime's blocking pool. A
//! download stuck in the network cannot observe the cancellation, and the
//! runtime would wait for it when the app closes. Abandoning it is safe: the
//! store publishes a library only once it is complete.
use super::{
    BackendError, BackendHandle, PuzzleEvent, Queue, Service, TaskKind, lock, tasks::Spawned,
};
use engineroom_application::puzzles::UpdateSource;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Shortest time between two progress events.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

impl BackendHandle {
    pub(super) fn start_puzzle_update(&self, source: UpdateSource) -> Result<(), BackendError> {
        let store = self
            .inner
            .puzzle_store
            .clone()
            .ok_or(BackendError::Unavailable(Service::Puzzles))?;
        let inner = self.inner.clone();
        let failure_inner = self.inner.clone();
        let (spawned, _) = self.inner.puzzle_updates.spawn_tracked(
            &self.inner.runtime,
            (),
            TaskKind::PuzzleUpdate,
            move |cancel| async move {
                let stop = Arc::new(AtomicBool::new(false));
                let (sender, mut finished) = tokio::sync::oneshot::channel();
                let worker = {
                    let (inner, stop) = (inner.clone(), stop.clone());
                    move || {
                        let last = Mutex::new(None::<Instant>);
                        let progress = |validated| {
                            let mut last = lock(&last);
                            if !stop.load(Ordering::Relaxed)
                                && last.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL)
                            {
                                *last = Some(Instant::now());
                                inner.puzzle(PuzzleEvent::UpdateProgress(validated));
                            }
                        };
                        let result = store
                            .update(&source, &progress, &stop)
                            .map_err(|error| BackendError::Puzzle(error.to_string()));
                        let _ = sender.send(result);
                    }
                };
                let result = match std::thread::Builder::new()
                    .name("puzzle-update".into())
                    .spawn(worker)
                {
                    Err(error) => Err(BackendError::Puzzle(error.to_string())),
                    Ok(_) => {
                        let result = tokio::select! {
                            result = &mut finished => result,
                            () = cancel.cancelled() => {
                                stop.store(true, Ordering::Relaxed);
                                finished.await
                            }
                        };
                        // The sender is lost only when the store panicked.
                        result.unwrap_or(Err(BackendError::TaskFailed(TaskKind::PuzzleUpdate)))
                    }
                };
                // A cancellation that came too late reports the new library.
                move || {
                    inner.puzzle(PuzzleEvent::Updated(match result {
                        Err(_) if stop.load(Ordering::Relaxed) => Err(BackendError::Cancelled),
                        result => result,
                    }))
                }
            },
            move |error| failure_inner.puzzle(PuzzleEvent::Updated(Err(error))),
        );
        match spawned {
            Spawned::Started => Ok(()),
            Spawned::Duplicate => Err(BackendError::Busy(Queue::PuzzleUpdates)),
            Spawned::Closed => Err(BackendError::Closed),
        }
    }
}
