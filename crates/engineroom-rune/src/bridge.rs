//! Tokio ownership and event delivery for the native session API.
use engineroom_backend::review::{
    engine::EngineFactory,
    native_engine::NativeEngineFactory,
    repository::{BypassCacheRepository, CacheMode, Repository, SqliteRepository},
    session::{Resources, ReviewSessions, SchedulerMode},
    types::{Envelope, LiveRequest, LiveSettings, ReviewConfig, ReviewError},
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

// Integration contract: drain() retains the existing analysis stream; drain_lifecycle()
// reports asynchronous open/close acknowledgements and typed failures. Consumers should
// associate these with session IDs and ignore superseded opens.
/// The operation that produced a [`BridgeLifecycle::Error`].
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

#[derive(Debug, Clone)]
pub enum BridgeLifecycle {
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

enum ImportIntent {
    Search(engineroom_backend::imports::SearchRequest),
    Cancel(String),
}

enum Intent {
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
    ReadFile(PathBuf),
    ListGames(Option<engineroom_backend::db::games::GameCursor>),
    StorageStats,
    ClearCache,
    ClearHistory,
    LoadGame(i64, bool, u64),
    DeleteGame(i64),
}

pub enum DataEvent {
    PlayAid(u64, Result<Vec<(usize, i32)>, String>),
    PlayMove(u64, Result<String, String>),
    Games(
        Result<engineroom_backend::db::games::GamePage, String>,
        bool,
    ),
    Deleted(i64, Result<(), String>),
    Probe(Result<Option<String>, String>),
    PgnExport(Result<Option<()>, String>),
    Storage(Result<engineroom_backend::db::stats::StorageStats, String>),
    Cleared(Result<(), String>, bool),
    Game(Result<Option<Box<ReviewConfig>>, String>, bool, u64),
}

pub struct Bridge {
    scheduler: SchedulerMode,
    runtime: tokio::runtime::Runtime,
    import_actor: Option<tokio::task::JoinHandle<()>>,
    import_intents: Option<tokio::sync::mpsc::UnboundedSender<ImportIntent>>,
    import_events: mpsc::Receiver<engineroom_backend::imports::Event>,
    actor: Option<tokio::task::JoinHandle<()>>,
    intents: Option<tokio::sync::mpsc::UnboundedSender<Intent>>,
    generation: Arc<AtomicU64>,
    registrations: Arc<std::sync::Mutex<HashMap<String, u64>>>,
    events: mpsc::Receiver<(u64, Envelope)>,
    lifecycle: mpsc::Receiver<BridgeLifecycle>,
    files: mpsc::Receiver<Result<String, String>>,
    data: mpsc::Receiver<DataEvent>,
    play_tasks: std::sync::Mutex<HashMap<u64, PlayTask>>,
    probe_cancel: tokio::sync::watch::Sender<bool>,
    probe_task: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    probe_factory: Arc<dyn EngineFactory>,
    data_sender: mpsc::Sender<DataEvent>,
    data_wake: Arc<dyn Fn() + Send + Sync>,
}
struct PlayTask {
    cancel: tokio::sync::watch::Sender<bool>,
    task: tokio::task::JoinHandle<()>,
}

impl Bridge {
    pub fn from_environment(wake: rune::Waker) -> Result<Self, String> {
        Self::new_with_modes(wake, resolve_scheduler_mode()?, resolve_cache_mode()?)
    }

    pub fn new_with_modes(
        wake: rune::Waker,
        scheduler: SchedulerMode,
        cache: CacheMode,
    ) -> Result<Self, String> {
        // A missing engine must not disable storage, history, file and Chess.com
        // imports: the acquisition error is reported only when a review starts.
        let engine = engine_path();
        let base = crate::desktop_paths::data_dir()
            .map_err(|e| format!("Diretório de dados indisponível: {e}"))?;
        std::fs::create_dir_all(&base)
            .map_err(|e| format!("Não foi possível criar {}: {e}", base.display()))?;
        crate::desktop_paths::migrate_databases(&base)
            .map_err(|e| format!("Não foi possível importar os dados anteriores: {e}"))?;
        let db = base.join("engineroom.db");
        let repository = Arc::new(SqliteRepository::new(db.clone()));
        let http =
            Arc::new(engineroom_backend::imports::ChessComHttp::new().map_err(|e| e.to_string())?);
        Self::with_data_ports(
            Arc::new(NativeEngineFactory::with_concurrency(
                engine,
                engine_slots(),
            )),
            match cache {
                CacheMode::Enabled => repository.clone(),
                CacheMode::Bypass => Arc::new(BypassCacheRepository::new(repository.clone())),
            },
            Some(repository),
            Arc::new(move || (wake)()),
            http,
            Some(db),
            detect_resources(),
            scheduler,
        )
    }

    #[must_use]
    pub fn scheduler(&self) -> SchedulerMode {
        self.scheduler
    }

    #[cfg(test)]
    pub fn with_ports(
        factory: Arc<dyn EngineFactory>,
        repository: Arc<dyn Repository>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::with_ports_and_scheduler(factory, repository, None, SchedulerMode::default(), wake)
    }

    #[cfg(test)]
    pub fn with_ports_and_scheduler(
        factory: Arc<dyn EngineFactory>,
        repository: Arc<dyn Repository>,
        resources: Option<Resources>,
        scheduler: SchedulerMode,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        Self::with_data_ports(
            factory,
            repository,
            None,
            wake,
            Arc::new(engineroom_backend::imports::ChessComHttp::new().map_err(|e| e.to_string())?),
            None,
            resources,
            scheduler,
        )
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "internal bridge constructor wires all injected native ports"
    )]
    fn with_data_ports(
        factory: Arc<dyn EngineFactory>,
        repository: Arc<dyn Repository>,
        data_repo: Option<Arc<SqliteRepository>>,
        wake: Arc<dyn Fn() + Send + Sync>,
        http: Arc<dyn engineroom_backend::imports::Http>,
        db_path: Option<PathBuf>,
        resources: Option<Resources>,
        scheduler: SchedulerMode,
    ) -> Result<Self, String> {
        let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
        let (import_tx, import_events) = mpsc::channel();
        let (import_intents, mut import_rx) = tokio::sync::mpsc::unbounded_channel();
        let import_wake = wake.clone();
        let import_actor = runtime.spawn(async move {
            use engineroom_backend::imports::{Event, EventBody, ImportTasks};
            let tasks = ImportTasks::new(http);
            while let Some(intent) = import_rx.recv().await {
                match intent {
                    ImportIntent::Search(request) => {
                        let id = request.request_id.clone();
                        let tx = import_tx.clone();
                        let wake = import_wake.clone();
                        if let Err(error) = tasks
                            .replace(request, move |event| {
                                let _ = tx.send(event);
                                wake();
                            })
                            .await
                        {
                            let _ = import_tx.send(Event {
                                request_id: id,
                                body: EventBody::Error { error },
                            });
                            import_wake();
                        }
                    }
                    ImportIntent::Cancel(id) => {
                        let _ = tasks.cancel("window", &id).await;
                    }
                }
            }
            if let Some(shutdown) = tasks.begin_shutdown() {
                shutdown.await;
            }
        });
        let sessions = Arc::new(
            ReviewSessions::new(factory.clone(), repository, resources).with_scheduler(scheduler),
        );
        let (sender, events) = mpsc::channel();
        let (lifecycle_tx, lifecycle) = mpsc::channel();
        let (files_tx, files) = mpsc::channel();
        let (data_tx, data) = mpsc::channel();
        let (intents, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let generation = Arc::new(AtomicU64::new(0));
        let data_wake = wake.clone();
        let data_sender = data_tx.clone();
        let registrations = Arc::new(std::sync::Mutex::new(HashMap::<String, u64>::new()));
        let current_registrations = registrations.clone();
        let (probe_cancel, _) = tokio::sync::watch::channel(false);
        let actor = runtime.spawn(async move {
            while let Some(intent) = receiver.recv().await {
                match intent {
                    Intent::Open {
                        id,
                        config,
                        generation,
                    } => {
                        if current_registrations
                            .lock()
                            .expect("session registrations lock")
                            .get(&id)
                            != Some(&generation)
                        {
                            continue;
                        }
                        let event_sender = sender.clone();
                        let event_wake = wake.clone();
                        let event_registrations = current_registrations.clone();
                        match sessions.open(&id, "window", config, move |event| {
                            if event_registrations
                                .lock()
                                .expect("session registrations lock")
                                .get(&event.session_id)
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
                                    &wake,
                                    BridgeLifecycle::Opened { id },
                                );
                            }
                            Err(error) => {
                                let mut registrations = current_registrations
                                    .lock()
                                    .expect("session registrations lock");
                                if registrations.get(&id) == Some(&generation) {
                                    registrations.remove(&id);
                                }
                                drop(registrations);
                                publish_lifecycle(
                                    &lifecycle_tx,
                                    &wake,
                                    BridgeLifecycle::Error {
                                        id,
                                        error,
                                        origin: LifecycleOrigin::Open,
                                    },
                                );
                            }
                        }
                    }
                    Intent::Analyze {
                        id,
                        request_id,
                        request,
                        settings,
                    } => {
                        if let Err(error) =
                            sessions.analyze_position(&id, "window", request_id, request, settings)
                        {
                            publish_lifecycle(
                                &lifecycle_tx,
                                &wake,
                                BridgeLifecycle::Error {
                                    id,
                                    error,
                                    origin: LifecycleOrigin::Analyze,
                                },
                            );
                        }
                    }
                    Intent::Cancel { id, request_id } => {
                        if let Err(error) = sessions.enqueue_live_cancel(&id, "window", request_id)
                        {
                            publish_lifecycle(
                                &lifecycle_tx,
                                &wake,
                                BridgeLifecycle::Error {
                                    id,
                                    error,
                                    origin: LifecycleOrigin::Cancel,
                                },
                            );
                        }
                    }
                    Intent::ListGames(cursor) => {
                        let append = cursor.is_some();
                        let result = match &data_repo {
                            Some(repo) => repo
                                .list_games(100, cursor)
                                .await
                                .map_err(|e| e.to_string()),
                            None => Err("Histórico indisponível".into()),
                        };
                        let _ = data_tx.send(DataEvent::Games(result, append));
                        wake();
                    }
                    Intent::LoadGame(id, reanalyze, request_id) => {
                        let result = match &data_repo {
                            Some(repo) => repo
                                .review_config(id)
                                .await
                                .map(|config| config.map(Box::new))
                                .map_err(|e| e.to_string()),
                            None => Err("Histórico indisponível".into()),
                        };
                        let _ = data_tx.send(DataEvent::Game(result, reanalyze, request_id));
                        wake();
                    }
                    Intent::DeleteGame(id) => {
                        let result = match &data_repo {
                            Some(repo) => repo
                                .delete_game(id)
                                .await
                                .map_err(|error| error.to_string()),
                            None => Err("Histórico indisponível".into()),
                        };
                        let _ = data_tx.send(DataEvent::Deleted(id, result));
                        wake();
                    }
                    Intent::StorageStats => {
                        let result = match &data_repo {
                            Some(repo) => repo
                                .storage_stats()
                                .await
                                .map(|mut stats| {
                                    // The repository reports table sizes; the file
                                    // size is owned by the desktop bridge.
                                    if let Some(path) = &db_path {
                                        stats.db_bytes = std::fs::metadata(path)
                                            .map(|metadata| metadata.len())
                                            .unwrap_or(0);
                                    }
                                    stats
                                })
                                .map_err(|e| e.to_string()),
                            None => Err("Armazenamento indisponível".into()),
                        };
                        let _ = data_tx.send(DataEvent::Storage(result));
                        wake();
                    }
                    Intent::ClearCache | Intent::ClearHistory => {
                        let history = matches!(intent, Intent::ClearHistory);
                        let result = match &data_repo {
                            Some(repo) if history => {
                                repo.clear_games().await.map_err(|e| e.to_string())
                            }
                            Some(repo) => repo.clear_cache().await.map_err(|e| e.to_string()),
                            None => Err("Armazenamento indisponível".into()),
                        };
                        let _ = data_tx.send(DataEvent::Cleared(result, history));
                        wake();
                    }
                    Intent::ReadFile(path) => {
                        let result = tokio::task::spawn_blocking(move || {
                            std::fs::read_to_string(&path)
                                .map_err(|e| format!("Não foi possível ler o arquivo: {e}"))
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Falha ao ler arquivo: {e}")));
                        let _ = files_tx.send(result);
                        wake();
                    }
                    Intent::Close { id } => {
                        let result = sessions.close(&id, "window").await;
                        publish_lifecycle(
                            &lifecycle_tx,
                            &wake,
                            match result {
                                Ok(()) => BridgeLifecycle::Closed { id },
                                Err(error) => BridgeLifecycle::Error {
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
        Ok(Self {
            scheduler,
            play_tasks: std::sync::Mutex::new(HashMap::new()),
            runtime,
            import_actor: Some(import_actor),
            import_intents: Some(import_intents),
            import_events,
            actor: Some(actor),
            intents: Some(intents),
            generation,
            registrations,
            events,
            lifecycle,
            files,
            data,
            probe_cancel,
            probe_task: std::sync::Mutex::new(None),
            probe_factory: factory,
            data_sender,
            data_wake,
        })
    }

    pub fn cancel_play(&self, request: u64) {
        if let Some(job) = self
            .play_tasks
            .lock()
            .expect("play tasks lock")
            .get(&request)
        {
            job.cancel.send_replace(true);
        }
    }
    #[cfg(test)]
    pub fn play_move(&self, request: u64, rating: u32, position: String) {
        self.play_opponent_move(request, crate::play::Opponent::Rated(rating), position);
    }
    pub fn play_opponent_move(
        &self,
        request: u64,
        opponent: crate::play::Opponent,
        position: String,
    ) {
        let mut tasks = self.play_tasks.lock().expect("play tasks lock");
        tasks.retain(|_, job| !job.task.is_finished());
        if tasks.contains_key(&request) {
            return;
        }
        let (cancel_tx, closed) = tokio::sync::watch::channel(false);
        let factory = self.probe_factory.clone();
        let cancel = engineroom_backend::review::engine::Cancellation {
            closed,
            revision: None,
        };
        let events = self.data_sender.clone();
        let wake = self.data_wake.clone();
        let task = self.runtime.spawn(async move {
            let result =
                crate::play::opponent_move(factory.as_ref(), &cancel, opponent, &position).await;
            if cancel.check().is_ok() {
                let _ = events.send(DataEvent::PlayMove(request, result));
                wake();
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

    pub fn play_aid(&self, request: u64, positions: Vec<(usize, crate::play::AidPosition)>) {
        let mut tasks = self.play_tasks.lock().expect("play tasks lock");
        tasks.retain(|_, job| !job.task.is_finished());
        let (cancel_tx, closed) = tokio::sync::watch::channel(false);
        let factory = self.probe_factory.clone();
        let events = self.data_sender.clone();
        let wake = self.data_wake.clone();
        let task = self.runtime.spawn(async move {
            let cancel = engineroom_backend::review::engine::Cancellation {
                closed,
                revision: None,
            };
            let result = crate::play::evaluate_aids(factory.as_ref(), &cancel, positions).await;
            if cancel.check().is_ok() {
                let _ = events.send(DataEvent::PlayAid(request, result));
                wake();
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

    fn send(&self, intent: Intent) -> Result<(), String> {
        self.intents
            .as_ref()
            .ok_or("bridge encerrada")?
            .send(intent)
            .map_err(|_| "bridge encerrada".into())
    }
    pub fn open(&self, id: &str, config: ReviewConfig) -> Result<(), String> {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut registrations = self
                .registrations
                .lock()
                .expect("session registrations lock");
            if registrations.contains_key(id) {
                return Err("Uma sessão com este identificador já está aberta.".into());
            }
            registrations.insert(id.to_owned(), generation);
        }
        self.send(Intent::Open {
            id: id.into(),
            config,
            generation,
        })
    }
    pub fn analyze(
        &self,
        id: &str,
        request_id: u64,
        request: LiveRequest,
        mut settings: LiveSettings,
    ) -> Result<(), String> {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        settings.threads = settings
            .threads
            .min((threads / engine_slots()).max(1) as u32);
        settings.memory_mb = settings.memory_mb.min(512);
        self.send(Intent::Analyze {
            id: id.into(),
            request_id,
            request,
            settings,
        })
    }
    pub fn cancel_live(&self, id: String, request_id: u64) {
        let _ = self.send(Intent::Cancel { id, request_id });
    }
    pub fn close(&self, id: String) {
        self.registrations
            .lock()
            .expect("session registrations lock")
            .remove(&id);
        let _ = self.send(Intent::Close { id });
    }
    pub fn search_chesscom(
        &self,
        request: engineroom_backend::imports::SearchRequest,
    ) -> Result<(), String> {
        self.import_intents
            .as_ref()
            .ok_or("bridge encerrada")?
            .send(ImportIntent::Search(request))
            .map_err(|_| "bridge encerrada".into())
    }
    pub fn cancel_chesscom(&self, id: String) {
        if let Some(sender) = &self.import_intents {
            let _ = sender.send(ImportIntent::Cancel(id));
        }
    }
    pub fn drain_imports(&self) -> Vec<engineroom_backend::imports::Event> {
        self.import_events.try_iter().collect()
    }
    pub fn list_games(
        &self,
        cursor: Option<engineroom_backend::db::games::GameCursor>,
    ) -> Result<(), String> {
        self.send(Intent::ListGames(cursor))
    }
    pub fn storage_stats(&self) -> Result<(), String> {
        self.send(Intent::StorageStats)
    }
    pub fn clear_cache(&self) -> Result<(), String> {
        self.send(Intent::ClearCache)
    }
    pub fn clear_history(&self) -> Result<(), String> {
        self.send(Intent::ClearHistory)
    }
    pub fn load_game(&self, id: i64, reanalyze: bool, request_id: u64) -> Result<(), String> {
        self.send(Intent::LoadGame(id, reanalyze, request_id))
    }
    pub fn delete_game(&self, id: i64) -> Result<(), String> {
        self.send(Intent::DeleteGame(id))
    }
    pub fn export_pgn(&self, pgn: String, review: engineroom_backend::review::types::ReviewResult) {
        let events = self.data_sender.clone();
        let wake = self.data_wake.clone();
        self.runtime.spawn(async move {
            let result = async {
                let Some(file) = rfd::AsyncFileDialog::new()
                    .add_filter("PGN", &["pgn"])
                    .set_file_name("revisao-anotada.pgn")
                    .save_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = file.path().to_owned();
                tokio::task::spawn_blocking(move || {
                    let annotated = crate::pgn_export::annotated_pgn(&pgn, &review)?;
                    crate::pgn_export::save_pgn(&path, &annotated)
                        .map_err(|error| error.to_string())?;
                    Ok(Some(()))
                })
                .await
                .map_err(|error| error.to_string())?
            }
            .await;
            let _ = events.send(DataEvent::PgnExport(result));
            wake();
        });
    }

    pub fn start_probe(&self) {
        // Lock the slot before spawning: a second start while one is in flight
        // must be rejected, otherwise its JoinHandle would replace (detach) the
        // first one and Drop could no longer await that probe's teardown.
        let mut slot = self.probe_task.lock().expect("probe task lock");
        if slot.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        let factory = self.probe_factory.clone();
        let cancel = engineroom_backend::review::engine::Cancellation {
            closed: self.probe_cancel.subscribe(),
            revision: None,
        };
        let events = self.data_sender.clone();
        let wake = self.data_wake.clone();
        let task = self.runtime.spawn(async move {
            let result = crate::engine_probe::run(factory.as_ref(), &cancel).await;
            let _ = events.send(DataEvent::Probe(result));
            wake();
        });
        *slot = Some(task);
    }
    pub fn drain_data(&self) -> Vec<DataEvent> {
        self.data.try_iter().collect()
    }
    pub fn read_file(&self, path: PathBuf) -> Result<(), String> {
        self.send(Intent::ReadFile(path))
    }
    pub fn drain_files(&self) -> Vec<Result<String, String>> {
        self.files.try_iter().collect()
    }
    pub fn drain(&self) -> Vec<Envelope> {
        self.events
            .try_iter()
            .filter_map(|(generation, event)| {
                let current = self
                    .registrations
                    .lock()
                    .expect("session registrations lock")
                    .get(&event.session_id)
                    .copied();
                (current == Some(generation)).then_some(event)
            })
            .collect()
    }
    pub fn drain_lifecycle(&self) -> Vec<BridgeLifecycle> {
        self.lifecycle.try_iter().collect()
    }
}
/// Resolves the review scheduler mode from CLI arguments or `ENGINE_ROOM_SCHEDULER`.
///
/// Uses [`SchedulerMode::Native`] when no mode is selected.
pub fn resolve_scheduler_mode() -> Result<SchedulerMode, String> {
    let env = match std::env::var_os("ENGINE_ROOM_SCHEDULER") {
        Some(value) => Some(
            value
                .into_string()
                .map_err(|_| "ENGINE_ROOM_SCHEDULER não é UTF-8 válido.".to_string())?,
        ),
        None => None,
    };
    parse_scheduler_mode(
        rune::extra_args().iter().map(String::as_str),
        env.as_deref(),
    )
}

pub(crate) fn parse_scheduler_mode<'a>(
    args: impl IntoIterator<Item = &'a str>,
    env: Option<&str>,
) -> Result<SchedulerMode, String> {
    let mut cli = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg {
            "--native-scheduler" => cli = Some(SchedulerMode::Native),
            "--pipeline-scheduler" => cli = Some(SchedulerMode::Pipeline),
            "--scheduler" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "Valor ausente para --scheduler.".to_string())?;
                cli = Some(parse_scheduler_label(value, "--scheduler")?);
            }
            _ if arg.starts_with("--scheduler=") => {
                let value = &arg["--scheduler=".len()..];
                cli = Some(parse_scheduler_label(value, "--scheduler")?);
            }
            _ => {}
        }
    }
    if let Some(mode) = cli {
        return Ok(mode);
    }
    match env.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(SchedulerMode::default()),
        Some(value) => parse_scheduler_label(value, "ENGINE_ROOM_SCHEDULER"),
    }
}

fn parse_scheduler_label(value: &str, source: &str) -> Result<SchedulerMode, String> {
    if value.eq_ignore_ascii_case("native") {
        Ok(SchedulerMode::Native)
    } else if value.eq_ignore_ascii_case("pipeline") {
        Ok(SchedulerMode::Pipeline)
    } else {
        Err(format!(
            "Modo de agendador inválido em {source}: '{value}' (use 'pipeline' ou 'native')."
        ))
    }
}

/// Resolves the position cache mode with CLI options taking precedence.
pub fn resolve_cache_mode() -> Result<CacheMode, String> {
    let env = std::env::var("ENGINE_ROOM_CACHE");
    let env = match &env {
        Ok(value) => Some(value.as_str()),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err("ENGINE_ROOM_CACHE não é UTF-8 válido.".into());
        }
    };
    parse_cache_mode(rune::extra_args().iter().map(String::as_str), env)
}

fn parse_cache_mode<'a>(
    args: impl IntoIterator<Item = &'a str>,
    env: Option<&str>,
) -> Result<CacheMode, String> {
    let mut cli = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--no-cache" {
            cli = Some(CacheMode::Bypass);
        } else if arg == "--cache" {
            let value = args.next().ok_or("Valor ausente para --cache.")?;
            cli = Some(parse_cache_label(value, "--cache")?);
        } else if let Some(value) = arg.strip_prefix("--cache=") {
            cli = Some(parse_cache_label(value, "--cache")?);
        }
    }
    if let Some(mode) = cli {
        return Ok(mode);
    }
    match env.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(CacheMode::default()),
        Some(value) => parse_cache_label(value, "ENGINE_ROOM_CACHE"),
    }
}

fn parse_cache_label(value: &str, source: &str) -> Result<CacheMode, String> {
    if value.eq_ignore_ascii_case("on") {
        Ok(CacheMode::Enabled)
    } else if value.eq_ignore_ascii_case("off") {
        Ok(CacheMode::Bypass)
    } else {
        Err(format!(
            "Modo de cache inválido em {source}: '{value}' (use 'on' ou 'off')."
        ))
    }
}

/// Fallback memory budget in MiB when host total RAM cannot be read.
const FALLBACK_MEMORY_MB: u32 = 2048;
/// Minimum host memory budget in MiB reported to session sizing.
const MIN_MEMORY_MB: u32 = 16;
/// Maximum thread count reported to session sizing.
const MAX_DETECTED_THREADS: u32 = 256;

pub(crate) fn detect_resources() -> Option<Resources> {
    let threads = read_proc_file("/proc/cpuinfo")
        .as_deref()
        .and_then(parse_cpuinfo_physical_cores)
        .or_else(|| {
            std::thread::available_parallelism()
                .ok()
                .map(|n| u32::try_from((n.get() / 2).max(1)).unwrap_or(MAX_DETECTED_THREADS))
        })?
        .clamp(1, MAX_DETECTED_THREADS);
    let memory_mb = read_proc_file("/proc/meminfo")
        .as_deref()
        .and_then(parse_meminfo_mb)
        .unwrap_or(FALLBACK_MEMORY_MB)
        .clamp(MIN_MEMORY_MB, u32::MAX);
    Some(Resources { threads, memory_mb })
}

pub(crate) fn parse_cpuinfo_physical_cores(cpuinfo: &str) -> Option<u32> {
    #[derive(Default)]
    struct CpuBlock {
        seen_processor: bool,
        physical_id: Option<u32>,
        core_id: Option<u32>,
        cpu_cores: Option<u32>,
    }

    impl CpuBlock {
        fn is_empty(&self) -> bool {
            !self.seen_processor
                && self.physical_id.is_none()
                && self.core_id.is_none()
                && self.cpu_cores.is_none()
        }
    }

    let mut unique_cores = BTreeSet::new();
    let mut sockets_with_core_id = BTreeSet::new();
    let mut socket_cpu_cores = BTreeMap::new();
    let mut block = CpuBlock::default();

    let mut flush = |block: &mut CpuBlock| {
        let pid = block.physical_id.unwrap_or(0);
        if let Some(cid) = block.core_id {
            unique_cores.insert((pid, cid));
            sockets_with_core_id.insert(pid);
        } else if let Some(cores) = block.cpu_cores.filter(|&c| c > 0) {
            socket_cpu_cores
                .entry(pid)
                .and_modify(|existing: &mut u32| *existing = (*existing).max(cores))
                .or_insert(cores);
        }
        *block = CpuBlock::default();
    };

    for line in cpuinfo.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut block);
            continue;
        }
        let Some((key, value)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "processor" => {
                if !block.is_empty() {
                    flush(&mut block);
                }
                block.seen_processor = true;
            }
            "physical id" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    block.physical_id = Some(parsed);
                }
            }
            "core id" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    block.core_id = Some(parsed);
                }
            }
            "cpu cores" => {
                if let Ok(parsed) = value.parse::<u32>() {
                    block.cpu_cores = Some(parsed);
                }
            }
            _ => {}
        }
    }
    flush(&mut block);

    let mut total = u32::try_from(unique_cores.len()).unwrap_or(u32::MAX);
    for (pid, cores) in socket_cpu_cores {
        if !sockets_with_core_id.contains(&pid) {
            total = total.saturating_add(cores);
        }
    }
    (total > 0).then_some(total)
}

pub(crate) fn parse_meminfo_mb(meminfo: &str) -> Option<u32> {
    for line in meminfo.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("MemTotal:") {
            let mut parts = rest.split_whitespace();
            let kb = parts.next()?.parse::<u64>().ok()?;
            if let Some(unit) = parts.next()
                && !unit.eq_ignore_ascii_case("kb")
            {
                return None;
            }
            let mb = u32::try_from(kb / 1024).unwrap_or(u32::MAX);
            return Some(mb);
        }
    }
    None
}

