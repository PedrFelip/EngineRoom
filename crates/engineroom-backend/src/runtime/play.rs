//! Play and probe jobs: tracked engine tasks outside the session actor.
//!
//! Play moves and training aids are keyed by request ID (duplicates are
//! ignored while one is in flight) and the probe has a single slot. All of
//! them hold the shared engine lease through the injected factory, are
//! cancelled first on shutdown and awaited up to
//! [`ENGINE_SHUTDOWN_GRACE`](super::ENGINE_SHUTDOWN_GRACE).
//!
//! Play jobs receive a factory that parks their engine between requests
//! ([`Standby`](crate::review::standby::Standby)); shutting a port down
//! hands the process back instead of terminating it.
use super::{BackendError, BackendHandle, DataEvent, TaskKind, probe, tasks::Spawned};
use crate::review::engine::{Cancellation, EngineFactory};
use std::{future::Future, sync::Arc};

impl BackendHandle {
    pub(super) fn cancel_play(&self, request: u64) {
        self.inner.play_tasks.cancel(&request);
    }

    /// Runs a play move job under `request`, deduplicating concurrent
    /// requests with the same ID.
    ///
    /// `job` receives the shared engine factory and a cancellation token
    /// and returns the move future. The result is published unless the
    /// job was cancelled. `job` must only construct the future; it must
    /// not block. Ignored after shutdown began.
    pub fn spawn_play_move<F, Fut>(&self, request: u64, job: F)
    where
        F: FnOnce(Arc<dyn EngineFactory>, Cancellation) -> Fut + Send + 'static,
        Fut: Future<Output = Result<String, BackendError>> + Send + 'static,
    {
        self.spawn_play(request, TaskKind::Play, job, move |result| {
            DataEvent::PlayMove(request, result)
        });
    }

    /// Runs a training-aid evaluation job under `request`, deduplicating
    /// concurrent requests with the same ID.
    ///
    /// See [`BackendHandle::spawn_play_move`] for the job contract.
    pub fn spawn_play_aid<F, Fut>(&self, request: u64, job: F)
    where
        F: FnOnce(Arc<dyn EngineFactory>, Cancellation) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Vec<(usize, i32)>, BackendError>> + Send + 'static,
    {
        self.spawn_play(request, TaskKind::Aid, job, move |result| {
            DataEvent::PlayAid(request, result)
        });
    }

    fn spawn_play<F, Fut, T>(
        &self,
        request: u64,
        kind: TaskKind,
        job: F,
        publish: impl Fn(Result<T, BackendError>) -> DataEvent + Send + Sync + 'static,
    ) where
        F: FnOnce(Arc<dyn EngineFactory>, Cancellation) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, BackendError>> + Send + 'static,
        T: Send + 'static,
    {
        let publish = Arc::new(publish);
        let failure_inner = self.inner.clone();
        let failure_publish = publish.clone();
        let make_inner = self.inner.clone();
        self.inner.play_tasks.spawn_tracked(
            &self.inner.runtime,
            request,
            kind,
            move |cancel| async move {
                let gate = cancel.clone();
                let result = job(make_inner.play_factory.clone(), cancel).await;
                if gate.check().is_ok() {
                    // Um panic do job nunca chega aqui: o supervisor do
                    // registro publica `TaskFailed` em seu lugar.
                    make_inner.data(publish(result));
                }
            },
            move |error| {
                failure_inner.data(failure_publish(Err(error)));
            },
        );
    }

    /// Starts an engine probe unless one is already in flight.
    ///
    /// The slot is claimed before spawning: a duplicate start must not
    /// detach the in-flight task that shutdown awaits.
    pub(super) fn start_probe(&self) -> Result<(), BackendError> {
        if self.inner.probe_tasks.is_closed() {
            return Err(BackendError::Closed);
        }
        if self.inner.probe_tasks.contains_active(&()) {
            return Ok(());
        }
        let inner = self.inner.clone();
        let failure_inner = self.inner.clone();
        match self.inner.probe_tasks.spawn_tracked(
            &self.inner.runtime,
            (),
            TaskKind::Probe,
            move |cancel| async move {
                let result = probe::run(inner.factory.as_ref(), &cancel).await;
                inner.data(DataEvent::Probe(result.map_err(BackendError::Review)));
            },
            move |error| {
                failure_inner.data(DataEvent::Probe(Err(error)));
            },
        ) {
            // Uma duplicata não substitui a sonda em voo: o encerramento
            // aguarda exatamente a tarefa registrada aqui.
            (Spawned::Started | Spawned::Duplicate, _) => Ok(()),
            (Spawned::Closed, _) => Err(BackendError::Closed),
        }
    }
}
