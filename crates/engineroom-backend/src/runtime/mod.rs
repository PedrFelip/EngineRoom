//! Tokio runtime, actors and task coordination for the native session API.
//!
//! This module owns everything that used to live in the Rune bridge:
//! the multi-threaded Tokio runtime, the session actor (open/analyze/
//! cancel/close with per-generation registration), the Chess.com import
//! actor, the isolated history and file queues, cancellable play/probe
//! tasks, and ordered shutdown that awaits engine teardown before the
//! lease is released.
//!
//! The interface is typed and UI-free: hosts inject a [`Wake`] callback
//! and drain events through the `drain_*` methods, inject the engine
//! factory/repository ports, and supply play jobs as closures that
//! receive the factory and a [`Cancellation`](crate::review::engine::Cancellation).
//! Replacing the history backend only requires passing a different
//! [`Library`] port; session handling never observes it.

pub mod probe;

mod ports;

pub use ports::{FileReader, Library, LocalFileReader, Wake};

use crate::{
    imports::{self, ImportTasks},
    review::{
        engine::{Cancellation, EngineFactory},
        repository::Repository,
        session::{Resources, ReviewSessions, SchedulerMode},
        types::{Envelope, LiveRequest, LiveSettings, ReviewConfig, ReviewError},
    },
};
use std::{
    collections::HashMap,
    future::Future,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

/// Message returned by operations submitted after shutdown began.
const CLOSED: &str = "bridge encerrada";
/// Saved games returned per history listing, matching the desktop pages.
const HISTORY_PAGE: usize = 100;
/// Owner label used for every session/import owned by the single window.
const OWNER: &str = "window";

// Integration contract: drain() retains the existing analysis stream; drain_lifecycle()
// reports asynchronous open/close acknowledgements and typed failures. Consumers should
// associate these with session IDs and ignore superseded opens.
/// The operation that produced a [`Lifecycle::Error`].
///
/// Failures of live requests are recoverable: the session itself may still be
/// running. Keeping the origin explicit lets the UI avoid closing a healthy
/// session while still honoring a genuine `SessionClosed` failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleOrigin {
    Open,
    Analyze,
    Cancel,
    Close,
}

/// Asynchronous acknowledgement of a session operation.
#[derive(Debug, Clone)]
pub enum Lifecycle {
    Opened {
        id: String,
    },
    Closed {
        id: String,
    },
    Error {
        id: String,
        error: ReviewError,
        origin: LifecycleOrigin,
    },
}

/// Side-channel results that are not part of the analysis stream.
pub enum DataEvent {
    PlayAid(u64, Result<Vec<(usize, i32)>, String>),
    PlayMove(u64, Result<String, String>),
    Games(
        Result<engineroom_application::db::history::GamePage, String>,
        bool,
    ),
    Deleted(i64, Result<(), String>),
    Probe(Result<Option<String>, String>),
    PgnExport(Result<Option<()>, String>),
    Storage(Result<engineroom_application::db::history::StorageStats, String>),
    Cleared(Result<(), String>, bool),
    Game(Result<Option<Box<ReviewConfig>>, String>, bool, u64),
}

/// Cloneable publisher for detached jobs (for example, file-dialog exports
/// owned by the host) that report through [`DataEvent`].
#[derive(Clone)]
pub struct DataPublisher {
    sender: mpsc::Sender<DataEvent>,
    wake: Wake,
}

impl DataPublisher {
    /// Queues `event` and invokes the wake callback.
    pub fn publish(&self, event: DataEvent) {
        let _ = self.sender.send(event);
        (self.wake)();
    }
}

enum ImportIntent {
    Search(imports::SearchRequest),
    Cancel(String),
}

enum SessionIntent {
    Open {
        id: String,
        config: ReviewConfig,
        generation: u64,
    },
    Analyze {
        id: String,
        request_id: u64,
        request: LiveRequest,
        settings: LiveSettings,
    },
    Cancel {
        id: String,
        request_id: u64,
    },
    Close {
        id: String,
    },
}

enum HistoryIntent {
    ListGames(Option<engineroom_application::db::history::GameCursor>),
    StorageStats,
    ClearCache,
    ClearHistory,
    LoadGame(i64, bool, u64),
    DeleteGame(i64),
}

