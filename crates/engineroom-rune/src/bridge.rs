//! Rune adapter over the backend runtime (`engineroom_backend::runtime`).
//!
//! The Tokio runtime, session/import/history/file actors, play and probe
//! tasks, generation registry, cancellation and ordered shutdown now live
//! in `engineroom-backend`. This module keeps only Rune/desktop concerns:
//! converting the Rune [`rune::Waker`], resolving the engine/database
//! paths and CLI/environment modes, wiring the SQLite history port, the
//! PGN export file dialog, and adapting play jobs (which use Rune's
//! match types) to the typed backend job interface. The public API is
//! unchanged for the rest of the crate.
use engineroom_backend::{
    imports,
    review::{
        engine::EngineFactory,
        native_engine::NativeEngineFactory,
        repository::{BypassCacheRepository, CacheMode, Repository, SqliteRepository},
        session::{Resources, SchedulerMode},
        types::{LiveRequest, LiveSettings, ReviewConfig},
    },
    runtime::{Backend, Config as BackendConfig, Library},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};
// Test modules in `bridge/` historically imported these through `super::*`.
#[cfg(test)]
use engineroom_backend::review::types::ReviewError;
#[cfg(test)]
use std::sync::{atomic::Ordering, mpsc};

pub use engineroom_backend::runtime::{DataEvent, Lifecycle as BridgeLifecycle, LifecycleOrigin};

pub struct Bridge {
    scheduler: SchedulerMode,
    core: Backend,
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
        let repository = Arc::new(SqliteRepository::new(base.join("engineroom.db")));
        let history: Arc<dyn Library> = repository.clone();
        let http = Arc::new(imports::ChessComHttp::new().map_err(|e| e.to_string())?);
        Self::with_data_ports(
            Arc::new(NativeEngineFactory::with_concurrency(
                engine,
                engine_slots(),
            )),
            match cache {
                CacheMode::Enabled => repository.clone(),
                CacheMode::Bypass => Arc::new(BypassCacheRepository::new(repository.clone())),
            },
            Some(history),
            Arc::new(move || (wake)()),
            http,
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
            Arc::new(imports::ChessComHttp::new().map_err(|e| e.to_string())?),
            resources,
            scheduler,
        )
    }

    fn with_data_ports(
        factory: Arc<dyn EngineFactory>,
        repository: Arc<dyn Repository>,
        history: Option<Arc<dyn Library>>,
        wake: Arc<dyn Fn() + Send + Sync>,
        http: Arc<dyn imports::Http>,
        resources: Option<Resources>,
        scheduler: SchedulerMode,
    ) -> Result<Self, String> {
        let mut config = BackendConfig::new(factory, repository, wake, http);
        config.scheduler = scheduler;
        config.resources = resources;
        config.history = history;
        Ok(Self {
            scheduler,
            core: Backend::new(config)?,
        })
    }

    /// Runs `future` on the backend runtime (used by tests to await port
    /// operations such as seeding storage).
    #[cfg(test)]
    pub fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
        self.core.block_on(future)
    }

    pub fn cancel_play(&self, request: u64) {
        self.core.cancel_play(request);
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
        self.core
            .spawn_play_move(request, move |factory, cancel| async move {
                crate::play::opponent_move(factory.as_ref(), &cancel, opponent, &position).await
            });
    }

    pub fn play_aid(&self, request: u64, positions: Vec<(usize, crate::play::AidPosition)>) {
        self.core
            .spawn_play_aid(request, move |factory, cancel| async move {
                crate::play::evaluate_aids(factory.as_ref(), &cancel, positions).await
            });
    }

    pub fn open(&self, id: &str, config: ReviewConfig) -> Result<(), String> {
        self.core.open(id, config)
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
        self.core.analyze(id, request_id, request, settings)
    }

    pub fn cancel_live(&self, id: String, request_id: u64) {
        self.core.cancel_live(id, request_id);
    }

    pub fn close(&self, id: String) {
        self.core.close(id);
    }

    pub fn search_chesscom(&self, request: imports::SearchRequest) -> Result<(), String> {
        self.core.search_chesscom(request)
    }

    pub fn cancel_chesscom(&self, id: String) {
        self.core.cancel_chesscom(id);
    }

    pub fn drain_imports(&self) -> Vec<imports::Event> {
        self.core.drain_imports()
    }

    pub fn list_games(
        &self,
        cursor: Option<engineroom_backend::db::games::GameCursor>,
    ) -> Result<(), String> {
        self.core.list_games(cursor)
    }

    pub fn storage_stats(&self) -> Result<(), String> {
        self.core.storage_stats()
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        self.core.clear_cache()
    }

    pub fn clear_history(&self) -> Result<(), String> {
        self.core.clear_history()
    }

    pub fn load_game(&self, id: i64, reanalyze: bool, request_id: u64) -> Result<(), String> {
        self.core.load_game(id, reanalyze, request_id)
    }

    pub fn delete_game(&self, id: i64) -> Result<(), String> {
        self.core.delete_game(id)
    }

    pub fn export_pgn(&self, pgn: String, review: engineroom_backend::review::types::ReviewResult) {
        let publisher = self.core.data_publisher();
        self.core.spawn_detached(async move {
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
            publisher.publish(DataEvent::PgnExport(result));
        });
    }

    pub fn start_probe(&self) {
        self.core.start_probe();
    }

    pub fn drain_data(&self) -> Vec<DataEvent> {
        self.core.drain_data()
    }

    pub fn read_file(&self, path: PathBuf) -> Result<(), String> {
        self.core.read_file(path)
    }

    pub fn drain_files(&self) -> Vec<Result<String, String>> {
        self.core.drain_files()
    }

    pub fn drain(&self) -> Vec<engineroom_backend::review::types::Envelope> {
        self.core.drain()
    }

    pub fn drain_lifecycle(&self) -> Vec<BridgeLifecycle> {
        self.core.drain_lifecycle()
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

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
#[path = "bridge/play_qa_tests.rs"]
mod play_qa_tests;
