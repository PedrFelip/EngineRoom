//! Typed host API of the backend runtime: commands, queries, events and
//! structured errors.
//!
//! Hosts talk to the runtime through a [`BackendHandle`](super::BackendHandle)
//! only: [`Command`]s change state or start work, [`Query`]s read data, and
//! every outcome comes back as a [`BackendEvent`] from a single drain.
//! Failures stay structured ([`BackendError`], [`ReviewError`],
//! [`ImportError`](crate::imports::ImportError)) until the host presents
//! them; `Display` renders the user-facing Portuguese message.
use crate::{
    export::{ExportError, ExportPolicy, luau::Annotated},
    imports,
    review::types::{Envelope, LiveRequest, LiveSettings, ReviewConfig, ReviewError, ReviewResult},
};
use engineroom_application::db::history::{GameCursor, GamePage, StorageStats};
use std::path::PathBuf;

/// Work the host asks the backend to do. Each command is accepted or
/// rejected synchronously; its outcome arrives later as a [`BackendEvent`].
#[derive(Debug)]
pub enum Command {
    /// Registers a new generation for `id` and opens its review session.
    ///
    /// Acknowledged by [`Lifecycle::Opened`] or a [`Lifecycle::Error`] with
    /// [`LifecycleOrigin::Open`]. An open superseded by a [`Command::CloseReview`]
    /// before it started is skipped; that close's [`Lifecycle::Closed`] is
    /// then its only acknowledgement.
    OpenReview { id: String, config: ReviewConfig },
    /// Requests live analysis; a later `request_id` supersedes earlier ones.
    AnalyzePosition {
        id: String,
        request_id: u64,
        request: LiveRequest,
        settings: LiveSettings,
    },
    /// Cancels live work up to `request_id` without closing the session.
    ///
    /// Request IDs are expected to grow per session: a cancellation drops a
    /// pending analysis it covers, and stale cancellations are not merged.
    CancelLive { id: String, request_id: u64 },
    /// Unregisters `id` (filtering its stale events, including any not yet
    /// drained) and closes its session; acknowledged by [`Lifecycle::Closed`].
    /// Repeated closes still pending are acknowledged once.
    CloseReview { id: String },
    /// Starts a Chess.com search, replacing the owner's previous search.
    SearchChessCom(imports::SearchRequest),
    /// Cancels a Chess.com search by request ID.
    CancelChessCom { request_id: String },
    /// Reads a text file (PGN import) on the isolated file queue.
    ReadFile(PathBuf),
    /// Deletes one saved game.
    DeleteGame(i64),
    /// Clears the position cache.
    ClearCache,
    /// Clears every saved game.
    ClearHistory,
    /// Starts the engine probe unless one is already running.
    StartProbe,
    /// Plays from the initial board with the full move history. Moves and aids
    /// share one request ID space. Duplicate in-flight IDs are ignored.
    PlayMove {
        request: u64,
        opponent: crate::play::Opponent,
        moves: Vec<shakmaty::Move>,
    },
    /// Scores the requested plies from White's perspective.
    PlayAid {
        request: u64,
        positions: Vec<(usize, crate::play::AidPosition)>,
    },
    /// Cancels the play job registered under this request ID.
    CancelPlay(u64),
    /// Generates the annotated PGN of `review` and writes it to `path` on
    /// the isolated export queue; acknowledged by
    /// [`DataEvent::PgnExport`] with this `request_id`, which must be unique
    /// per export: each request gets exactly one outcome, provided any
    /// [`Command::CancelExport`] follows its export and arrives within the
    /// last 64 exports.
    ExportPgn {
        request_id: u64,
        path: PathBuf,
        pgn: String,
        review: Box<ReviewResult>,
        /// Annotation policy; Luau policies run sandboxed on the export queue.
        policy: ExportPolicy,
    },
    /// Runs a Luau annotation policy in memory for a preview, on the export
    /// queue and never writing a file; answered by
    /// [`DataEvent::AnnotationPreview`]. A preview still queued when a newer
    /// one arrives is superseded and gets no answer, so hosts keep only the
    /// latest `request_id`. The standard policy has no preview.
    PreviewAnnotations {
        request_id: u64,
        pgn: String,
        review: Box<ReviewResult>,
        policy: ExportPolicy,
    },
    /// Reads a user `.luau` policy (at most
    /// [`MAX_SCRIPT_BYTES`](crate::export::luau::MAX_SCRIPT_BYTES)) on the
    /// export queue; answered by [`DataEvent::LuauScript`].
    LoadLuauScript { request_id: u64, path: PathBuf },
    /// Cancels the export registered under this request ID: a queued export
    /// is discarded (and acknowledged as [`BackendError::Cancelled`])
    /// without writing its file, and a running one is stopped before its
    /// atomic rename and acknowledged the same way. The rename is the
    /// commit point: a cancellation that arrives during it is too late, and
    /// the export reports its written path.
    CancelExport { request_id: u64 },
}

