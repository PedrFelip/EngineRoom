//! Tokio runtime, actors and task coordination for the native session API.
//!
//! [`Backend`] owns the multi-threaded Tokio runtime and its actors: the
//! session actor (open/analyze/cancel/close with per-generation
//! registration), the Chess.com import actor, the isolated history, file,
//! export and puzzle queues, and tracked play/probe/export tasks and puzzle
//! library updates. Dropping it
//! signals every cancellation first, awaits tracked tasks in parallel
//! (non-engine work bounded by [`SHUTDOWN_GRACE`]), closes the mailboxes
//! in order and awaits engine teardown before the lease is released.
//!
//! Hosts talk to it through a cloneable [`BackendHandle`] with a typed API
//! ([`Command`], [`Query`], [`BackendEvent`], [`BackendError`]): commands
//! and queries are accepted or rejected without blocking, and every outcome
//! comes back from a single [`BackendHandle::drain`]. Hosts inject a
//! [`Wake`] callback and the engine factory/repository ports. Play requests
//! use [`Command::PlayMove`] and [`Command::PlayAid`]. Replacing the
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
//!
//! # Modules
//!
//! This module keeps the shared state (`Inner`), construction and the
//! command/query dispatch of [`BackendHandle`]. Each actor and its intent
//! policy lives in `actors` (`sessions`, `history`, `files`, `imports`,
//! `exports`, `puzzles`); play/probe jobs in `play`; the puzzle library
//! update in `puzzles`; the ordered teardown in
//! `shutdown`; mailboxes and the outbox in `queue`; tracked tasks in
//! `tasks`. The queue and task modules are the observation points for
//! admission, merging and cancellation.

pub mod probe;

mod actors;
mod api;
mod play;
mod ports;
mod puzzles;
mod queue;
mod shutdown;
mod tasks;

pub use api::{
    BackendError, BackendEvent, Command, DataEvent, GameList, Lifecycle, LifecycleOrigin,
    ListScope, PuzzleEvent, Query, Queue, Service, TaskKind,
};
pub use ports::{FileReader, Library, LocalFileReader, PuzzleStore, Wake};
pub use queue::OutboxStats;

#[cfg(test)]
use actors::exports::ExportGate;
use actors::{
    exports::ExportIntent, history::HistoryIntent, imports::ImportIntent, puzzles::PuzzleIntent,
    sessions::SessionIntent,
};
use tasks::TaskRegistry;

use crate::{
    imports,
    review::{
        engine::EngineFactory,
        repository::Repository,
        session::{Resources, ReviewSessions, SchedulerMode},
        standby::Standby,
        types::ReviewConfig,
    },
};
use queue::{Mailbox, Outbox};
use std::{
    collections::HashMap,
    future::Future,
    ops::Deref,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// Message returned by operations submitted after shutdown began.
const CLOSED: &str = "bridge encerrada";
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
/// Pending PGN exports admitted before [`BackendError::Busy`].
pub const EXPORT_CAPACITY: usize = 2;
/// Pending puzzle reads admitted before [`BackendError::Busy`]; writes are
/// always admitted.
pub const PUZZLE_CAPACITY: usize = 16;
/// How long `Drop` waits for a cancelled puzzle library update. One blocked
/// in the network is abandoned: it only owns a temporary file, which the
/// next update reclaims.
pub const PUZZLE_UPDATE_GRACE: Duration = Duration::from_secs(1);
/// Global grace for non-engine tasks and export actors during shutdown:
/// after every cancellation is signalled, this bounds how long `Drop`
/// waits for work that does not own an engine lease before abandoning it
/// to the runtime's own shutdown timeout. Engine teardown (sessions,
/// play and probe ports) is still awaited to completion.
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
/// Upper bound for engine teardown (play/probe jobs and the session actor)
/// during shutdown. Engine teardown is normally awaited well within it;
/// past it, the runtime shutdown drops the remaining tasks and each engine
/// process is killed synchronously by its port's `Drop`, so closing the
/// app never hangs and never leaves an orphan process.
pub const ENGINE_SHUTDOWN_GRACE: Duration = Duration::from_secs(15);
/// How long Play keeps an idle engine for its next request. Other owners
/// evict it on demand, so this only bounds the memory of an idle process.
pub const PLAY_ENGINE_IDLE: Duration = Duration::from_secs(120);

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
    /// Keeps the last Chess.com listing; `None` keeps nothing.
    pub searches: Option<Arc<dyn imports::SearchStore>>,
    /// Puzzle library/progress port; `None` reports puzzles as unavailable.
    pub puzzles: Option<Arc<dyn PuzzleStore>>,
    /// Text-file reader for session file imports.
    pub files: Arc<dyn FileReader>,
    /// Concurrent engine groups sharing this host; live analysis settings
    /// are clamped to this share of threads and a bounded hash size.
    pub engine_slots: usize,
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
            searches: None,
            puzzles: None,
            files: Arc::new(LocalFileReader),
            engine_slots: crate::host::resources::engine_slots(),
        }
    }
}

