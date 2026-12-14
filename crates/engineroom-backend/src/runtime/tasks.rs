//! Registro reutilizável de tarefas em segundo plano com chave.
//!
//! Tarefas rastreadas (partida, auxílio, diagnóstico e exportação) são
//! inseridas no registro antes do spawn, canceladas por um canal `watch` e
//! removidas (ou marcadas concluídas) quando o supervisor termina. Um
//! supervisor aguarda o `JoinHandle` da tarefa: um panic vira o evento que
//! o chamador publica com [`BackendError::TaskFailed`], exceto quando a
//! tarefa já foi cancelada — cancelar é um desfecho esperado, não uma
//! falha silenciosa nem um erro duplicado.
use super::api::{BackendError, TaskKind};
use crate::review::engine::Cancellation;
use std::{
    collections::HashMap,
    future::Future,
    hash::Hash,
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::sync::watch;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Desfecho de uma tentativa de registro em [`TaskRegistry::spawn_tracked`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spawned {
    /// A tarefa foi registrada e disparada.
    Started,
    /// Já existe uma tarefa ativa com esta chave; nada foi disparado.
    Duplicate,
    /// O encerramento já começou; nada foi disparado.
    Closed,
}

/// Handle do supervisor de uma tarefa registrada (ou ainda reservada).
pub(crate) struct TrackedTask {
    pub(crate) cancel: watch::Sender<bool>,
    task: Option<tokio::task::JoinHandle<()>>,
    finished: bool,
    /// Distinguishes this spawn from a later one under the same key.
    generation: u64,
}

impl TrackedTask {
    fn is_finished(&self) -> bool {
        self.finished || self.task.as_ref().is_some_and(|task| task.is_finished())
    }
}

/// Sinal de conclusão entregue a quem disparou a tarefa (ator de
/// exportação), para aguardar sem polling.
pub(crate) struct TaskDone {
    receiver: watch::Receiver<bool>,
}

impl TaskDone {
    /// Aguarda a conclusão do supervisor.
    pub(crate) async fn wait(&mut self) {
        let _ = self.receiver.wait_for(|done| *done).await;
    }
}

/// Estado de uma chave consultada em [`TaskRegistry::state_of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskState {
    /// A tarefa ainda está em execução (inclui a reserva pré-spawn).
    Running,
    /// A tarefa já concluiu e publicou seu desfecho.
    Finished,
}

/// Registro de tarefas em segundo plano por chave, com deduplicação,
/// cancelamento por `watch` e encerramento em lote.
pub(crate) struct TaskRegistry<K> {
    state: Mutex<Option<HashMap<K, TrackedTask>>>,
    generations: std::sync::atomic::AtomicU64,
}

impl<K: Clone + Eq + Hash + Send + 'static> TaskRegistry<K> {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(Some(HashMap::new())),
            generations: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Se o encerramento já começou (nenhuma tarefa nova é aceita).
    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.state).is_none()
    }

    /// Se há tarefa ativa (não concluída) com esta chave. Entradas
    /// concluídas são podadas.
    pub(crate) fn contains_active(&self, key: &K) -> bool {
        let mut guard = lock(&self.state);
        let Some(tasks) = guard.as_mut() else {
            return false;
        };
        tasks.retain(|_, task| !task.is_finished());
        tasks.contains_key(key)
    }

    /// Estado da chave, se registrada. Entradas concluídas permanecem até
    /// serem podadas ou removidas, para que um cancelamento tardio possa
    /// distinguir "já publicou" de "ainda não começou".
    pub(crate) fn state_of(&self, key: &K) -> Option<TaskState> {
        let guard = lock(&self.state);
        let tasks = guard.as_ref()?;
        tasks.get(key).map(|task| {
            if task.is_finished() {
                TaskState::Finished
            } else {
                TaskState::Running
            }
        })
    }

    /// Remove a entrada da chave, se presente.
    pub(crate) fn remove(&self, key: &K) {
        if let Some(tasks) = lock(&self.state).as_mut() {
            tasks.remove(key);
        }
    }

    /// Sinaliza cancelamento da tarefa da chave. Retorna `true` apenas se
    /// havia uma tarefa ativa; concluídas não são sinalizadas.
    pub(crate) fn cancel(&self, key: &K) -> bool {
        let mut guard = lock(&self.state);
        let Some(tasks) = guard.as_mut() else {
            return false;
        };
        match tasks.get(key) {
            Some(task) if !task.is_finished() => {
                task.cancel.send_replace(true);
                true
            }
            _ => false,
        }
    }

    /// Marca a tarefa como concluída e acorda quem aguarda o sinal.
    ///
    /// The entry is marked before `done` fires, so whoever wakes on `done`
    /// already observes [`TaskState::Finished`]. A finished entry cannot be
    /// pruned or replaced before this mark, so the key still names this
    /// supervisor's own task.
    fn finish(&self, key: &K, generation: u64, done: &watch::Sender<bool>) {
        self.mark_finished(key, generation);
        done.send_replace(true);
    }

    /// Marks `key` finished if it still names the spawn `generation`.
    fn mark_finished(&self, key: &K, generation: u64) {
        if let Some(tasks) = lock(&self.state).as_mut()
            && let Some(task) = tasks.get_mut(key)
            && task.generation == generation
        {
            task.finished = true;
        }
    }

    /// Registra `key` antes do spawn e dispara `make` sob um supervisor.
    ///
    /// `make` recebe o token de cancelamento e constrói o futuro da tarefa,
    /// que publica o próprio desfecho (exceto quando cancelada, conforme a
    /// semântica de cada chamador). Se o futuro entrar em panic sem ter
    /// sido cancelado, o supervisor publica `on_failure` com
    /// [`BackendError::TaskFailed`]; cancelamentos do `JoinHandle` pelo
    /// runtime não são tratados como falha da tarefa.
    pub(crate) fn spawn_tracked<F, Fut>(
        self: &Arc<Self>,
        runtime: &tokio::runtime::Handle,
        key: K,
        kind: TaskKind,
        make: F,
        on_failure: impl FnOnce(BackendError) + Send + 'static,
    ) -> (Spawned, Option<TaskDone>)
    where
        F: FnOnce(Cancellation) -> Fut + Send + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (done_tx, done_rx) = watch::channel(false);
        // The host closure only builds the future, outside the lock: a
        // panic while building it never poisons or holds the registry.
        // A duplicate or closed registry drops the unpolled future.
        let generation = self
            .generations
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let job = make(Cancellation {
            closed: cancel_rx.clone(),
            revision: None,
        });
        // A job is finished as soon as it returns (it already published its
        // outcome), so a host that re-submits right after draining that
        // outcome is never deduplicated against it.
        let job = {
            let registry = self.clone();
            let key = key.clone();
            async move {
                job.await;
                registry.mark_finished(&key, generation);
            }
        };
        // The registry stays locked until the supervisor handle is stored:
        // a concurrent `begin_shutdown` must never take an entry whose
        // supervisor it could not await. Spawning does not block, and the
        // supervisor only locks the registry after the task finished.
        let mut guard = lock(&self.state);
        let Some(tasks) = guard.as_mut() else {
            return (Spawned::Closed, None);
        };
        tasks.retain(|_, task| !task.is_finished());
        if tasks.contains_key(&key) {
            return (Spawned::Duplicate, None);
        }
        let inner = runtime.spawn(job);
        let registry = self.clone();
        let running_key = key.clone();
        let supervisor = runtime.spawn(async move {
            if let Err(error) = inner.await
                && error.is_panic()
                && !*cancel_rx.borrow()
            {
                on_failure(BackendError::TaskFailed(kind));
            }
            registry.finish(&running_key, generation, &done_tx);
        });
        tasks.insert(
            key,
            TrackedTask {
                cancel: cancel_tx,
                task: Some(supervisor),
                finished: false,
                generation,
            },
        );
        drop(guard);
        (Spawned::Started, Some(TaskDone { receiver: done_rx }))
    }

    /// Inicia o encerramento: fecha o registro a novas tarefas e devolve
    /// as entradas atuais, ainda sem sinalizar cancelamento — quem chama
    /// sinaliza todos primeiro e só então aguarda em paralelo.
    pub(crate) fn begin_shutdown(&self) -> Vec<TrackedTask> {
        lock(&self.state)
            .take()
            .map(|tasks| tasks.into_values().collect())
            .unwrap_or_default()
    }
}

impl TrackedTask {
    /// Sinaliza o cancelamento desta tarefa.
    pub(crate) fn signal_cancel(&self) {
        self.cancel.send_replace(true);
    }

    /// Aguarda o supervisor desta tarefa.
    pub(crate) async fn await_task(self) {
        if let Some(task) = self.task {
            let _ = task.await;
        }
    }
}
