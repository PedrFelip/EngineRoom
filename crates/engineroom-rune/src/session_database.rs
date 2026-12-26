//! Transactional row storage for workspace checkpoints.
use super::{
    Delta, Document, MAX_BYTES, Restored, SavedPlay, SavedReview, SavedSession, SessionKey,
    VERSION, map_sessions, read,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

// SQLite's rollback journal makes the manifest and record mutations visible
// together. EXTRA also syncs the journal directory after unlink on Unix.
const SCHEMA: &str = "
    CREATE TABLE checkpoint (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        generation INTEGER NOT NULL,
        bytes INTEGER NOT NULL,
        sessions INTEGER NOT NULL
    );
    INSERT INTO checkpoint VALUES (1, 0, 0, 0);
    CREATE TABLE records (
        kind INTEGER NOT NULL,
        key TEXT NOT NULL,
        payload BLOB NOT NULL,
        UNIQUE(kind, key)
    );
    CREATE TRIGGER records_insert AFTER INSERT ON records BEGIN
        UPDATE checkpoint SET bytes = bytes + length(new.payload),
            sessions = sessions + (new.kind >= 3);
    END;
    CREATE TRIGGER records_update AFTER UPDATE ON records BEGIN
        UPDATE checkpoint SET bytes = bytes + length(new.payload) - length(old.payload);
    END;
    CREATE TRIGGER records_delete AFTER DELETE ON records BEGIN
        UPDATE checkpoint SET bytes = bytes - length(old.payload),
            sessions = sessions - (old.kind >= 3);
    END;
    PRAGMA user_version = 1;
";

pub(super) struct Database {
    path: PathBuf,
    connection: Option<rusqlite::Connection>,
    pub(super) generation: i64,
}

impl Database {
    pub(super) fn new(path: PathBuf) -> Self {
        Self {
            path,
            connection: None,
            generation: 0,
        }
    }

    pub(super) fn load(
        path: &Path,
        legacy: &Path,
    ) -> Result<(Self, Option<Box<Restored>>, Delta), String> {
        let mut db = Self::new(path.to_owned());
        let snapshot = db
            .load_snapshot()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if let Some(doc) = snapshot {
            let restored = doc
                .hydrate()
                .map_err(|error| format!("{}: {error}", path.display()))?;
            return Ok((db, Some(Box::new(restored)), Delta::default()));
        }
        // Only a legacy import still has records to write.
        let (restored, seed) = read(legacy)
            .map_err(|error| format!("{}: {error}", legacy.display()))?
            .unzip();
        Ok((db, restored, seed.unwrap_or_default()))
    }

    fn load_snapshot(&mut self) -> Result<Option<Document>, String> {
        if !self.path.try_exists().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        let tx = self.connect()?.unchecked_transaction().map_err(sql_error)?;
        if schema_version(&tx)? == 0 {
            return Ok(None);
        }
        let generation = generation(&tx)?;
        if generation <= 0 {
            return Err("Geração inválida no workspace.".into());
        }
        let doc = read_records(&tx)?;
        tx.commit().map_err(sql_error)?;
        self.generation = generation;
        Ok(Some(doc))
    }

    fn connect(&mut self) -> Result<&mut rusqlite::Connection, String> {
        if self.connection.is_none() {
            if let Some(parent) = self.path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let db = rusqlite::Connection::open(&self.path).map_err(sql_error)?;
            db.busy_timeout(Duration::from_millis(500))
                .map_err(sql_error)?;
            db.pragma_update(None, "synchronous", "EXTRA")
                .map_err(sql_error)?;
            self.connection = Some(db);
        }
        Ok(self.connection.as_mut().expect("open SQLite workspace"))
    }

    pub(super) fn commit(&mut self, delta: &Delta) -> Result<(), String> {
        let expected = self.generation;
        let tx = self
            .connect()?
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_error)?;
        if schema_version(&tx)? == 0 {
            if expected != 0 {
                return Err("O banco do workspace foi substituído.".into());
            }
            tx.execute_batch(SCHEMA).map_err(sql_error)?;
        }
        if expected == 0
            && (delta.globals.is_none() || delta.order.is_none() || delta.pgn.is_none())
        {
            return Err("Checkpoint inicial incompleto.".into());
        }
        if generation(&tx)? != expected {
            return Err("O workspace mudou em outra instância. Reabra o aplicativo.".into());
        }
        let before = tx.total_changes();
        // Apply deletions first so replacing an entry at capacity is legal.
        for (key, record) in &delta.sessions {
            if record.is_none() {
                let (kind, key) = record_key(*key);
                tx.execute(
                    "DELETE FROM records WHERE kind = ?1 AND key = ?2",
                    (kind, key),
                )
                .map_err(sql_error)?;
            }
        }
        for (key, record) in &delta.sessions {
            let (kind, key) = record_key(*key);
            match record {
                Some(SavedSession::Review(value)) => put(&tx, kind, &key, value)?,
                Some(SavedSession::Play(value)) => put(&tx, kind, &key, value)?,
                None => {}
            }
        }
        if let Some(globals) = &delta.globals {
            put(&tx, 0, "", globals)?;
        }
        if let Some(order) = &delta.order {
            put(&tx, 1, "", order)?;
        }
        if let Some(pgn) = &delta.pgn {
            if pgn.len() > 1_000_000 {
                return Err("Rascunho do workspace excede o limite.".into());
            }
            put(&tx, 2, "", pgn)?;
        }
        let (bytes, sessions): (u64, u64) = tx
            .query_row(
                "SELECT bytes, sessions FROM checkpoint WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(sql_error)?;
        if sessions > 256 {
            return Err(
                "O workspace comporta até 256 sessões. Feche uma sessão para salvar.".into(),
            );
        }
        if bytes > MAX_BYTES {
            return Err("O workspace excedeu 64 MiB. Feche sessões para liberar espaço.".into());
        }
        let mut current = expected;
        if tx.total_changes() != before {
            current = current
                .checked_add(1)
                .ok_or("Geração do workspace esgotada.")?;
            tx.execute(
                "UPDATE checkpoint SET generation = ?1 WHERE id = 1",
                [current],
            )
            .map_err(sql_error)?;
        }
        tx.commit().map_err(sql_error)?;
        self.generation = current;
        Ok(())
    }
}

fn sql_error(error: rusqlite::Error) -> String {
    format!("Banco do workspace: {error}")
}

fn schema_version(db: &rusqlite::Connection) -> Result<u32, String> {
    let version: u32 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(sql_error)?;
    if version == VERSION {
        return Ok(version);
    }
    if version == 0 {
        let empty: bool = db
            .query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema)",
                [],
                |row| row.get(0),
            )
            .map_err(sql_error)?;
        if empty {
            return Ok(0);
        }
    }
    Err(format!(
        "Versão do banco do workspace não suportada: {version}"
    ))
}