/// State shared by the handle, the actors and the tracked tasks.
struct Inner {
    scheduler: SchedulerMode,
    engine_slots: usize,
    runtime: tokio::runtime::Handle,
    /// Lease factory for sessions and probes; evicts the idle Play engine.
    factory: Arc<dyn EngineFactory>,
    /// Lease factory for Play jobs; parks their engine between requests.
    play_factory: Arc<dyn EngineFactory>,
    standby: Arc<Standby>,
    wake: Wake,
    sessions: Mailbox<SessionIntent>,
    imports: Mailbox<ImportIntent>,
    history: Mailbox<HistoryIntent>,
    files: Mailbox<PathBuf>,
    exports: Mailbox<ExportIntent>,
    puzzles: Mailbox<PuzzleIntent>,
    puzzle_store: Option<Arc<dyn PuzzleStore>>,
    generation: AtomicU64,
    registrations: Mutex<HashMap<String, u64>>,
    outbox: Outbox,
    /// Play jobs (moves and aids) by request ID.
    play_tasks: Arc<TaskRegistry<u64>>,
    /// The single in-flight probe, keyed by `()`.
    probe_tasks: Arc<TaskRegistry<()>>,
    /// The single puzzle library update, keyed by `()`.
    puzzle_updates: Arc<TaskRegistry<()>>,
    /// Running PGN exports by request ID.
    export_tasks: Arc<TaskRegistry<u64>>,
    /// Export IDs whose cancellation is still in flight. Checked after an
    /// export registers, so a cancellation racing the registration is
    /// never lost; consumed by the matching `Cancel` intent.
    export_cancels: Mutex<std::collections::HashSet<u64>>,
    /// Test-only blocking gate inside the export closure (see [`ExportGate`]).
    #[cfg(test)]
    export_gate: Mutex<Option<Arc<ExportGate>>>,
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

    fn puzzle(&self, event: PuzzleEvent) {
        self.data(DataEvent::Puzzle(event));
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

    #[cfg(test)]
    fn set_export_gate(&self, gate: Option<Arc<ExportGate>>) {
        *lock(&self.export_gate) = gate;
    }

    #[cfg(test)]
    fn export_gate(&self) -> Option<Arc<ExportGate>> {
        lock(&self.export_gate).clone()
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
/// Dropping the backend signals every tracked cancellation first, awaits
/// play/probe/export tasks in parallel (exports bounded by
/// [`SHUTDOWN_GRACE`]), drains the import, export, file, history,
/// puzzle and session actors in order — awaiting engine teardown before the lease
/// is released — and finally shuts the runtime down explicitly so a stuck
/// blocking task cannot hang the drop.
pub struct Backend {
    handle: BackendHandle,
    runtime: Option<tokio::runtime::Runtime>,
    /// Actors in shutdown order: imports, exports, files, history,
    /// puzzles, sessions.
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
            searches,
            puzzles,
            files,
            engine_slots,
        } = config;
        let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
        let standby = Standby::new(factory, PLAY_ENGINE_IDLE);
        let factory = standby.evicting();
        let inner = Arc::new(Inner {
            scheduler,
            engine_slots,
            runtime: runtime.handle().clone(),
            factory: factory.clone(),
            play_factory: standby.reusing(),
            standby,
            wake,
            sessions: Mailbox::new(Queue::Sessions, SESSION_CAPACITY),
            imports: Mailbox::new(Queue::Imports, IMPORT_CAPACITY),
            history: Mailbox::new(Queue::History, HISTORY_CAPACITY),
            files: Mailbox::new(Queue::Files, FILE_CAPACITY),
            exports: Mailbox::new(Queue::Exports, EXPORT_CAPACITY),
            puzzles: Mailbox::new(Queue::Puzzles, PUZZLE_CAPACITY),
            puzzle_store: puzzles,
            generation: AtomicU64::new(0),
            registrations: Mutex::new(HashMap::new()),
            outbox: Outbox::default(),
            play_tasks: TaskRegistry::new(),
            probe_tasks: TaskRegistry::new(),
            puzzle_updates: TaskRegistry::new(),
            export_tasks: TaskRegistry::new(),
            export_cancels: Mutex::new(std::collections::HashSet::new()),
            #[cfg(test)]
            export_gate: Mutex::new(None),
        });
        let sessions =
            Arc::new(ReviewSessions::new(factory, repository, resources).with_scheduler(scheduler));
        let actors = vec![
            runtime.spawn(actors::imports::run(inner.clone(), http, searches)),
            runtime.spawn(actors::exports::run(inner.clone())),
            runtime.spawn(actors::files::run(inner.clone(), files)),
            runtime.spawn(actors::history::run(inner.clone(), history)),
            runtime.spawn(actors::puzzles::run(inner.clone())),
            runtime.spawn(actors::sessions::run(inner.clone(), sessions)),
        ];
        Ok(Self {
            handle: BackendHandle { inner },
            runtime: Some(runtime),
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
        self.runtime
            .as_ref()
            .expect("runtime já encerrado")
            .block_on(future)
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
                live: Box::new((
                    request,
                    crate::host::resources::clamp_live_settings(settings, inner.engine_slots),
                )),
            }),
            Command::CancelLive { id, request_id } => inner
                .sessions
                .push(SessionIntent::Cancel { id, request_id }),
            Command::CloseReview { id } => {
                // Serialize registration changes with mailbox admission.
                // Otherwise a concurrent reopen can overtake this close.
                let mut registrations = lock(&inner.registrations);
                inner
                    .sessions
                    .push(SessionIntent::Close { id: id.clone() })?;
                registrations.remove(&id);
                Ok(())
            }
            Command::SearchChessCom(request) => inner.imports.push(ImportIntent::Search(request)),
            Command::CancelChessCom { request_id } => {
                inner.imports.push(ImportIntent::Cancel(request_id))
            }
            Command::SaveSearch(search) => inner.imports.push(ImportIntent::Save(search)),
            Command::ForgetSearch => inner.imports.push(ImportIntent::Forget),
            Command::ReadFile(path) => inner.files.push(path),
            Command::DeleteGame(id) => inner.history.push(HistoryIntent::DeleteGame(id)),
            Command::ClearCache => inner.history.push(HistoryIntent::ClearCache),
            Command::ClearHistory => inner.history.push(HistoryIntent::ClearHistory),
            Command::StartProbe => self.start_probe(),
            Command::PlayMove {
                request,
                opponent,
                moves,
            } => self.start_move(request, opponent, moves),
            Command::PlayAid { request, positions } => self.start_aid(request, positions),
            Command::CancelPlay(request) => {
                self.cancel_play(request);
                Ok(())
            }
            Command::ExportPgn {
                request_id,
                path,
                pgn,
                review,
                policy,
            } => inner.exports.push(ExportIntent::Start {
                request_id,
                path,
                pgn,
                review,
                policy,
            }),
            Command::RecordPuzzle {
                score,
                attempt,
                daily,
            } => inner.puzzles.push(PuzzleIntent::Record {
                score,
                attempt,
                daily,
            }),
            Command::SetPuzzleGoal(solves) => inner.puzzles.push(PuzzleIntent::SetGoal(solves)),
            Command::UpdatePuzzles(source) => self.start_puzzle_update(source),
            Command::CancelPuzzleUpdate => {
                inner.puzzle_updates.cancel(&());
                Ok(())
            }
            Command::PreviewAnnotations {
                request_id,
                pgn,
                review,
                policy,
            } => inner.exports.push(ExportIntent::Preview {
                request_id,
                pgn,
                review,
                policy,
            }),
            Command::LoadLuauScript { request_id, path } => inner
                .exports
                .push(ExportIntent::LoadScript { request_id, path }),
            Command::CancelExport { request_id } => {
                // Sinaliza já: uma exportação em execução confere o
                // cancelamento antes de persistir. O intento enfileirado
                // descarta a exportação que ainda não começou (o merge
                // substitui a `Start` correspondente) ou reconhece a que
                // já publicou o próprio cancelamento.
                lock(&inner.export_cancels).insert(request_id);
                inner.export_tasks.cancel(&request_id);
                inner
                    .exports
                    .push(ExportIntent::Cancel(request_id))
                    .inspect_err(|_| {
                        lock(&inner.export_cancels).remove(&request_id);
                    })
            }
        }
    }

