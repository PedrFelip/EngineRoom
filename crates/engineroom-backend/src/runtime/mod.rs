//! Tokio runtime, actors and task coordination for the native session API.
//!
//! [`Backend`] owns the multi-threaded Tokio runtime and its actors: the
//! session actor (open/analyze/cancel/close with per-generation
//! registration), the Chess.com import actor, the isolated history and
//! file queues, and cancellable play/probe tasks. Dropping it shuts down in
//! order and awaits engine teardown before the lease is released.
//!
//! Hosts talk to it through a cloneable [`BackendHandle`] with a typed API
//! ([`Command`], [`Query`], [`BackendEvent`], [`BackendError`]): commands
//! and queries are accepted or rejected without blocking, and every outcome
//! comes back from a single [`BackendHandle::drain`]. Hosts inject a
//! [`Wake`] callback, the engine factory/repository ports, and play jobs as
//! closures that receive the factory and a
//! [`Cancellation`](crate::review::engine::Cancellation). Replacing the
//! history backend only requires passing a different [`Library`] port;
//! session handling never observes it.
//!
//! # Queues
//!
//! Each actor reads its own bounded mailbox (see `queue`), so a slow
//! history query, file read or engine teardown never delays another
//! queue. Full mailboxes reject ordinary work with [`BackendError::Busy`]
//! instead of blocking the UI; cancellations and closes are always
//! admitted and served first, and a newer analysis or load replaces the
//! queued one it supersedes. Closing a session runs as its own task: other
//! sessions keep opening, analyzing and closing meanwhile, and intents for
//! the closing ID wait, in order, until its teardown finished.

pub mod probe;

mod api;
mod ports;
mod queue;

pub use api::{
    BackendError, BackendEvent, Command, DataEvent, Lifecycle, LifecycleOrigin, Query, Queue,
    Service,
};
pub use ports::{FileReader, Library, LocalFileReader, Wake};
pub use queue::OutboxStats;

use crate::{
    imports::{self, ImportTasks},
    review::{
        engine::{Cancellation, EngineFactory},
        repository::Repository,
        session::{Resources, ReviewSessions, SchedulerMode},
        types::{LiveRequest, LiveSettings, ReviewConfig, ReviewError, ReviewErrorCode},
    },
};
use engineroom_application::db::history::GameCursor;
use queue::{Intent, Mailbox, Merge, Outbox};
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    ops::Deref,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

/// Message returned by operations submitted after shutdown began.
const CLOSED: &str = "bridge encerrada";
/// Saved games returned per history listing, matching the desktop pages.
const HISTORY_PAGE: usize = 100;
/// Owner label used for every session/import owned by the single window.
const OWNER: &str = "window";

/// Pending session intents admitted before [`BackendError::Busy`].
pub const SESSION_CAPACITY: usize = 256;
/// Pending Chess.com intents admitted before [`BackendError::Busy`].
pub const IMPORT_CAPACITY: usize = 8;
/// Pending history/storage intents admitted before [`BackendError::Busy`].
pub const HISTORY_CAPACITY: usize = 32;
/// Pending file reads admitted before [`BackendError::Busy`].
pub const FILE_CAPACITY: usize = 8;

/// Cloneable publisher for detached jobs (for example, file-dialog exports
/// owned by the host) that report through [`DataEvent`].
#[derive(Clone)]
pub struct DataPublisher {
    inner: Arc<Inner>,
}

impl DataPublisher {
    /// Queues `event` and invokes the wake callback.
    pub fn publish(&self, event: DataEvent) {
        self.inner.outbox.push_data(event);
        (self.inner.wake)();
    }
}

enum ImportIntent {
    Search(imports::SearchRequest),
    Cancel(String),
}

impl Intent for ImportIntent {
    fn merge(&self, newer: &Self) -> Merge {
        match (self, newer) {
            // A newer search replaces the owner's pending one.
            (Self::Search(queued), Self::Search(newer)) if queued.owner == newer.owner => {
                Merge::Replace
            }
            (Self::Search(queued), Self::Cancel(id)) if queued.request_id == *id => Merge::Drop,
            (Self::Cancel(queued), Self::Cancel(id)) if queued == id => Merge::Absorb,
            _ => Merge::Keep,
        }
    }
    fn urgent(&self) -> bool {
        matches!(self, Self::Cancel(_))
    }
    fn follows(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (Self::Cancel(id), Self::Search(search)) => search.request_id == *id,
            _ => false,
        }
    }
}

