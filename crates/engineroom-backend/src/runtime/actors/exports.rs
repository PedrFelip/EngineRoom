//! Ator de exportação: uma exportação por vez, fora da mailbox das
//! sessões.
//!
//! Cada `Start` vira uma tarefa rastreada que gera e grava o PGN em
//! `spawn_blocking`; o ator aguarda o sinal de conclusão do supervisor
//! antes do próximo intento, de modo que cancelamentos urgentes e a fila
//! limitada têm semântica determinística.
use super::super::{
    BackendError, DataEvent, Inner, TaskKind, lock,
    queue::{Intent, Merge},
    tasks::{Spawned, TaskState},
};
use crate::{export::ExportPolicy, review::types::ReviewResult};
use std::{collections::VecDeque, path::PathBuf, sync::Arc};
#[cfg(test)]
use std::{sync::Mutex, time::Duration};

/// Started export IDs remembered to keep late cancellations silent.
const EXPORT_TOMBSTONES: usize = 64;

#[derive(Debug)]
pub(in crate::runtime) enum ExportIntent {
    Start {
        request_id: u64,
        path: PathBuf,
        pgn: String,
        review: Box<ReviewResult>,
        policy: ExportPolicy,
    },
    /// In-memory Luau run for the annotation preview; writes nothing.
    Preview {
        request_id: u64,
        pgn: String,
        review: Box<ReviewResult>,
        policy: ExportPolicy,
    },
    /// Bounded read of a user Luau policy file.
    LoadScript {
        request_id: u64,
        path: PathBuf,
    },
    Cancel(u64),
}

impl Intent for ExportIntent {
    fn merge(&self, newer: &Self) -> Merge {
        match (self, newer) {
            // A queued export cancelled before starting is discarded; the
            // cancellation takes its place so the actor acknowledges it as
            // `Cancelled` without ever writing the file.
            (
                Self::Start {
                    request_id: queued, ..
                },
                Self::Cancel(id),
            ) if queued == id => Merge::Replace,
            (Self::Cancel(queued), Self::Cancel(id)) if queued == id => Merge::Absorb,
            // Only the latest preview matters to the host.
            (Self::Preview { .. }, Self::Preview { .. }) => Merge::Replace,
            _ => Merge::Keep,
        }
    }
    fn urgent(&self) -> bool {
        matches!(self, Self::Cancel(_))
    }
}

/// Test-only gate inside the export blocking closure: lets tests hold an
/// export deterministically "running" (queued and busy-queue cases) or
/// stuck in blocking I/O (shutdown deadline case).
#[cfg(test)]
pub(crate) struct ExportGate {
    state: Mutex<ExportGateState>,
    changed: std::sync::Condvar,
    ignore_cancel: bool,
    /// Panics inside the blocking export instead of waiting.
    panics: bool,
}

#[cfg(test)]
struct ExportGateState {
    entered: bool,
    released: bool,
}

#[cfg(test)]
impl ExportGate {
    pub(in crate::runtime) fn new(ignore_cancel: bool) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(ExportGateState {
                entered: false,
                released: false,
            }),
            changed: std::sync::Condvar::new(),
            ignore_cancel,
            panics: false,
        })
    }

    pub(in crate::runtime) fn panicking() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(ExportGateState {
                entered: false,
                released: false,
            }),
            changed: std::sync::Condvar::new(),
            ignore_cancel: false,
            panics: true,
        })
    }

    fn wait(&self, cancel: &tokio::sync::watch::Receiver<bool>) {
        assert!(!self.panics, "falha simulada na exportação");
        let mut state = lock(&self.state);
        state.entered = true;
        self.changed.notify_all();
        while !state.released && (self.ignore_cancel || !*cancel.borrow()) {
            let (next, _) = self
                .changed
                .wait_timeout(state, Duration::from_millis(10))
                .expect("export gate lock poisoned");
            state = next;
        }
    }

    pub(in crate::runtime) fn wait_entered(&self) {
        let mut state = lock(&self.state);
        while !state.entered {
            let (next, _) = self
                .changed
                .wait_timeout(state, Duration::from_secs(5))
                .expect("export gate lock poisoned");
            state = next;
            assert!(state.entered, "export nunca entrou no bloqueio de teste");
        }
    }

    pub(in crate::runtime) fn release(&self) {
        lock(&self.state).released = true;
        self.changed.notify_all();
    }
}

/// Desfecho interno do trabalho bloqueante de exportação.
enum ExportOutcome {
    Cancelled,
    Failed(crate::export::ExportError),
}

