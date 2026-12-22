mod packed_move;
use crate::db::mode::Mode;
pub use packed_move::PackedMove;
use serde::{Deserialize, Serialize};

/// Default movetime budget, in milliseconds, for manual time reviews that do not
/// specify one. Shared by the analysis pipeline and persistence so the budget
/// used for a review matches the one recorded for its saved game.
pub const DEFAULT_MOVETIME_MS: u32 = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewErrorCode {
    Cancelled,
    Cache,
    Persistence,
    Session,
    SessionClosed,
    SessionExists,
    InvalidPayload,
    InvalidPgn,
    EngineSpawn,
    EngineExited,
    EngineCommand,
    EngineTimeout,
    EngineProtocol,
    MissingEvaluation,
}

#[derive(Debug, Clone)]
pub struct ReviewError {
    pub code: ReviewErrorCode,
    pub operation: String,
    pub message: String,
    source: Option<std::sync::Arc<dyn std::error::Error + Send + Sync>>,
}
/// Stable error contract at the UI boundary; technical causes stay in Rust.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewErrorPayload {
    pub code: ReviewErrorCode,
    pub operation: String,
    pub message: String,
}
impl From<&ReviewError> for ReviewErrorPayload {
    fn from(error: &ReviewError) -> Self {
        Self {
            code: error.code,
            operation: error.operation.clone(),
            message: error.message.clone(),
        }
    }
}
impl From<ReviewError> for ReviewErrorPayload {
    fn from(error: ReviewError) -> Self {
        Self {
            code: error.code,
            operation: error.operation,
            message: error.message,
        }
    }
}
fn serialize_error<S: serde::Serializer>(
    error: &ReviewError,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    ReviewErrorPayload::from(error).serialize(serializer)
}
pub type IpcResult<T> = std::result::Result<T, ReviewErrorPayload>;