enum SessionIntent {
    Open {
        id: String,
        config: Box<ReviewConfig>,
        generation: u64,
    },
    Analyze {
        id: String,
        request_id: u64,
        live: Box<(LiveRequest, LiveSettings)>,
    },
    Cancel {
        id: String,
        request_id: u64,
    },
    Close {
        id: String,
    },
}

impl SessionIntent {
    fn id(&self) -> &str {
        match self {
            Self::Open { id, .. }
            | Self::Analyze { id, .. }
            | Self::Cancel { id, .. }
            | Self::Close { id } => id,
        }
    }
}

impl Intent for SessionIntent {
    fn merge(&self, newer: &Self) -> Merge {
        if self.id() != newer.id() {
            return Merge::Keep;
        }
        match (self, newer) {
            // Latest navigation wins: only the newest live request matters.
            (
                Self::Analyze {
                    request_id: old, ..
                },
                Self::Analyze {
                    request_id: new, ..
                },
            )
            | (
                Self::Cancel {
                    request_id: old, ..
                },
                Self::Cancel {
                    request_id: new, ..
                },
            ) => {
                if new >= old {
                    Merge::Replace
                } else {
                    Merge::Absorb
                }
            }
            // A pending request already covered by a newer cancellation
            // would only start to be cancelled: drop it.
            (
                Self::Analyze {
                    request_id: old, ..
                },
                Self::Cancel {
                    request_id: new, ..
                },
            ) if old <= new => Merge::Drop,
            // Closing makes pending live work of the same session moot.
            (Self::Analyze { .. } | Self::Cancel { .. }, Self::Close { .. }) => Merge::Drop,
            // A repeated close adds nothing: one `Closed` acknowledges both.
            (Self::Close { .. }, Self::Close { .. }) => Merge::Absorb,
            _ => Merge::Stop,
        }
    }
    fn urgent(&self) -> bool {
        matches!(self, Self::Cancel { .. } | Self::Close { .. })
    }
    fn follows(&self, earlier: &Self) -> bool {
        self.id() == earlier.id()
    }
}

enum HistoryIntent {
    ListGames(Option<GameCursor>),
    StorageStats,
    ClearCache,
    ClearHistory,
    LoadGame(i64, bool, u64),
    DeleteGame(i64),
}

impl Intent for HistoryIntent {
    /// Merges only with the newest queued intent, so results keep the
    /// submission order and reads never move ahead of mutations.
    fn merge(&self, newer: &Self) -> Merge {
        match (self, newer) {
            (Self::ListGames(None), Self::ListGames(None))
            | (Self::StorageStats, Self::StorageStats)
            | (Self::LoadGame(..), Self::LoadGame(..)) => Merge::Replace,
            (Self::ClearCache, Self::ClearCache) | (Self::ClearHistory, Self::ClearHistory) => {
                Merge::Absorb
            }
            (Self::DeleteGame(queued), Self::DeleteGame(id)) if queued == id => Merge::Absorb,
            _ => Merge::Stop,
        }
    }
}

impl Intent for PathBuf {}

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

/// State shared by the handle, the actors and the tracked tasks.
struct Inner {
    scheduler: SchedulerMode,
    runtime: tokio::runtime::Handle,
    factory: Arc<dyn EngineFactory>,
    wake: Wake,
    sessions: Mailbox<SessionIntent>,
    imports: Mailbox<ImportIntent>,
    history: Mailbox<HistoryIntent>,
    files: Mailbox<PathBuf>,
    generation: AtomicU64,
    registrations: Mutex<HashMap<String, u64>>,
    outbox: Outbox,
    /// Play jobs by request ID; `None` once shutdown began.
    play_tasks: Mutex<Option<HashMap<u64, PlayTask>>>,
    probe_cancel: tokio::sync::watch::Sender<bool>,
    /// The in-flight probe; `Err(())` once shutdown began.
    probe_task: Mutex<Result<Option<tokio::task::JoinHandle<()>>, ()>>,
}

impl Inner {
    fn notify(&self) {
        (self.wake)();
    }

    fn lifecycle(&self, event: Lifecycle) {
        self.outbox.push_lifecycle(event);
        self.notify();
    }

    fn data(&self, event: DataEvent) {
        self.outbox.push_data(event);
        self.notify();
    }

