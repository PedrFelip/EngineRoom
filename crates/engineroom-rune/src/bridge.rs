//! Rune adapter over the backend runtime (`engineroom_backend::runtime`).
//!
//! The Tokio runtime, session/import/history/file actors, play and probe
//! tasks, generation registry, cancellation and ordered shutdown now live
//! in `engineroom-backend`. This module keeps only Rune/desktop concerns:
//! converting the Rune [`rune::Waker`], resolving the engine/database
//! paths and CLI/environment modes, delegating host composition, the
//! PGN export file dialog, and adapting play jobs (which use Rune's
//! match types) to the typed backend job interface. The rest of the crate
//! talks to the backend through the typed [`Command`]/[`Query`]/
//! [`BackendEvent`] API re-exported here, never through infrastructure
//! types; errors stay [`BackendError`] until the UI presents them.
use engineroom_backend::{
    host::{
        self,
        options::{parse_cache_mode, parse_scheduler_mode},
        resources,
    },
    review::{repository::CacheMode, session::SchedulerMode},
    runtime::Backend,
};
#[cfg(test)]
use engineroom_backend::{
    imports,
    review::{
        engine::EngineFactory,
        native_engine::NativeEngineFactory,
        repository::{BypassCacheRepository, Repository, SqliteRepository},
        session::Resources,
    },
    runtime::{Config as BackendConfig, Library},
};
use std::{path::PathBuf, sync::Arc};
// Test modules in `bridge/` historically imported these through `super::*`.
#[cfg(test)]
use engineroom_backend::review::types::{LiveRequest, LiveSettings, ReviewConfig, ReviewError};
#[cfg(test)]
use std::sync::{atomic::Ordering, mpsc};

pub use engineroom_backend::runtime::{
    BackendError, BackendEvent, Command, DataEvent, Lifecycle as BridgeLifecycle, LifecycleOrigin,
    Query,
};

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
        let base = crate::desktop_paths::data_dir()
            .map_err(|e| format!("Diretório de dados indisponível: {e}"))?;
        std::fs::create_dir_all(&base)
            .map_err(|e| format!("Não foi possível criar {}: {e}", base.display()))?;
        crate::desktop_paths::migrate_databases(&base)
            .map_err(|e| format!("Não foi possível importar os dados anteriores: {e}"))?;
        let core = host::compose(
            host::HostOptions {
                data_dir: base,
                engine: engine_path(),
                scheduler,
                cache,
                engine_slots: resources::engine_slots(),
            },
            Arc::new(move || (wake)()),
        )
        .map_err(|e| e.to_string())?;
        Ok(Self { scheduler, core })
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

    #[cfg(test)]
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

    /// Submits a command; live analysis settings are clamped to this
    /// machine's engine slots before they reach the backend.
    ///
    /// # Errors
    /// Returns the backend's structured rejection (busy queue, duplicate
    /// session, shutdown).
    pub fn send(&self, command: Command) -> Result<(), BackendError> {
        self.core.send(match command {
            Command::AnalyzePosition {
                id,
                request_id,
                request,
                settings,
            } => Command::AnalyzePosition {
                id,
                request_id,
                request,
                settings: resources::clamp_live_settings(settings, resources::engine_slots()),
            },
            command => command,
        })
    }

    /// Submits a read whose result arrives as [`DataEvent`].
    ///
    /// # Errors
    /// Returns the backend's structured rejection.
    pub fn query(&self, query: Query) -> Result<(), BackendError> {
        self.core.query(query)
    }

    /// Drains every pending backend event in processing order.
    pub fn drain(&self) -> Vec<BackendEvent> {
        self.core.drain()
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
                    let annotated = engineroom_backend::export::annotated_pgn(&pgn, &review)
                        .map_err(|error| error.to_string())?;
                    engineroom_backend::export::save_pgn(&path, &annotated)
                        .map_err(|error| error.to_string())?;
                    Ok(Some(()))
                })
                .await
                .map_err(|error| error.to_string())?
            }
            .await;
            publisher.publish(DataEvent::PgnExport(result.map_err(BackendError::Job)));
        });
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
