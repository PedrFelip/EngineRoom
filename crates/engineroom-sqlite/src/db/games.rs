//! Store de partidas revisadas: CRUD sobre a tabela `games`.

use crate::db::mode::Mode;
use engineroom_application::text_search::TextSearch;
use rusqlite::Connection;

/// Partida revisada a gravar (payload do frontend, sem id/created_at).
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGame {
    pub pgn: String,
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
    pub review_json: String,
}

pub use engineroom_application::db::history::{GameCursor, GameFilter, GamePage, GameSummary};

/// Partida completa, para reabertura instantânea da revisão.
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredGame {
    #[serde(flatten)]
    pub summary: GameSummary,
    pub pgn: String,
    pub review_json: String,
}

/// Vista sobre uma [`Connection`] para operações sobre o store de partidas.
pub struct Store<'a> {
    conn: &'a Connection,
}

const SUMMARY_COLS: &str =
    "id, white, black, result, plies, engine_tier, mode, analysis_kind, depth, multipv,
        accuracy_white, accuracy_black, created_at";

impl<'a> Store<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn save(&self, game: &NewGame) -> rusqlite::Result<i64> {
        self.conn.execute(
            "INSERT OR REPLACE INTO games
                (pgn, white, black, result, plies, engine_tier, mode, analysis_kind,
                 depth, multipv, accuracy_white, accuracy_black, review_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            (
                &game.pgn,
                &game.white,
                &game.black,
                &game.result,
                game.plies,
                &game.engine_tier,
                game.mode.as_str(),
                &game.analysis_kind,
                game.depth,
                game.multipv,
                game.accuracy_white,
                game.accuracy_black,
                &game.review_json,
            ),
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// One page of the games `filter` accepts and how many it accepts in all.
    pub fn list_page(
        &self,
        limit: usize,
        cursor: Option<&GameCursor>,
        filter: &GameFilter,
    ) -> rusqlite::Result<GamePage> {
        let limit = limit.clamp(1, 100);
        let mut search = TextSearch::new(&filter.text);
        if !search.is_empty() {
            return self.search_page(limit, cursor, filter, &mut search);
        }
        let total = self.conn.query_row(
            "SELECT COUNT(*) FROM games
                 WHERE (?1 IS NULL OR result = ?1) AND (?2 IS NULL OR created_at >= ?2)",
            (&filter.result, &filter.since),
            |row| row.get(0),
        )?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLS} FROM games
                 WHERE (?1 IS NULL OR created_at < ?1 OR (created_at = ?1 AND id < ?2))
                   AND (?4 IS NULL OR result = ?4) AND (?5 IS NULL OR created_at >= ?5)
                 ORDER BY created_at DESC, id DESC LIMIT ?3"
        ))?;
        let mut rows = stmt.query(rusqlite::params![
            cursor.map(|value| value.created_at.as_str()),
            cursor.map(|value| value.id),
            (limit + 1) as i64,
            filter.result,
            filter.since,
        ])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            out.push(summary_from_row(row)?);
        }
        Ok(page(out, limit, total))
    }

    /// SQLite folds neither accents nor non-ASCII case, so names are matched
    /// here: one pass over the light columns, then only the page's rows.
    fn search_page(
        &self,
        limit: usize,
        cursor: Option<&GameCursor>,
        filter: &GameFilter,
        search: &mut TextSearch,
    ) -> rusqlite::Result<GamePage> {
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at, white, black FROM games
                 WHERE (?1 IS NULL OR result = ?1) AND (?2 IS NULL OR created_at >= ?2)
                 ORDER BY created_at DESC, id DESC",
        )?;
        let mut rows = stmt.query((&filter.result, &filter.since))?;
        let mut total = 0;
        let mut ids: Vec<i64> = Vec::new();
        while let Some(row) = rows.next()? {
            if !search.matches(&[row.get_ref(2)?.as_str()?, row.get_ref(3)?.as_str()?]) {
                continue;
            }
            total += 1;
            let id: i64 = row.get(0)?;
            let created_at = row.get_ref(1)?.as_str()?;
            let after = cursor
                .is_none_or(|cursor| (created_at, id) < (cursor.created_at.as_str(), cursor.id));
            if after && ids.len() <= limit {
                ids.push(id);
            }
        }
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {SUMMARY_COLS} FROM games WHERE id = ?1"))?;
        let games = ids
            .into_iter()
            .map(|id| stmt.query_row((id,), summary_from_row))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(page(games, limit, total))
    }

    pub fn get(&self, id: i64) -> rusqlite::Result<Option<StoredGame>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SUMMARY_COLS}, pgn, review_json FROM games WHERE id = ?1"
        ))?;
        let mut rows = stmt.query((id,))?;
        match rows.next()? {
            Some(row) => Ok(Some(stored_from_row(row)?)),
            None => Ok(None),
        }
    }

    pub fn remove(&self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM games WHERE id = ?1", (id,))?;
        Ok(())
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM games", [])?;
        Ok(())
    }
}

/// Builds a page from up to `limit + 1` games; the extra one says more follow.
fn page(mut games: Vec<GameSummary>, limit: usize, total: i64) -> GamePage {
    let has_more = games.len() > limit;
    games.truncate(limit);
    let next_cursor = games.last().filter(|_| has_more).map(|game| GameCursor {
        created_at: game.created_at.clone(),
        id: game.id,
    });
    GamePage {
        games,
        total,
        next_cursor,
    }
}

/// Mapeia as colunas (ordem de `SUMMARY_COLS`) para [`GameSummary`].
fn summary_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<GameSummary> {
    Ok(GameSummary {
        id: row.get(0)?,
        white: row.get(1)?,
        black: row.get(2)?,
        result: row.get(3)?,
        plies: row.get(4)?,
        engine_tier: row.get(5)?,
        mode: row.get::<_, crate::db::mode::SqlMode>(6)?.0,
        analysis_kind: row.get(7)?,
        depth: row.get(8)?,
        multipv: row.get(9)?,
        accuracy_white: row.get(10)?,
        accuracy_black: row.get(11)?,
        created_at: row.get(12)?,
    })
}

fn stored_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredGame> {
    Ok(StoredGame {
        summary: summary_from_row(row)?,
        pgn: row.get(13)?,
        review_json: row.get(14)?,
    })
}

#[cfg(test)]
mod tests;