    fn registered(&self, id: &str) -> Option<u64> {
        lock(&self.registrations).get(id).copied()
    }

    fn unregister(&self, id: &str, generation: u64) {
        let mut registrations = lock(&self.registrations);
        if registrations.get(id) == Some(&generation) {
            registrations.remove(id);
        }
    }
}

/// Cloneable, thread-safe host API of a running [`Backend`].
///
/// Every method returns without waiting for the actors. After the owning
/// [`Backend`] is dropped, commands and queries fail with
/// [`BackendError::Closed`] and new jobs are not started.
#[derive(Clone)]
pub struct BackendHandle {
    inner: Arc<Inner>,
}

/// Owned Tokio runtime plus its actors and tracked tasks.
///
/// Dropping the backend cancels probes and play tasks, drains the import,
/// file, history and session actors in order, and only then releases the
/// runtime: engine teardown is always awaited, never detached.
pub struct Backend {
    handle: BackendHandle,
    runtime: tokio::runtime::Runtime,
    /// Actors in shutdown order: imports, files, history, sessions.
    actors: Vec<tokio::task::JoinHandle<()>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Deref for Backend {
    type Target = BackendHandle;

    fn deref(&self) -> &BackendHandle {
        &self.handle
    }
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
        let (probe_cancel, _) = tokio::sync::watch::channel(false);
        let inner = Arc::new(Inner {
            scheduler,
            runtime: runtime.handle().clone(),
            factory: factory.clone(),
            wake,
            sessions: Mailbox::new(Queue::Sessions, SESSION_CAPACITY),
            imports: Mailbox::new(Queue::Imports, IMPORT_CAPACITY),
            history: Mailbox::new(Queue::History, HISTORY_CAPACITY),
            files: Mailbox::new(Queue::Files, FILE_CAPACITY),
            generation: AtomicU64::new(0),
            registrations: Mutex::new(HashMap::new()),
            outbox: Outbox::default(),
            play_tasks: Mutex::new(Some(HashMap::new())),
            probe_cancel,
            probe_task: Mutex::new(Ok(None)),
        });
        let sessions =
            Arc::new(ReviewSessions::new(factory, repository, resources).with_scheduler(scheduler));
        let actors = vec![
            runtime.spawn(import_actor(inner.clone(), http)),
            runtime.spawn(file_actor(inner.clone(), files)),
            runtime.spawn(history_actor(inner.clone(), history)),
            runtime.spawn(session_actor(inner.clone(), sessions)),
        ];
        Ok(Self {
            handle: BackendHandle { inner },
            runtime,
            actors,
        })
    }

    /// Returns a cloneable handle to this backend's API.
    #[must_use]
    pub fn handle(&self) -> BackendHandle {
        self.handle.clone()
    }

    /// Runs `future` on the owned runtime and returns its output.
    ///
    /// Intended for hosts/tests that must await port operations (such as
    /// seeding storage) with the same runtime that owns the actors.
    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }
}

impl BackendHandle {
    /// Returns the configured session execution strategy.
    #[must_use]
    pub fn scheduler(&self) -> SchedulerMode {
        self.inner.scheduler
    }

    /// Submits a command without blocking.
    ///
    /// # Errors
    /// [`BackendError::SessionExists`] when opening an ID that is still
    /// registered, [`BackendError::Busy`] when the target queue is full
    /// (cancellations and closes are always admitted), and
    /// [`BackendError::Closed`] after shutdown began.
    pub fn send(&self, command: Command) -> Result<(), BackendError> {
        let inner = &self.inner;
        match command {
            Command::OpenReview { id, config } => self.open(id, config),
            Command::AnalyzePosition {
                id,
                request_id,
                request,
                settings,
            } => inner.sessions.push(SessionIntent::Analyze {
                id,
                request_id,
                live: Box::new((request, settings)),
            }),
            Command::CancelLive { id, request_id } => inner
                .sessions
                .push(SessionIntent::Cancel { id, request_id }),
            Command::CloseReview { id } => {
                lock(&inner.registrations).remove(&id);
                inner.sessions.push(SessionIntent::Close { id })
            }
            Command::SearchChessCom(request) => inner.imports.push(ImportIntent::Search(request)),
            Command::CancelChessCom { request_id } => {
                inner.imports.push(ImportIntent::Cancel(request_id))
            }
            Command::ReadFile(path) => inner.files.push(path),
            Command::DeleteGame(id) => inner.history.push(HistoryIntent::DeleteGame(id)),
            Command::ClearCache => inner.history.push(HistoryIntent::ClearCache),
            Command::ClearHistory => inner.history.push(HistoryIntent::ClearHistory),
            Command::StartProbe => self.start_probe(),
            Command::CancelPlay(request) => {
                self.cancel_play(request);
                Ok(())
            }
        }
    }