    /// Submits a read whose result arrives as [`BackendEvent::Data`].
    ///
    /// # Errors
    /// [`BackendError::Busy`] when the history or puzzle queue is full and
    /// [`BackendError::Closed`] after shutdown began.
    pub fn query(&self, query: Query) -> Result<(), BackendError> {
        let puzzles = &self.inner.puzzles;
        self.inner.history.push(match query {
            Query::LoadPuzzles => return puzzles.push(PuzzleIntent::Load),
            Query::NextPuzzle {
                rating,
                topic,
                recent,
            } => {
                return puzzles.push(PuzzleIntent::Next {
                    rating,
                    topic,
                    recent,
                });
            }
            Query::PuzzleOverview(history) => {
                return puzzles.push(PuzzleIntent::Overview(history));
            }
            Query::PuzzleHistory { page } => return puzzles.push(PuzzleIntent::History(page)),
            Query::SavedSearch => return self.inner.imports.push(ImportIntent::Load),
            Query::ListGames(list) => HistoryIntent::ListGames(list),
            Query::LoadGame {
                id,
                reanalyze,
                request_id,
            } => HistoryIntent::LoadGame(id, reanalyze, request_id),
            Query::GamePreviews(ids) => HistoryIntent::Previews(ids),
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

    fn open(&self, id: String, config: ReviewConfig) -> Result<(), BackendError> {
        let inner = &self.inner;
        // Both open and close lock registrations before the mailbox. The
        // actor releases the mailbox lock before consulting registrations.
        let mut registrations = lock(&inner.registrations);
        if registrations.contains_key(&id) {
            return Err(BackendError::SessionExists);
        }
        let generation = inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
        inner.sessions.push(SessionIntent::Open {
            id: id.clone(),
            config: Box::new(config),
            generation,
        })?;
        registrations.insert(id, generation);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
