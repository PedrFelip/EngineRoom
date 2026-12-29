//! Play and probe jobs: tracked engine tasks outside the session actor.
//!
//! Play moves and training aids are keyed by request ID (duplicates are
//! ignored while one is in flight) and the probe has a single slot. All of
//! them hold the shared engine lease through the injected factory, are
//! cancelled first on shutdown and awaited up to
//! [`ENGINE_SHUTDOWN_GRACE`](super::ENGINE_SHUTDOWN_GRACE).
use super::{BackendError, BackendHandle, DataEvent, TaskKind, probe, tasks::Spawned};
use crate::review::engine::{Cancellation, EngineFactory};
use engineroom_application::play::{self, AidPosition, Opponent};
use std::{future::Future, sync::Arc};

impl BackendHandle {
    pub(super) fn cancel_play(&self, request: u64) {
        self.inner.play_tasks.cancel(&request);
    }

    pub(super) fn start_move(
        &self,
        request: u64,
        opponent: Opponent,
        moves: Vec<shakmaty::Move>,
    ) -> Result<(), BackendError> {
        self.spawn_play(
            request,
            TaskKind::Play,
            move |factory, cancel| async move {
                play::opponent_move(factory.as_ref(), &cancel, opponent, &moves).await
            },
            DataEvent::PlayMove,
        )
    }

    pub(super) fn start_aid(
        &self,
        request: u64,
        positions: Vec<(usize, AidPosition)>,
    ) -> Result<(), BackendError> {
        self.spawn_play(
            request,
            TaskKind::Aid,
            move |factory, cancel| async move {
                play::evaluate_aids(factory.as_ref(), &cancel, positions).await
            },
            DataEvent::PlayAid,
        )
    }

    fn spawn_play<T: Send + 'static, Fut>(
        &self,
        request: u64,
        kind: TaskKind,
        job: impl FnOnce(Arc<dyn EngineFactory>, Cancellation) -> Fut + Send + 'static,
        event: fn(u64, Result<T, BackendError>) -> DataEvent,
    ) -> Result<(), BackendError>
    where
        Fut: Future<Output = crate::review::types::Result<T>> + Send + 'static,
    {
        let inner = self.inner.clone();
        let failure_inner = inner.clone();
        match self.inner.play_tasks.spawn_tracked(
            &self.inner.runtime,
            request,
            kind,
            move |cancel| async move {
                let result = job(inner.play_factory.clone(), cancel.clone()).await;
                move || {
                    if cancel.check().is_ok() {
                        inner.data(event(request, result.map_err(BackendError::Review)));
                    }
                }
            },
            move |error| failure_inner.data(event(request, Err(error))),
        ) {
            (Spawned::Started | Spawned::Duplicate, _) => Ok(()),
            (Spawned::Closed, _) => Err(BackendError::Closed),
        }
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
                move || inner.data(DataEvent::Probe(result.map_err(BackendError::Review)))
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