struct PlayTask {
    cancel: tokio::sync::watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

/// Dependencies injected by the host when creating a [`Backend`].
pub struct Config {
    /// Exclusive engine lease factory shared by sessions, play and probes.
    pub factory: Arc<dyn EngineFactory>,
    /// Review cache/persistence port used by review sessions.
    pub repository: Arc<dyn Repository>,
    /// Session execution strategy.
    pub scheduler: SchedulerMode,
    /// Optional host resource limits handed to session sizing.
    pub resources: Option<Resources>,
    /// Invoked whenever drained events may be available.
    pub wake: Wake,
    /// Bounded HTTP port for Chess.com imports.
    pub http: Arc<dyn imports::Http>,
    /// Saved-games/storage port; `None` reports history as unavailable.
    pub history: Option<Arc<dyn Library>>,
    /// Text-file reader for session file imports.
    pub files: Arc<dyn FileReader>,
}

impl Config {
    /// Creates a config with default scheduler, no resources/history, and
    /// local file reads.
    pub fn new(
        factory: Arc<dyn EngineFactory>,
        repository: Arc<dyn Repository>,
        wake: Wake,
        http: Arc<dyn imports::Http>,
    ) -> Self {
        Self {
            factory,
            repository,
            scheduler: SchedulerMode::default(),
            resources: None,
            wake,
            http,
            history: None,
            files: Arc::new(LocalFileReader),
        }
    }
}

/// Owned Tokio runtime plus its actors and tracked tasks.
///
/// Dropping the backend cancels probes and play tasks, drains the import,
/// file, history and session actors in order, and only then releases the
/// runtime: engine teardown is always awaited, never detached.
pub struct Backend {
    scheduler: SchedulerMode,
    runtime: tokio::runtime::Runtime,
    import_actor: Option<tokio::task::JoinHandle<()>>,
    import_intents: Option<tokio::sync::mpsc::UnboundedSender<ImportIntent>>,
    import_events: mpsc::Receiver<imports::Event>,
    session_actor: Option<tokio::task::JoinHandle<()>>,
    session_intents: Option<tokio::sync::mpsc::UnboundedSender<SessionIntent>>,
    history_actor: Option<tokio::task::JoinHandle<()>>,
    history_intents: Option<tokio::sync::mpsc::UnboundedSender<HistoryIntent>>,
    file_actor: Option<tokio::task::JoinHandle<()>>,
    file_intents: Option<tokio::sync::mpsc::UnboundedSender<PathBuf>>,
    generation: Arc<AtomicU64>,
    registrations: Arc<Mutex<HashMap<String, u64>>>,
    events: mpsc::Receiver<(u64, Envelope)>,
    lifecycle: mpsc::Receiver<Lifecycle>,
    files: mpsc::Receiver<Result<String, String>>,
    data: mpsc::Receiver<DataEvent>,
    play_tasks: Mutex<HashMap<u64, PlayTask>>,
    probe_cancel: tokio::sync::watch::Sender<bool>,
    probe_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    factory: Arc<dyn EngineFactory>,
    data_publisher: DataPublisher,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Backend {
    /// Creates the runtime and spawns all actors.
    ///
    /// # Errors
    /// Returns an error when the Tokio runtime cannot be created.
    pub fn new(config: Config) -> Result<Self, String> {
        let Config {
            factory,
            repository,
            scheduler,
            resources,
            wake,
            http,
            history,
            files,
        } = config;
        let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;

        // Import actor: Chess.com searches run independently of engine leases.
        let (import_tx, import_events) = mpsc::channel();
        let (import_intents, mut import_rx) =
            tokio::sync::mpsc::unbounded_channel::<ImportIntent>();
        let import_wake = wake.clone();
        let import_actor = runtime.spawn(async move {
            let tasks = ImportTasks::new(http);
            while let Some(intent) = import_rx.recv().await {
                match intent {
                    ImportIntent::Search(request) => {
                        let id = request.request_id.clone();
                        let tx = import_tx.clone();
                        let publish_wake = import_wake.clone();
                        if let Err(error) = tasks
                            .replace(request, move |event| {
                                let _ = tx.send(event);
                                publish_wake();
                            })
                            .await
                        {
                            let _ = import_tx.send(imports::Event {
                                request_id: id,
                                body: imports::EventBody::Error { error },
                            });
                            import_wake();
                        }
                    }
                    ImportIntent::Cancel(id) => {
                        let _ = tasks.cancel(OWNER, &id).await;
                    }
                }
            }
            if let Some(shutdown) = tasks.begin_shutdown() {
                shutdown.await;
            }
        });

        // Session actor: serializes open/analyze/cancel/close intents and
        // filters envelope delivery by the generation registered at open.
        let sessions = Arc::new(
            ReviewSessions::new(factory.clone(), repository, resources).with_scheduler(scheduler),
        );
        let (sender, events) = mpsc::channel();
        let (lifecycle_tx, lifecycle) = mpsc::channel();
        let (data_tx, data) = mpsc::channel();
        let data_publisher = DataPublisher {
            sender: data_tx.clone(),
            wake: wake.clone(),
        };
        let (session_intents, mut session_rx) =
            tokio::sync::mpsc::unbounded_channel::<SessionIntent>();
        let generation = Arc::new(AtomicU64::new(0));
        let registrations = Arc::new(Mutex::new(HashMap::<String, u64>::new()));
        let session_registrations = registrations.clone();
        let session_wake = wake.clone();
        let session_actor = runtime.spawn(async move {
            while let Some(intent) = session_rx.recv().await {
                match intent {
                    SessionIntent::Open {
                        id,
                        config,
                        generation,
                    } => {
                        if lock(&session_registrations).get(&id) != Some(&generation) {
                            continue;
                        }
                        let event_sender = sender.clone();
                        let event_wake = session_wake.clone();
                        let event_registrations = session_registrations.clone();
                        match sessions.open(&id, OWNER, config, move |event| {
                            if lock(&event_registrations).get(&event.session_id)
                                != Some(&generation)
                            {
                                return true;
                            }
                            let sent = event_sender.send((generation, event)).is_ok();
                            event_wake();
                            sent
                        }) {
                            Ok(()) => {
                                publish_lifecycle(
                                    &lifecycle_tx,
                                    &session_wake,
                                    Lifecycle::Opened { id },
                                );
                            }
                            Err(error) => {
                                let mut registrations = lock(&session_registrations);
                                if registrations.get(&id) == Some(&generation) {
                                    registrations.remove(&id);
                                }
                                drop(registrations);
                                publish_lifecycle(
                                    &lifecycle_tx,
                                    &session_wake,
                                    Lifecycle::Error {
                                        id,
                                        error,
                                        origin: LifecycleOrigin::Open,
                                    },
                                );
                            }
                        }
                    }
                    SessionIntent::Analyze {
                        id,
                        request_id,
                        request,
                        settings,
                    } => {
                        if let Err(error) =
                            sessions.analyze_position(&id, OWNER, request_id, request, settings)
                        {
                            publish_lifecycle(
                                &lifecycle_tx,
                                &session_wake,
                                Lifecycle::Error {
                                    id,
                                    error,
                                    origin: LifecycleOrigin::Analyze,
                                },
                            );
                        }
                    }
                    SessionIntent::Cancel { id, request_id } => {
                        if let Err(error) = sessions.enqueue_live_cancel(&id, OWNER, request_id) {
                            publish_lifecycle(
                                &lifecycle_tx,
                                &session_wake,
                                Lifecycle::Error {
                                    id,
                                    error,
                                    origin: LifecycleOrigin::Cancel,
                                },
                            );
                        }
                    }
                    SessionIntent::Close { id } => {
                        let result = sessions.close(&id, OWNER).await;
                        publish_lifecycle(
                            &lifecycle_tx,
                            &session_wake,
                            match result {
                                Ok(()) => Lifecycle::Closed { id },
                                Err(error) => Lifecycle::Error {
                                    id,
                                    error,
                                    origin: LifecycleOrigin::Close,
                                },
                            },
                        );
                    }
                }
            }
            sessions.shutdown().await;
        });

        // History actor: isolated queue over the injected Library port, so
        // storage work never delays session intents handled above.
        let (history_intents, mut history_rx) =
            tokio::sync::mpsc::unbounded_channel::<HistoryIntent>();
        let history_wake = wake.clone();
        let history_actor = runtime.spawn(async move {
            while let Some(intent) = history_rx.recv().await {
                let event = match intent {
                    HistoryIntent::ListGames(cursor) => {
                        let append = cursor.is_some();
                        let result = match &history {
                            Some(library) => library
                                .list_games(HISTORY_PAGE, cursor)
                                .await
                                .map_err(|e| e.to_string()),
                            None => Err("Histórico indisponível".into()),
                        };
                        DataEvent::Games(result, append)
                    }
                    HistoryIntent::LoadGame(id, reanalyze, request_id) => {
                        let result = match &history {
                            Some(library) => library
                                .review_config(id)
                                .await
                                .map(|config| config.map(Box::new))
                                .map_err(|e| e.to_string()),
                            None => Err("Histórico indisponível".into()),
                        };
                        DataEvent::Game(result, reanalyze, request_id)
                    }
                    HistoryIntent::DeleteGame(id) => {
                        let result = match &history {
                            Some(library) => library
                                .delete_game(id)
                                .await
                                .map_err(|error| error.to_string()),
                            None => Err("Histórico indisponível".into()),
                        };
                        DataEvent::Deleted(id, result)
                    }
                    HistoryIntent::StorageStats => {
                        let result = match &history {
                            Some(library) => {
                                library.storage_stats().await.map_err(|e| e.to_string())
                            }
                            None => Err("Armazenamento indisponível".into()),
                        };
                        DataEvent::Storage(result)
                    }
                    HistoryIntent::ClearCache => {
                        let result = match &history {
                            Some(library) => library.clear_cache().await.map_err(|e| e.to_string()),
                            None => Err("Armazenamento indisponível".into()),
                        };
                        DataEvent::Cleared(result, false)
                    }
                    HistoryIntent::ClearHistory => {
                        let result = match &history {
                            Some(library) => library.clear_games().await.map_err(|e| e.to_string()),
                            None => Err("Armazenamento indisponível".into()),
                        };
                        DataEvent::Cleared(result, true)
                    }
                };
                let _ = data_tx.send(event);
                history_wake();
            }
        });

        // File actor: isolated queue over the injected FileReader port.
        let (files_tx, file_results) = mpsc::channel();
        let (file_intents, mut file_rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
        let file_wake = wake.clone();
        let file_actor = runtime.spawn(async move {
            while let Some(path) = file_rx.recv().await {
                let result = files.read_to_string(&path).await;
                let _ = files_tx.send(result);
                file_wake();
            }
        });

        let (probe_cancel, _) = tokio::sync::watch::channel(false);
        Ok(Self {
            scheduler,
            runtime,
            import_actor: Some(import_actor),
            import_intents: Some(import_intents),
            import_events,
            session_actor: Some(session_actor),
            session_intents: Some(session_intents),
            history_actor: Some(history_actor),
            history_intents: Some(history_intents),
            file_actor: Some(file_actor),
            file_intents: Some(file_intents),
            generation,
            registrations,
            events,
            lifecycle,
            files: file_results,
            data,
            play_tasks: Mutex::new(HashMap::new()),
            probe_cancel,
            probe_task: Mutex::new(None),
            factory,
            data_publisher,
        })
    }

    /// Returns the configured session execution strategy.
    #[must_use]
    pub fn scheduler(&self) -> SchedulerMode {
        self.scheduler
    }

    /// Runs `future` on the owned runtime and returns its output.
    ///
    /// Intended for hosts/tests that must await port operations (such as
    /// seeding storage) with the same runtime that owns the actors.
    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }

    /// Returns a publisher for detached host jobs reporting [`DataEvent`]s.
    #[must_use]
    pub fn data_publisher(&self) -> DataPublisher {
        self.data_publisher.clone()
    }

    /// Spawns a detached job on the owned runtime.
    ///
    /// Detached jobs are not awaited during shutdown beyond runtime
    /// teardown; tracked work (sessions, imports, play, probes) is.
    pub fn spawn_detached<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.runtime.spawn(future);
    }