pub(in crate::runtime) async fn run(inner: Arc<Inner>) {
    // Recently started request IDs: a late cancellation of an export that
    // already published its outcome stays silent, so every request gets
    // exactly one terminal event.
    let mut started: VecDeque<u64> = VecDeque::with_capacity(EXPORT_TOMBSTONES);
    while let Some(intent) = inner.exports.recv().await {
        match intent {
            ExportIntent::Start {
                request_id,
                path,
                pgn,
                review,
                policy,
            } => {
                if started.len() == EXPORT_TOMBSTONES {
                    started.pop_front();
                }
                started.push_back(request_id);
                start(&inner, request_id, path, pgn, review, policy).await;
            }
            ExportIntent::Preview {
                request_id,
                pgn,
                review,
                policy,
            } => preview(&inner, request_id, pgn, review, policy).await,
            ExportIntent::LoadScript { request_id, path } => {
                let result = tokio::task::spawn_blocking(move || {
                    crate::export::luau::read_script(&path).map_err(BackendError::Export)
                })
                .await
                .unwrap_or(Err(BackendError::TaskFailed(TaskKind::Export)));
                inner.data(DataEvent::LuauScript { request_id, result });
            }
            ExportIntent::Cancel(request_id) => {
                lock(&inner.export_cancels).remove(&request_id);
                match inner.export_tasks.state_of(&request_id) {
                    // Já concluiu e publicou o próprio desfecho (inclusive
                    // um `Cancelled`): só limpar o registro.
                    Some(TaskState::Finished) => {
                        inner.export_tasks.remove(&request_id);
                    }
                    // Ainda em execução (quem chamou já sinalizou em
                    // `send`): a tarefa publica `Cancelled` ao terminar.
                    Some(TaskState::Running) => {}
                    // Já publicou e foi podada: nada a reconhecer.
                    None if started.contains(&request_id) => {}
                    // Nunca começou (estava enfileirada e o merge a
                    // substituiu): reconhecer o cancelamento.
                    None => {
                        inner.data(DataEvent::PgnExport {
                            request_id,
                            result: Err(BackendError::Cancelled),
                        });
                    }
                }
            }
        }
    }
}

/// Starts one tracked export and waits for its supervisor to finish.
async fn start(
    inner: &Arc<Inner>,
    request_id: u64,
    path: PathBuf,
    pgn: String,
    review: Box<ReviewResult>,
    policy: ExportPolicy,
) {
    let task_inner = inner.clone();
    let failure_inner = inner.clone();
    let (spawned, mut done) = inner.export_tasks.spawn_tracked(
        &inner.runtime,
        request_id,
        TaskKind::Export,
        move |cancel| async move {
            let task_cancel = cancel.closed.clone();
            #[cfg(test)]
            let gate = task_inner.export_gate();
            let blocking = tokio::task::spawn_blocking(move || {
                #[cfg(test)]
                if let Some(gate) = &gate {
                    gate.wait(&task_cancel);
                }
                let annotated =
                    crate::export::render(&pgn, &review, &policy).map_err(ExportOutcome::Failed)?;
                // Antes de persistir: um cancelamento que
                // chegou durante a geração impede a gravação.
                if *task_cancel.borrow() {
                    return Err(ExportOutcome::Cancelled);
                }
                // Checked again after the write, right before the
                // atomic replace: only the rename itself can race
                // a cancellation.
                let persisted =
                    crate::export::save_pgn_unless(&path, &annotated, || *task_cancel.borrow())
                        .map_err(ExportOutcome::Failed)?;
                if !persisted {
                    return Err(ExportOutcome::Cancelled);
                }
                Ok(path)
            })
            .await;
            let cancelled = cancel.check().is_err();
            let result = match blocking {
                // A successful persist is the commit point: the
                // file was written, so report it even when a
                // cancellation arrived meanwhile.
                Ok(Ok(path)) => Ok(path),
                Ok(Err(ExportOutcome::Cancelled)) => Err(BackendError::Cancelled),
                Ok(Err(ExportOutcome::Failed(error))) => {
                    if cancelled {
                        Err(BackendError::Cancelled)
                    } else {
                        Err(BackendError::Export(error))
                    }
                }
                Err(_) => {
                    if cancelled {
                        Err(BackendError::Cancelled)
                    } else {
                        Err(BackendError::TaskFailed(TaskKind::Export))
                    }
                }
            };
            move || task_inner.data(DataEvent::PgnExport { request_id, result })
        },
        move |error| {
            failure_inner.data(DataEvent::PgnExport {
                request_id,
                result: Err(error),
            });
        },
    );
    match spawned {
        Spawned::Started => {
            if lock(&inner.export_cancels).contains(&request_id) {
                inner.export_tasks.cancel(&request_id);
            }
            if let Some(done) = done.as_mut() {
                done.wait().await;
            }
        }
        // Inalcançável enquanto o ator aguarda cada exportação;
        // `request_id` é único por operação (ver `ExportPgn`).
        Spawned::Duplicate => {}
        Spawned::Closed => {
            inner.data(DataEvent::PgnExport {
                request_id,
                result: Err(BackendError::Cancelled),
            });
        }
    }
}

/// Runs one Luau policy in memory for the preview. The sandbox bounds the
/// run (80 ms of script time), so it is awaited like an export.
async fn preview(
    inner: &Arc<Inner>,
    request_id: u64,
    pgn: String,
    review: Box<ReviewResult>,
    policy: ExportPolicy,
) {
    let result = match policy.annotations {
        crate::export::Annotations::Standard => Err(BackendError::Export(
            crate::export::ExportError::Validation(
                "a política padrão não tem pré-visualização".into(),
            ),
        )),
        crate::export::Annotations::Luau(luau) => tokio::task::spawn_blocking(move || {
            crate::export::luau::produce(&pgn, &review, policy.focus_side, &luau)
        })
        .await
        .map_or(Err(BackendError::TaskFailed(TaskKind::Export)), |result| {
            result.map(Box::new).map_err(BackendError::Export)
        }),
    };
    inner.data(DataEvent::AnnotationPreview { request_id, result });
}