fn generation(db: &rusqlite::Connection) -> Result<i64, String> {
    db.query_row(
        "SELECT generation FROM checkpoint WHERE id = 1",
        [],
        |row| row.get(0),
    )
    .map_err(sql_error)
}

fn record_key(key: SessionKey) -> (u8, String) {
    match key {
        SessionKey::Review(id) => (3, id.to_string()),
        SessionKey::Play(id) => (4, id.to_string()),
    }
}

fn put(
    db: &rusqlite::Connection,
    kind: u8,
    key: &str,
    value: &impl Serialize,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO records VALUES (?1, ?2, ?3)
         ON CONFLICT(kind, key) DO UPDATE SET payload = excluded.payload
         WHERE payload <> excluded.payload",
        (kind, key, bytes),
    )
    .map_err(sql_error)?;
    Ok(())
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|e| format!("Sessões inválidas: {e}"))
}

fn decode_review((key, payload): (String, Vec<u8>)) -> Result<SavedReview, String> {
    let value: SavedReview = decode(&payload)?;
    if record_key(SessionKey::Review(value.key)).1 != key {
        return Err("Chave de revisão divergente no workspace.".into());
    }
    Ok(value)
}

fn read_records(db: &rusqlite::Connection) -> Result<Document, String> {
    // Validate actual payload sizes before allocating, even for a corrupt
    // database whose accounting row no longer matches its contents.
    let (bytes, count): (u64, u64) = db
        .query_row(
            "SELECT coalesce(sum(length(payload)), 0), count(*) FROM records",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(sql_error)?;
    if bytes > MAX_BYTES || count > 259 {
        return Err("Workspace fora dos limites.".into());
    }
    let mut stmt = db
        .prepare("SELECT kind, key, payload FROM records ORDER BY rowid")
        .map_err(sql_error)?;
    let mut rows = stmt.query([]).map_err(sql_error)?;
    let mut globals = None;
    let mut order = None;
    let mut pgn = None;
    let mut reviews = Vec::new();
    let mut plays = Vec::new();
    while let Some(row) = rows.next().map_err(sql_error)? {
        let kind = row.get::<_, u8>(0).map_err(sql_error)?;
        let key = row.get::<_, String>(1).map_err(sql_error)?;
        let payload = row
            .get_ref(2)
            .map_err(sql_error)?
            .as_blob()
            .map_err(|e| e.to_string())?;
        match (kind, key.as_str()) {
            (0, "") => globals = Some(decode(payload)?),
            (1, "") => order = Some(decode(payload)?),
            (2, "") => pgn = Some(decode(payload)?),
            (3, _) => reviews.push((key, payload.to_vec())),
            (4, _) => {
                let value: SavedPlay = decode(payload)?;
                if record_key(SessionKey::Play(value.key)).1 != key {
                    return Err("Chave de partida divergente no workspace.".into());
                }
                plays.push(value);
            }
            _ => return Err("Registro desconhecido no workspace.".into()),
        }
    }
    // Reviews hold the full analysis, so decoding them dominates the load.
    let reviews = map_sessions(reviews, decode_review)?;
    Ok(Document {
        version: VERSION,
        globals: globals.ok_or("Metadados ausentes no workspace.")?,
        session_order: order.ok_or("Ordem ausente no workspace.")?,
        pgn: pgn.ok_or("Rascunho ausente no workspace.")?,
        reviews,
        plays,
    })
}