    fn send_session(&self, intent: SessionIntent) -> Result<(), String> {
        self.session_intents
            .as_ref()
            .ok_or(CLOSED)?
            .send(intent)
            .map_err(|_| CLOSED.to_string())
    }

    fn send_history(&self, intent: HistoryIntent) -> Result<(), String> {
        self.history_intents
            .as_ref()
            .ok_or(CLOSED)?
            .send(intent)
            .map_err(|_| CLOSED.to_string())
    }

    /// Registers and opens a review session.
    ///
    /// # Errors
    /// Returns an error when a session with `id` is already registered or
    /// the backend has begun shutdown.
    pub fn open(&self, id: &str, config: ReviewConfig) -> Result<(), String> {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut registrations = lock(&self.registrations);
            if registrations.contains_key(id) {
                return Err("Uma sessão com este identificador já está aberta.".into());
            }
            registrations.insert(id.to_owned(), generation);
        }
        self.send_session(SessionIntent::Open {
            id: id.into(),
            config,
            generation,
        })
        .inspect_err(|_| {
            let mut registrations = lock(&self.registrations);
            if registrations.get(id) == Some(&generation) {
                registrations.remove(id);
            }
        })
    }

    /// Enqueues a live analysis request for an open session.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn analyze(
        &self,
        id: &str,
        request_id: u64,
        request: LiveRequest,
        settings: LiveSettings,
    ) -> Result<(), String> {
        self.send_session(SessionIntent::Analyze {
            id: id.into(),
            request_id,
            request,
            settings,
        })
    }

    /// Enqueues a live cancellation; failures surface as lifecycle errors.
    pub fn cancel_live(&self, id: String, request_id: u64) {
        let _ = self.send_session(SessionIntent::Cancel { id, request_id });
    }

    /// Unregisters `id` (filtering stale envelopes) and closes its session.
    pub fn close(&self, id: String) {
        lock(&self.registrations).remove(&id);
        let _ = self.send_session(SessionIntent::Close { id });
    }

    /// Starts (replacing) a Chess.com search.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn search_chesscom(&self, request: imports::SearchRequest) -> Result<(), String> {
        self.import_intents
            .as_ref()
            .ok_or(CLOSED)?
            .send(ImportIntent::Search(request))
            .map_err(|_| CLOSED.to_string())
    }

    /// Cancels a Chess.com search by request ID.
    pub fn cancel_chesscom(&self, id: String) {
        if let Some(sender) = &self.import_intents {
            let _ = sender.send(ImportIntent::Cancel(id));
        }
    }

    /// Drains completed import events.
    pub fn drain_imports(&self) -> Vec<imports::Event> {
        self.import_events.try_iter().collect()
    }

    /// Lists one saved-games page through the history port.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn list_games(
        &self,
        cursor: Option<engineroom_application::db::history::GameCursor>,
    ) -> Result<(), String> {
        self.send_history(HistoryIntent::ListGames(cursor))
    }

    /// Requests current storage sizes through the history port.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn storage_stats(&self) -> Result<(), String> {
        self.send_history(HistoryIntent::StorageStats)
    }

    /// Requests a cache clear through the history port.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn clear_cache(&self) -> Result<(), String> {
        self.send_history(HistoryIntent::ClearCache)
    }

    /// Requests a history clear through the history port.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn clear_history(&self) -> Result<(), String> {
        self.send_history(HistoryIntent::ClearHistory)
    }

    /// Loads a saved review configuration through the history port.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn load_game(&self, id: i64, reanalyze: bool, request_id: u64) -> Result<(), String> {
        self.send_history(HistoryIntent::LoadGame(id, reanalyze, request_id))
    }

    /// Deletes a saved game through the history port.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn delete_game(&self, id: i64) -> Result<(), String> {
        self.send_history(HistoryIntent::DeleteGame(id))
    }

    /// Enqueues a text-file read on the isolated file queue.
    ///
    /// # Errors
    /// Returns an error when the backend has begun shutdown.
    pub fn read_file(&self, path: PathBuf) -> Result<(), String> {
        self.file_intents
            .as_ref()
            .ok_or(CLOSED)?
            .send(path)
            .map_err(|_| CLOSED.to_string())
    }

    /// Drains completed file reads, in queue order.
    pub fn drain_files(&self) -> Vec<Result<String, String>> {
        self.files.try_iter().collect()
    }

    /// Drains side-channel data events (play, probe, history, exports).
    pub fn drain_data(&self) -> Vec<DataEvent> {
        self.data.try_iter().collect()
    }

    /// Drains analysis envelopes belonging to currently registered generations.
    pub fn drain(&self) -> Vec<Envelope> {
        self.events
            .try_iter()
            .filter_map(|(generation, event)| {
                let current = lock(&self.registrations).get(&event.session_id).copied();
                (current == Some(generation)).then_some(event)
            })
            .collect()
    }

    /// Drains asynchronous session lifecycle acknowledgements.
    pub fn drain_lifecycle(&self) -> Vec<Lifecycle> {
        self.lifecycle.try_iter().collect()
    }

    /// Cancels the play job registered under `request`, if any.
    pub fn cancel_play(&self, request: u64) {
        if let Some(job) = lock(&self.play_tasks).get(&request) {
            job.cancel.send_replace(true);
        }
    }

    /// Runs a play move job under `request`, deduplicating concurrent
    /// requests with the same ID.
    ///
    /// `job` receives the shared engine factory and a cancellation token
    /// and returns the move future. The result is published unless the
    /// job was cancelled, mirroring the previous bridge behaviour.
    /// `job` must only construct the future; it must not block.
    pub fn spawn_play_move<F, Fut>(&self, request: u64, job: F)
    where
        F: FnOnce(Arc<dyn EngineFactory>, Cancellation) -> Fut + Send + 'static,
        Fut: Future<Output = Result<String, String>> + Send + 'static,
    {
        self.spawn_play(request, job, move |result| {
            DataEvent::PlayMove(request, result)
        });
    }

    /// Runs a training-aid evaluation job under `request`, deduplicating
    /// concurrent requests with the same ID.
    ///
    /// See [`Backend::spawn_play_move`] for the job contract.
    pub fn spawn_play_aid<F, Fut>(&self, request: u64, job: F)
    where
        F: FnOnce(Arc<dyn EngineFactory>, Cancellation) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Vec<(usize, i32)>, String>> + Send + 'static,
    {
        self.spawn_play(request, job, move |result| {
            DataEvent::PlayAid(request, result)
        });
    }

    fn spawn_play<F, Fut, E>(
        &self,
        request: u64,
        job: F,
        publish: impl FnOnce(E) -> DataEvent + Send + 'static,
    ) where
        F: FnOnce(Arc<dyn EngineFactory>, Cancellation) -> Fut + Send + 'static,
        Fut: Future<Output = E> + Send + 'static,
        E: Send + 'static,
    {
        let mut tasks = lock(&self.play_tasks);
        tasks.retain(|_, job| !job.task.is_finished());
        if tasks.contains_key(&request) {
            return;
        }
        let (cancel_tx, closed) = tokio::sync::watch::channel(false);
        let cancel = Cancellation {
            closed,
            revision: None,
        };
        let gate = cancel.clone();
        let factory = self.factory.clone();
        let publisher = self.data_publisher.clone();
        let task = self.runtime.spawn(async move {
            let result = job(factory, cancel).await;
            if gate.check().is_ok() {
                publisher.publish(publish(result));
            }
        });
        tasks.insert(
            request,
            PlayTask {
                cancel: cancel_tx,
                task,
            },
        );
    }

    /// Starts an engine probe unless one is already in flight.
    ///
    /// The slot is claimed before spawning: a duplicate start must not
    /// detach the in-flight task that shutdown awaits.
    pub fn start_probe(&self) {
        let mut slot = lock(&self.probe_task);
        if slot.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        let factory = self.factory.clone();
        let cancel = Cancellation {
            closed: self.probe_cancel.subscribe(),
            revision: None,
        };
        let publisher = self.data_publisher.clone();
        let task = self.runtime.spawn(async move {
            let result = probe::run(factory.as_ref(), &cancel).await;
            publisher.publish(DataEvent::Probe(result));
        });
        *slot = Some(task);
    }
}

fn publish_lifecycle(sender: &mpsc::Sender<Lifecycle>, wake: &Wake, event: Lifecycle) {
    let _ = sender.send(event);
    wake();
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.probe_cancel.send(true);
        let probe = lock(&self.probe_task).take();
        if let Some(task) = probe {
            let _ = self.runtime.block_on(task);
        }
        {
            let tasks = self.play_tasks.get_mut().unwrap_or_else(|e| e.into_inner());
            for job in tasks.values() {
                job.cancel.send_replace(true);
            }
            for (_, job) in tasks.drain() {
                let _ = self.runtime.block_on(job.task);
            }
        }
        self.import_intents.take();
        if let Some(actor) = self.import_actor.take() {
            let _ = self.runtime.block_on(actor);
        }
        self.file_intents.take();
        if let Some(actor) = self.file_actor.take() {
            let _ = self.runtime.block_on(actor);
        }
        self.history_intents.take();
        if let Some(actor) = self.history_actor.take() {
            let _ = self.runtime.block_on(actor);
        }
        self.session_intents.take();
        if let Some(actor) = self.session_actor.take() {
            let _ = self.runtime.block_on(actor);
        }
    }
}

#[cfg(test)]
mod tests;