    /// Submits a read whose result arrives as [`BackendEvent::Data`].
    ///
    /// # Errors
    /// [`BackendError::Busy`] when the history queue is full and
    /// [`BackendError::Closed`] after shutdown began.
    pub fn query(&self, query: Query) -> Result<(), BackendError> {
        self.inner.history.push(match query {
            Query::ListGames { cursor } => HistoryIntent::ListGames(cursor),
            Query::LoadGame {
                id,
                reanalyze,
                request_id,
            } => HistoryIntent::LoadGame(id, reanalyze, request_id),
            Query::StorageStats => HistoryIntent::StorageStats,
        })
    }

    /// Drains every pending event: imports, data, files, lifecycle, then
    /// the analysis envelopes of currently registered generations.
    #[must_use]
    pub fn drain(&self) -> Vec<BackendEvent> {
        self.inner.outbox.drain(|id| self.inner.registered(id))
    }

    /// Consolidation counters of the event outbox.
    #[must_use]
    pub fn outbox_stats(&self) -> OutboxStats {
        self.inner.outbox.stats()
    }

    /// Returns a publisher for detached host jobs reporting [`DataEvent`]s.
    #[must_use]
    pub fn data_publisher(&self) -> DataPublisher {
        DataPublisher {
            inner: self.inner.clone(),
        }
    }