/// Reads answered asynchronously through [`BackendEvent::Data`].
#[derive(Debug)]
pub enum Query {
    /// One saved-games page; `cursor: None` lists from the start.
    ListGames { cursor: Option<GameCursor> },
    /// The saved configuration of one game. `request_id` is echoed back so
    /// the host can reject a superseded load.
    LoadGame {
        id: i64,
        reanalyze: bool,
        request_id: u64,
    },
    /// Current cache/history sizes.
    StorageStats,
}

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

/// Results of queries, history mutations, play jobs, probes and host jobs.
#[derive(Debug)]
pub enum DataEvent {
    PlayAid(u64, Result<Vec<(usize, i32)>, BackendError>),
    PlayMove(u64, Result<String, BackendError>),
    /// A [`Query::ListGames`] page; `true` when it continues a cursor.
    Games(Result<GamePage, BackendError>, bool),
    Deleted(i64, Result<(), BackendError>),
    Probe(Result<Option<String>, BackendError>),
    /// Outcome of [`Command::ExportPgn`]: the written path on success.
    PgnExport {
        request_id: u64,
        result: Result<PathBuf, BackendError>,
    },
    /// Outcome of [`Command::LoadLuauScript`]: the script source.
    LuauScript {
        request_id: u64,
        result: Result<String, BackendError>,
    },
    /// Outcome of [`Command::PreviewAnnotations`].
    AnnotationPreview {
        request_id: u64,
        result: Result<Box<Annotated>, BackendError>,
    },
    Storage(Result<StorageStats, BackendError>),
    /// Outcome of a clear; `true` for history, `false` for the cache.
    Cleared(Result<(), BackendError>, bool),
    /// A [`Query::LoadGame`] result with its `reanalyze` flag and request ID.
    Game(Result<Option<Box<ReviewConfig>>, BackendError>, bool, u64),
}

/// Everything the backend reports to its host, from one drain.
#[derive(Debug)]
pub enum BackendEvent {
    /// Chess.com search outcome, tagged with its request ID.
    Import(imports::Event),
    /// Query, history, play, probe and host-job results.
    Data(DataEvent),
    /// A finished [`Command::ReadFile`], in queue order.
    File(Result<String, BackendError>),
    /// Session open/close acknowledgements and typed failures.
    Lifecycle(Lifecycle),
    /// Ordered analysis stream of a currently registered session.
    Review(Envelope),
}

/// Bounded intake queues, named in [`BackendError::Busy`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queue {
    Sessions,
    Imports,
    History,
    Files,
    Exports,
}

impl Queue {
    fn label(self) -> &'static str {
        match self {
            Self::Sessions => "Fila de sessões",
            Self::Imports => "Fila de importação",
            Self::History => "Fila do histórico",
            Self::Files => "Fila de arquivos",
            Self::Exports => "Fila de exportação",
        }
    }
}

/// Kind of a tracked background task, named in [`BackendError::TaskFailed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    /// A play opponent-move job.
    Play,
    /// A play training-aid job.
    Aid,
    /// The engine diagnostic probe.
    Probe,
    /// A PGN export.
    Export,
}

impl TaskKind {
    fn label(self) -> &'static str {
        match self {
            Self::Play => "de partida",
            Self::Aid => "de auxílio",
            Self::Probe => "de diagnóstico do motor",
            Self::Export => "de exportação",
        }
    }
}

/// Optional ports that a host may leave unconfigured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    History,
    Storage,
}

/// Structured backend failure, kept typed until presentation.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum BackendError {
    /// Shutdown began; no new work is accepted.
    Closed,
    /// A bounded intake queue is full; the request was not queued and can
    /// be retried. The UI thread is never blocked waiting for space.
    Busy(Queue),
    /// The host did not configure this port.
    Unavailable(Service),
    /// A review session with this identifier is already registered.
    SessionExists,
    /// Review, engine or history failure with its code and context.
    Review(ReviewError),
    /// The file could not be read.
    File(String),
    /// A PGN export failed while generating or writing the file.
    Export(ExportError),
    /// The operation was cancelled before producing a result.
    Cancelled,
    /// A tracked background task panicked instead of publishing a result.
    TaskFailed(TaskKind),
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => f.write_str(super::CLOSED),
            Self::Busy(queue) => write!(f, "{} ocupada; tente novamente.", queue.label()),
            Self::Unavailable(Service::History) => f.write_str("Histórico indisponível"),
            Self::Unavailable(Service::Storage) => f.write_str("Armazenamento indisponível"),
            Self::SessionExists => f.write_str("Uma sessão com este identificador já está aberta."),
            Self::Review(error) => error.fmt(f),
            Self::File(message) => f.write_str(message),
            Self::Export(error) => error.fmt(f),
            Self::Cancelled => f.write_str("Operação cancelada."),
            Self::TaskFailed(kind) => {
                write!(f, "A tarefa {} falhou inesperadamente.", kind.label())
            }
        }
    }
}

impl std::error::Error for BackendError {}

impl From<ReviewError> for BackendError {
    fn from(error: ReviewError) -> Self {
        Self::Review(error)
    }
}
