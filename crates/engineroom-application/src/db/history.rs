//! Saved game and storage operations, independent of the review cache pipeline.
use super::mode::Mode;
use crate::review::{
    engine::Task,
    types::{Result, ReviewConfig},
};

/// Linha da lista da home: metadados sem o peso do pgn/review_json.
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    pub id: i64,
    pub white: String,
    pub black: String,
    pub result: String,
    pub plies: u32,
    pub engine_tier: String,
    pub mode: Mode,
    pub analysis_kind: String,
    pub depth: u32,
    pub multipv: u32,
    pub accuracy_white: f64,
    pub accuracy_black: f64,
    pub created_at: String,
}

/// What a card needs of one saved review, beyond its [`GameSummary`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GamePreview {
    pub id: i64,
    pub pgn: String,
    /// Moves worth training for White and for Black, or `None` when the saved
    /// review cannot be read.
    pub lessons: Option<[usize; 2]>,
}

/// Cursor composto para a ordem `(created_at DESC, id DESC)` do histórico.
#[derive(Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameCursor {
    pub created_at: String,
    pub id: i64,
}

/// Which saved games a listing returns; the default returns all of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameFilter {
    /// Words that must all appear in the players' names, in any order and
    /// without regard to case or accents.
    pub text: String,
    /// Exact result, such as `1-0`.
    pub result: Option<String>,
    /// Oldest creation time, as stored (`YYYY-MM-DD HH:MM:SS`, UTC).
    pub since: Option<String>,
}

/// Página leve do histórico, sem PGN ou revisão completa.
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamePage {
    pub games: Vec<GameSummary>,
    pub total: i64,
    pub next_cursor: Option<GameCursor>,
}

/// Totais de armazenamento. `db_bytes` é o tamanho do arquivo `engineroom.db`
/// em disco (0 quando calculado sobre um banco in-memory, em testes);
/// `cache_bytes` e `games_bytes` são a soma dos comprimentos das colunas de
/// texto de cada tabela — aproximam o quanto cada tabela "pesa" sem depender
/// de detalhes de paginação do SQLite.
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStats {
    pub cache_bytes: u64,
    pub games_bytes: u64,
    pub db_bytes: u64,
}

/// Read and mutate the saved games shown in the desktop history.
pub trait GameHistory: Send + Sync {
    /// One page of the games `filter` accepts, newest first, with their total.
    fn list_games(
        &self,
        limit: usize,
        cursor: Option<GameCursor>,
        filter: GameFilter,
    ) -> Task<'_, Result<GamePage>>;
    fn review_config(&self, id: i64) -> Task<'_, Result<Option<ReviewConfig>>>;
    /// Previews of the games in `ids` that still exist.
    fn game_previews(&self, ids: Vec<i64>) -> Task<'_, Result<Vec<GamePreview>>>;
    fn delete_game(&self, id: i64) -> Task<'_, Result<()>>;
    fn clear_games(&self) -> Task<'_, Result<()>>;
}

/// Maintenance operations are separate from engine cache lookups and writes.
pub trait StorageManagement: Send + Sync {
    fn storage_stats(&self) -> Task<'_, Result<StorageStats>>;
    fn clear_cache(&self) -> Task<'_, Result<()>>;
}

/// The desktop data worker serializes history and maintenance requests.
pub trait Library: GameHistory + StorageManagement {}
impl<T: GameHistory + StorageManagement> Library for T {}