impl ReviewError {
    pub fn new(code: ReviewErrorCode, operation: &str, message: impl ToString) -> Self {
        Self {
            code,
            operation: operation.into(),
            message: message.to_string(),
            source: None,
        }
    }
    pub fn with_source(
        code: ReviewErrorCode,
        operation: &str,
        source: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        let mut error = Self::new(code, operation, &source);
        error.source = Some(std::sync::Arc::new(source));
        error
    }
    pub fn cancelled() -> Self {
        Self::new(ReviewErrorCode::Cancelled, "session", "Análise cancelada.")
    }
}
impl std::fmt::Display for ReviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.operation, self.message)
    }
}
impl std::error::Error for ReviewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source.as_deref().map(|source| source as _)
    }
}
pub type Result<T> = std::result::Result<T, ReviewError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Opening,
    Middlegame,
    Endgame,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Classification {
    Livro,
    Melhor,
    Excelente,
    Bom,
    Imprecisao,
    // Older reviews stored missed opportunities as a separate classification.
    #[serde(alias = "miss")]
    Erro,
    Blunder,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawLine {
    /// Last completed depth changed the PV root or win chance by at least 2pp.
    #[serde(default)]
    pub unstable: bool,
    pub multipv: u32,
    pub cp: i32,
    pub pv: Vec<PackedMove>,
    #[serde(default)]
    pub san: Option<String>,
    #[serde(default)]
    pub depth: Option<u32>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawPosition {
    pub fen: String,
    pub cp: i32,
    pub depth: u32,
    pub pv: Vec<PackedMove>,
    pub lines: Vec<RawLine>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", remote = "Self")]
pub struct PlayedMove {
    pub ply: usize,
    pub color: String,
    pub san: String,
    pub uci: PackedMove,
    pub fen_before: String,
}
impl Serialize for PlayedMove {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        Self::serialize(self, serializer)
    }
}
impl<'de> Deserialize<'de> for PlayedMove {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        use shakmaty::Position;
        let mut played = Self::deserialize(deserializer)?;
        // The wire contains only UCI. Reconstruct board-dependent bits once.
        let mut position = super::core::position(&played.fen_before)
            .map_err(|e| serde::de::Error::custom(e.message))?;
        let m = played
            .uci
            .uci()
            .to_move(&position)
            .map_err(serde::de::Error::custom)?;
        position.play_unchecked(m);
        played.uci = PackedMove::played(m, position.is_check());
        Ok(played)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Eco {
    pub code: String,
    pub name: String,
}
/// Evidence for a move judgment, indexed by ply in the same review's positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionEvidence {
    /// Evaluation used to judge the position before the move.
    pub before_ply: usize,
    /// Whether the before evaluation identifies a legal recommended move.
    pub best_move_available: bool,
    /// Evaluation of the position reached by playing the move.
    pub played_move_value_ply: usize,
}

/// Screening snapshot and remaining work for a critical move decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CriticalVerification {
    pub screening_classification: Classification,
    /// Screening scores in each position's side-to-move perspective.
    pub screening_before_cp: i32,
    pub screening_after_cp: i32,
    pub reasons: Vec<super::adaptive::Reason>,
    /// Positions for which the verification budget was not covered.
    pub pending_plies: Vec<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveAnalysis {
    #[serde(flatten)]
    pub played: PlayedMove,
    pub classification: Classification,
    /// Absent on reviews saved before decision evidence was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_evidence: Option<DecisionEvidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical_verification: Option<CriticalVerification>,
    pub win_pct_before: f64,
    pub win_pct_after: f64,
    pub win_pct_loss: f64,
    pub cp_loss: f64,
    pub best_uci: Option<String>,
    pub is_book: bool,
    pub eco: Option<Eco>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PvLine {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
    pub multipv: u32,
    pub san: Option<String>,
    pub cp: i32,
    pub win_pct: f64,
    pub pv: Vec<PackedMove>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Search {
    pub purpose: String,
    pub movetime_ms: u32,
    pub multipv: u32,
}
/// Origin of the evaluation selected for a reviewed position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EvidenceOrigin {
    Engine,
    Cache,
    Terminal,
}

/// Scope of the position sent to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EvidenceScope {
    /// All legal roots, with the known PGN prefix supplied to the engine.
    Mainline,
    /// All legal roots, with only the current position supplied to the engine.
    FenOnly,
}

/// Historical search units. Nodes are readable but not a supported engine command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvidenceMode {
    Depth,
    Time,
    Nodes,
}

impl From<crate::db::mode::Mode> for EvidenceMode {
    fn from(mode: crate::db::mode::Mode) -> Self {
        use crate::db::mode::Mode;
        match mode {
            Mode::Depth => Self::Depth,
            Mode::Time => Self::Time,
        }
    }
}

/// Requested search parameters, independent of the returned depth and lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceBudget {
    pub mode: EvidenceMode,
    pub value: u32,
    pub multipv: u32,
}

/// Successful end condition of a recorded evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EvidenceCompletion {
    BestMove,
    Terminal,
}

/// Context and coverage of the evaluation backing a reviewed position.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionEvidence {
    /// Ply through which the stored review's PGN prefix was supplied, if any.
    pub history_ply: Option<usize>,
    pub scope: EvidenceScope,
    pub origin: EvidenceOrigin,
    pub completion: EvidenceCompletion,
    /// Engine identity reported by UCI, when available.
    pub engine: Option<String>,
    /// Fingerprint of the engine executable used for cache compatibility.
    pub engine_build: Option<String>,
    /// Requested budget for the search, distinct from observed coverage.
    pub requested: Option<EvidenceBudget>,
    /// Lowest observed depth among the recorded principal variations.
    pub reached_depth: u32,
    /// Number of recorded principal variations.
    pub observed_lines: usize,
}