fn read_proc_file(path: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string(path).ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        None
    }
}

/// Resolves Stockfish without making a missing executable fatal for the bridge.
// Two bounded groups allow analysis and play to progress together without
// creating a process for every open tab. Each owner awaits its own teardown.
fn engine_slots() -> usize {
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .clamp(1, 2)
}

fn engine_path() -> PathBuf {
    crate::desktop_paths::stockfish_path().unwrap_or_else(|_| {
        engine_fallback(std::env::var_os("ENGINE_ROOM_STOCKFISH").map(PathBuf::from))
    })
}

/// Unvalidated engine candidate used when [`crate::desktop_paths::stockfish_path`] fails.
fn engine_fallback(override_path: Option<PathBuf>) -> PathBuf {
    override_path
        .unwrap_or_else(|| crate::desktop_paths::workspace_root().join("resources/stockfish"))
}

fn publish_lifecycle(
    sender: &mpsc::Sender<BridgeLifecycle>,
    wake: &Arc<dyn Fn() + Send + Sync>,
    event: BridgeLifecycle,
) {
    let _ = sender.send(event);
    wake();
}
impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.probe_cancel.send(true);
        if let Some(task) = self.probe_task.get_mut().expect("probe task lock").take() {
            let _ = self.runtime.block_on(task);
        }
        let tasks = self.play_tasks.get_mut().expect("play tasks lock");
        for job in tasks.values() {
            job.cancel.send_replace(true);
        }
        for (_, job) in tasks.drain() {
            let _ = self.runtime.block_on(job.task);
        }
        self.import_intents.take();
        if let Some(actor) = self.import_actor.take() {
            let _ = self.runtime.block_on(actor);
        }
        self.intents.take();
        if let Some(actor) = self.actor.take() {
            let _ = self.runtime.block_on(actor);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
#[path = "bridge/play_qa_tests.rs"]
mod play_qa_tests;