    /// Spawns a detached job on the owned runtime.
    ///
    /// Detached jobs are not awaited during shutdown beyond runtime
    /// teardown; tracked work (sessions, imports, play, probes) is.
    pub fn spawn_detached<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.inner.runtime.spawn(future);
    }

    fn open(&self, id: String, config: ReviewConfig) -> Result<(), BackendError> {
        let inner = &self.inner;
        let generation = inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut registrations = lock(&inner.registrations);
            if registrations.contains_key(&id) {
                return Err(BackendError::SessionExists);
            }
            registrations.insert(id.clone(), generation);
        }
        inner
            .sessions
            .push(SessionIntent::Open {
                id: id.clone(),
                config: Box::new(config),
                generation,
            })
            .inspect_err(|_| inner.unregister(&id, generation))
    }

    fn cancel_play(&self, request: u64) {
        if let Some(job) = lock(&self.inner.play_tasks)
            .as_ref()
            .and_then(|tasks| tasks.get(&request))
        {
            job.cancel.send_replace(true);
        }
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
        self.spawn_play(request, job, move |result| {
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
        let mut guard = lock(&self.inner.play_tasks);
        let Some(tasks) = guard.as_mut() else {
            return;
        };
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
        let inner = self.inner.clone();
        let task = self.inner.runtime.spawn(async move {
            let result = job(inner.factory.clone(), cancel).await;
            if gate.check().is_ok() {
                inner.data(publish(result));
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
    fn start_probe(&self) -> Result<(), BackendError> {
        let mut slot = lock(&self.inner.probe_task);
        let Ok(slot) = slot.as_mut() else {
            return Err(BackendError::Closed);
        };
        if slot.as_ref().is_some_and(|task| !task.is_finished()) {
            return Ok(());
        }
        let cancel = Cancellation {
            closed: self.inner.probe_cancel.subscribe(),
            revision: None,
        };
        let inner = self.inner.clone();
        *slot = Some(self.inner.runtime.spawn(async move {
            let result = probe::run(inner.factory.as_ref(), &cancel).await;
            inner.data(DataEvent::Probe(result.map_err(BackendError::Review)));
        }));
        Ok(())
    }
}

async fn import_actor(inner: Arc<Inner>, http: Arc<dyn imports::Http>) {
    let tasks = ImportTasks::new(http);
    while let Some(intent) = inner.imports.recv().await {
        match intent {
            ImportIntent::Search(request) => {
                let id = request.request_id.clone();
                let publisher = inner.clone();
                if let Err(error) = tasks
                    .replace(request, move |event| {
                        publisher.outbox.push_import(event);
                        publisher.notify();
                    })
                    .await
                {
                    inner.outbox.push_import(imports::Event {
                        request_id: id,
                        body: imports::EventBody::Error { error },
                    });
                    inner.notify();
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
}

async fn file_actor(inner: Arc<Inner>, files: Arc<dyn FileReader>) {
    while let Some(path) = inner.files.recv().await {
        let result = files
            .read_to_string(&path)
            .await
            .map_err(BackendError::File);
        inner.outbox.push_file(result);
        inner.notify();
    }
}

/// Runs one history-port call, or reports `service` as unavailable.
async fn with_library<'a, T, F>(
    library: Option<&'a Arc<dyn Library>>,
    service: Service,
    call: impl FnOnce(&'a dyn Library) -> F,
) -> Result<T, BackendError>
where
    F: Future<Output = Result<T, ReviewError>> + 'a,
{
    match library {
        Some(library) => call(library.as_ref()).await.map_err(BackendError::Review),
        None => Err(BackendError::Unavailable(service)),
    }
}

/// Isolated queue over the injected Library port, so storage work never
/// delays session intents.
async fn history_actor(inner: Arc<Inner>, history: Option<Arc<dyn Library>>) {
    let library = history.as_ref();
    while let Some(intent) = inner.history.recv().await {
        let event = match intent {
            HistoryIntent::ListGames(cursor) => {
                let append = cursor.is_some();
                let result = with_library(library, Service::History, |library| {
                    library.list_games(HISTORY_PAGE, cursor)
                })
                .await;
                DataEvent::Games(result, append)
            }
            HistoryIntent::LoadGame(id, reanalyze, request_id) => {
                let result = with_library(library, Service::History, |library| {
                    library.review_config(id)
                })
                .await
                .map(|config| config.map(Box::new));
                DataEvent::Game(result, reanalyze, request_id)
            }
            HistoryIntent::DeleteGame(id) => {
                let result =
                    with_library(library, Service::History, |library| library.delete_game(id))
                        .await;
                DataEvent::Deleted(id, result)
            }
            HistoryIntent::StorageStats => DataEvent::Storage(
                with_library(library, Service::Storage, |library| library.storage_stats()).await,
            ),
            HistoryIntent::ClearCache => DataEvent::Cleared(
                with_library(library, Service::Storage, |library| library.clear_cache()).await,
                false,
            ),
            HistoryIntent::ClearHistory => DataEvent::Cleared(
                with_library(library, Service::Storage, |library| library.clear_games()).await,
                true,
            ),
        };
        inner.data(event);
    }
}

/// Session actor state: closes in flight and the intents waiting on them.
struct SessionActor {
    inner: Arc<Inner>,
    sessions: Arc<ReviewSessions>,
    closes: tokio::task::JoinSet<(String, crate::review::types::Result<()>)>,
    closing: HashMap<tokio::task::Id, String>,
    /// Intents for IDs whose close is in flight, replayed in order after it.
    deferred: HashMap<String, VecDeque<SessionIntent>>,
}

/// Serializes intents per session ID and filters envelope delivery by the
/// generation registered at open. Closes run concurrently, so one slow
/// teardown never blocks other sessions.
async fn session_actor(inner: Arc<Inner>, sessions: Arc<ReviewSessions>) {
    let mut actor = SessionActor {
        inner,
        sessions,
        closes: tokio::task::JoinSet::new(),
        closing: HashMap::new(),
        deferred: HashMap::new(),
    };
    loop {
        tokio::select! {
            biased;
            Some(done) = actor.closes.join_next_with_id(), if !actor.closes.is_empty() => {
                actor.finish_close(done);
            }
            intent = actor.inner.sessions.recv() => {
                let Some(intent) = intent else { break };
                actor.dispatch(intent);
            }
        }
    }
    // Shutdown: await in-flight teardowns; deferred intents are dropped.
    actor.deferred.clear();
    while let Some(done) = actor.closes.join_next_with_id().await {
        actor.finish_close(done);
    }
    actor.sessions.shutdown().await;
}

impl SessionActor {
    fn dispatch(&mut self, intent: SessionIntent) {
        if let Some(waiting) = self.deferred.get_mut(intent.id()) {
            // Waiting intents follow the mailbox policy, and opens already
            // superseded by a later close are dropped (that close's `Closed`
            // acknowledges them). Per ID this leaves at most a close, the
            // current open, and one cancel followed by one analysis, so a
            // stuck teardown cannot grow this queue.
            let inner = &self.inner;
            let stale = |queued: &SessionIntent| match queued {
                SessionIntent::Open { id, generation, .. } => {
                    inner.registered(id) != Some(*generation)
                }
                _ => false,
            };
            // Re-merge after pruning: removing a stale open can make two
            // closes adjacent, and they must coalesce.
            let pending = std::mem::take(waiting);
            for queued in pending.into_iter().chain(std::iter::once(intent)) {
                if stale(&queued) {
                    continue;
                }
                if let Some(queued) = queue::merge_into(waiting, queued) {
                    waiting.push_back(queued);
                }
            }
            return;
        }
        let inner = &self.inner;
        match intent {
            SessionIntent::Open {
                id,
                config,
                generation,
            } => {
                if inner.registered(&id) != Some(generation) {
                    return;
                }
                let publisher = inner.clone();
                match self.sessions.open(&id, OWNER, *config, move |event| {
                    if publisher.registered(&event.session_id) == Some(generation) {
                        publisher.outbox.push_review(generation, event);
                        publisher.notify();
                    }
                    // Never refuse: a full outbox consolidates instead.
                    true
                }) {
                    Ok(()) => inner.lifecycle(Lifecycle::Opened { id }),
                    Err(error) => {
                        inner.unregister(&id, generation);
                        inner.lifecycle(Lifecycle::Error {
                            id,
                            error,
                            origin: LifecycleOrigin::Open,
                        });
                    }
                }
            }
            SessionIntent::Analyze {
                id,
                request_id,
                live,
            } => {
                let (request, settings) = *live;
                if let Err(error) = self
                    .sessions
                    .analyze_position(&id, OWNER, request_id, request, settings)
                {
                    inner.lifecycle(Lifecycle::Error {
                        id,
                        error,
                        origin: LifecycleOrigin::Analyze,
                    });
                }
            }
            SessionIntent::Cancel { id, request_id } => {
                if let Err(error) = self.sessions.enqueue_live_cancel(&id, OWNER, request_id) {
                    inner.lifecycle(Lifecycle::Error {
                        id,
                        error,
                        origin: LifecycleOrigin::Cancel,
                    });
                }
            }
            SessionIntent::Close { id } => {
                let sessions = self.sessions.clone();
                let key = id.clone();
                let task = self.closes.spawn(async move {
                    let result = sessions.close(&key, OWNER).await;
                    (key, result)
                });
                self.closing.insert(task.id(), id.clone());
                self.deferred.insert(id, VecDeque::new());
            }
        }
    }

    fn finish_close(
        &mut self,
        done: Result<
            (tokio::task::Id, (String, crate::review::types::Result<()>)),
            tokio::task::JoinError,
        >,
    ) {
        let (id, result) = match done {
            Ok((task, (id, result))) => {
                self.closing.remove(&task);
                (id, result)
            }
            Err(error) => {
                let Some(id) = self.closing.remove(&error.id()) else {
                    return;
                };
                let failure =
                    ReviewError::new(ReviewErrorCode::Session, "close", error.to_string());
                (id, Err(failure))
            }
        };
        self.inner.lifecycle(match result {
            Ok(()) => Lifecycle::Closed { id: id.clone() },
            Err(error) => Lifecycle::Error {
                id: id.clone(),
                error,
                origin: LifecycleOrigin::Close,
            },
        });
        for intent in self.deferred.remove(&id).unwrap_or_default() {
            self.dispatch(intent);
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let inner = &self.handle.inner;
        let _ = inner.probe_cancel.send(true);
        let probe = std::mem::replace(&mut *lock(&inner.probe_task), Err(()));
        if let Ok(Some(task)) = probe {
            let _ = self.runtime.block_on(task);
        }
        let tasks = lock(&inner.play_tasks).take().unwrap_or_default();
        for job in tasks.values() {
            job.cancel.send_replace(true);
        }
        for (_, job) in tasks {
            let _ = self.runtime.block_on(job.task);
        }
        let mut actors = std::mem::take(&mut self.actors).into_iter();
        let mailboxes: [&dyn Fn(); 4] = [
            &|| inner.imports.close(),
            &|| inner.files.close(),
            &|| inner.history.close(),
            &|| inner.sessions.close(),
        ];
        for close in mailboxes {
            close();
            if let Some(actor) = actors.next() {
                let _ = self.runtime.block_on(actor);
            }
        }
    }
}

#[cfg(test)]
mod tests;