impl PositionEvidence {
    /// Describes the completed evaluation using the coverage actually returned.
    pub fn from_raw(
        raw: &RawPosition,
        history_ply: Option<usize>,
        origin: EvidenceOrigin,
        engine: Option<String>,
        requested: Option<EvidenceBudget>,
    ) -> Self {
        let limit = requested.map_or(raw.lines.len(), |budget| budget.multipv as usize);
        let (observed_lines, reached_depth) = super::core::observed_coverage(raw, limit)
            .map_or((0, 0), |(lines, depth, _)| (lines, depth));
        Self {
            history_ply,
            scope: if history_ply.is_some() {
                EvidenceScope::Mainline
            } else {
                EvidenceScope::FenOnly
            },
            origin,
            completion: if origin == EvidenceOrigin::Terminal {
                EvidenceCompletion::Terminal
            } else {
                EvidenceCompletion::BestMove
            },
            engine,
            engine_build: None,
            requested,
            reached_depth,
            observed_lines,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PositionAnalysis {
    pub ply: usize,
    pub fen: String,
    pub phase: Phase,
    pub depth: u32,
    pub cp: i32,
    pub win_pct: f64,
    pub pv: Vec<PackedMove>,
    pub lines: Vec<PvLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<Search>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triage_lines: Option<Vec<PvLine>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<PositionEvidence>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Accuracy {
    pub white: f64,
    pub black: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhaseAccuracy {
    pub opening: Accuracy,
    pub middlegame: Accuracy,
    pub endgame: Accuracy,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewResult {
    pub positions: Vec<PositionAnalysis>,
    pub moves: Vec<MoveAnalysis>,
    pub accuracy_model: String,
    pub accuracy: Accuracy,
    pub accuracy_by_phase: PhaseAccuracy,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineTier {
    pub id: String,
    pub depth: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub hint: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PgnMeta {
    pub white: String,
    pub black: String,
    pub white_elo: Option<String>,
    pub black_elo: Option<String>,
    pub result: String,
    pub event: Option<String>,
    pub plies: usize,
}
/// Side of a game the user chose to learn from.
///
/// Kept separate from the PGN tags: a side is a spectator/training choice, not
/// PGN metadata, and an empty focus never presumes the user's identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FocusSide {
    #[default]
    White,
    Black,
}
impl FocusSide {
    /// Side-to-move letter used by the training selector and Luau scripts.
    #[must_use]
    pub fn uci_letter(self) -> &'static str {
        match self {
            Self::White => "w",
            Self::Black => "b",
        }
    }
    /// The opposite side, used when a filter has no eligible mistakes.
    #[must_use]
    pub fn opposite(self) -> Self {
        match self {
            Self::White => Self::Black,
            Self::Black => Self::White,
        }
    }
}

/// How the user's identity for a game was established, if at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FocusIdentity {
    /// Generic PGN: never presume who the user is.
    #[default]
    Unknown,
    /// A verified Chess.com search matched exactly one PGN player.
    Inferred,
    /// The user explicitly chose the player whose moves to train.
    Explicit,
}

/// Per-game learning focus shared by the critical list and the training flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LearningFocus {
    pub side: FocusSide,
    pub identity: FocusIdentity,
    /// Set only by an explicit user choice; board flips must not override it.
    #[serde(default)]
    pub explicit: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AnalysisKind {
    #[default]
    #[serde(rename = "manual")]
    Manual,
    #[serde(rename = "auto-fast")]
    Fast,
    #[serde(rename = "auto-deep")]
    Deep,
}
impl AnalysisKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Fast => "auto-fast",
            Self::Deep => "auto-deep",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewConfig {
    pub pgn: String,
    pub meta: PgnMeta,
    pub engine: EngineTier,
    pub mode: Mode,
    #[serde(default)]
    pub analysis_kind: AnalysisKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movetime_ms: Option<u32>,
    pub lines: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_result: Option<ReviewResult>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveRequest {
    pub fen: String,
    #[serde(default)]
    pub variation_node_id: Option<String>,
    #[serde(default)]
    pub source_fen: Option<String>,
    #[serde(default)]
    pub source_analysis: Option<PositionAnalysis>,
    /// Restricts the search to these UCI moves (`go ... searchmoves`), each
    /// scored on its own MultiPV line in one search of `fen`. Used to grade a
    /// training attempt against the best and played moves at the same depth;
    /// such a restricted search is never cached or classified.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search_moves: Vec<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSettings {
    pub search_seconds: u32,
    pub lines: u32,
    pub threads_auto: bool,
    pub threads: u32,
    pub memory_mb: u32,
    pub move_feedback_enabled: bool,
    #[serde(default)]
    pub fast_pass: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub stage: String,
    pub completed: usize,
    pub total: usize,
    pub current_ply: usize,
    pub phase: Option<Phase>,
    pub cached_positions: usize,
    pub engine_positions: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_budget_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update: Option<WinPctUpdate>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WinPctUpdate {
    pub index: usize,
    pub win_pct: f64,
}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    Progress {
        progress: Progress,
    },
    Completed {
        result: ReviewResult,
    },
    LiveStarted {
        fen: String,
    },
    LiveCompleted {
        fen: String,
        analysis: PositionAnalysis,
    },
    Classification {
        #[serde(rename = "nodeId")]
        node_id: String,
        classification: Classification,
    },
    Error {
        #[serde(serialize_with = "serialize_error")]
        error: ReviewError,
        #[serde(skip_serializing_if = "Option::is_none")]
        fen: Option<String>,
    },
    Warning {
        #[serde(serialize_with = "serialize_error")]
        error: ReviewError,
    },
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    pub session_id: String,
    pub sequence: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<u64>,
    #[serde(flatten)]
    pub event: Event,
}

#[test]
fn legacy_miss_reads_as_erro_and_writes_the_canonical_name() {
    let class: Classification = serde_json::from_str(r#""miss""#).unwrap();
    assert_eq!(class, Classification::Erro);
    assert_eq!(serde_json::to_string(&class).unwrap(), r#""erro""#);
    assert!(serde_json::from_str::<Classification>(r#""unknown""#).is_err());
}

#[test]
fn nodes_roundtrips_only_as_historical_evidence() {
    let json = r#"{"mode":"nodes","value":150000,"multipv":3}"#;
    let budget: EvidenceBudget = serde_json::from_str(json).unwrap();
    assert_eq!(serde_json::to_string(&budget).unwrap(), json);
    assert!(serde_json::from_str::<crate::db::mode::Mode>(r#""nodes""#).is_err());
}

#[cfg(test)]
mod error_tests {
    use super::*;

    #[test]
    fn error_codes_preserve_ipc_strings() {
        use ReviewErrorCode::*;
        let cases = [
            (Cancelled, "cancelled"),
            (Cache, "cache"),
            (Persistence, "persistence"),
            (Session, "session"),
            (SessionClosed, "sessionClosed"),
            (SessionExists, "sessionExists"),
            (InvalidPayload, "invalidPayload"),
            (InvalidPgn, "invalidPgn"),
            (EngineSpawn, "engineSpawn"),
            (EngineExited, "engineExited"),
            (EngineCommand, "engineCommand"),
            (EngineTimeout, "engineTimeout"),
            (EngineProtocol, "engineProtocol"),
            (MissingEvaluation, "missingEvaluation"),
        ];
        for (code, wire_code) in cases {
            let payload = serde_json::json!({
                "code": wire_code,
                "operation": "test",
                "message": "failure",
            });
            let error = ReviewError::new(code, "test", "failure");
            assert_eq!(
                serde_json::to_value(ReviewErrorPayload::from(&error)).unwrap(),
                payload
            );
            let decoded: ReviewErrorPayload = serde_json::from_value(payload).unwrap();
            assert_eq!(decoded.code, code);
        }
    }

    #[test]
    fn event_payload_excludes_internal_cause() {
        let error = ReviewError::with_source(
            ReviewErrorCode::Cache,
            "cache.lookup",
            std::io::Error::other("database failure"),
        );
        assert!(
            std::error::Error::source(&error)
                .unwrap()
                .is::<std::io::Error>()
        );
        let expected = serde_json::json!({
            "code": "cache", "operation": "cache.lookup", "message": error.message,
        });
        for event in [
            Event::Error {
                error: error.clone(),
                fen: None,
            },
            Event::Warning { error },
        ] {
            let payload = serde_json::to_value(Envelope {
                session_id: "test".into(),
                sequence: 1,
                request_id: None,
                event,
            })
            .unwrap();
            assert_eq!(payload["error"], expected);
        }
    }

    #[test]
    fn unknown_error_codes_are_rejected() {
        assert!(
            serde_json::from_value::<ReviewErrorPayload>(serde_json::json!({
                "code": "engineTimout",
                "operation": "test",
                "message": "failure",
            }))
            .is_err()
        );
    }
}
