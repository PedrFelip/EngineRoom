//! Estatísticas de armazenamento usadas pelas tabelas do app, expostas ao
//! frontend para o painel de "Armazenamento" nas Configurações.

use rusqlite::Connection;

pub use engineroom_application::db::history::StorageStats;

/// Vista sobre uma [`Connection`] para cálculo de estatísticas de armazenamento.
pub struct Stats<'a> {
    conn: &'a Connection,
}

impl<'a> Stats<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    /// Soma os bytes das colunas de texto de cada tabela. `OCTET_LENGTH` usa só
    /// o cabeçalho da linha, sem ler os JSONs das revisões. Não preenche
    /// `db_bytes` (resolvido pelo comando a partir do arquivo em disco).
    pub fn compute(&self) -> rusqlite::Result<StorageStats> {
        let cache_bytes: u64 = self.conn.query_row(
            "SELECT
                (SELECT COALESCE(SUM(OCTET_LENGTH(fen) + OCTET_LENGTH(source_mode) + OCTET_LENGTH(lines_json)), 0)
                    FROM position_cache)
              + (SELECT COALESCE(SUM(OCTET_LENGTH(context_key) + OCTET_LENGTH(source_mode)
                    + OCTET_LENGTH(lines_json) + OCTET_LENGTH(payload_json)), 0) FROM evidence_cache)",
            [],
            |row| row.get(0),
        )?;
        let games_bytes: u64 = self.conn.query_row(
            "SELECT COALESCE(
                    SUM(OCTET_LENGTH(pgn) + OCTET_LENGTH(white) + OCTET_LENGTH(black) + OCTET_LENGTH(result)
                        + OCTET_LENGTH(engine_tier) + OCTET_LENGTH(mode) + OCTET_LENGTH(review_json)),
                    0
                 )
                 FROM games",
            [],
            |row| row.get(0),
        )?;
        Ok(StorageStats {
            cache_bytes,
            games_bytes,
            db_bytes: 0,
        })
    }
}

/// Bytes on disk for the database, including commits not yet checkpointed
/// from `<db>-wal` into the main file. Missing files count as zero.
pub fn file_bytes(path: &std::path::Path) -> u64 {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    [path.as_os_str(), wal.as_os_str()]
        .into_iter()
        .filter_map(|file| std::fs::metadata(file).ok())
        .map(|meta| meta.len())
        .sum()
}

#[cfg(test)]
mod tests;
