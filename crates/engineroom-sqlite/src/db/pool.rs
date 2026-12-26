//! Reusable SQLite connections for one database file.
//!
//! Opening a connection reads the schema and [`open_file`](super::open_file)
//! also runs every idempotent migration. The pool migrates once, keeps a few
//! idle connections (with their page and prepared-statement caches) and only
//! hands out one connection per caller, so `rusqlite::Connection` never needs
//! to be shared between threads.

use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// Idle connections kept after use. Extra concurrent callers open their own
/// connection, which is dropped once returned to a full pool.
const MAX_IDLE: usize = 4;

pub struct ConnectionPool {
    path: PathBuf,
    idle: Mutex<Vec<Connection>>,
    /// Whether the schema is current. Held while a connection prepares the
    /// file: SQLite does not apply the busy timeout when connections switch a
    /// new database to WAL at the same time, so the others would fail with
    /// "database is locked" instead of waiting.
    migrated: Mutex<bool>,
}

impl ConnectionPool {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            idle: Mutex::new(Vec::with_capacity(MAX_IDLE)),
            migrated: Mutex::new(false),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Runs `op` on a pooled connection. Opening and migrating failures are
    /// reported through `on_open`; `op` errors are returned as-is.
    ///
    /// A connection is reused only after a successful operation that left no
    /// transaction open. After any failure it is dropped and the schema is
    /// checked again on the next open, so a database recreated on disk is
    /// migrated as before.
    pub fn with<T, E>(
        &self,
        on_open: impl FnOnce(rusqlite::Error) -> E,
        op: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let conn = match self.checkout() {
            Ok(conn) => conn,
            Err(error) => return Err(on_open(error)),
        };
        let result = op(&conn);
        if result.is_ok() && conn.is_autocommit() {
            self.checkin(conn);
        } else {
            *lock(&self.migrated) = false;
        }
        result
    }

    fn checkout(&self) -> rusqlite::Result<Connection> {
        if let Some(conn) = lock(&self.idle).pop() {
            return Ok(conn);
        }
        let mut migrated = lock(&self.migrated);
        if !*migrated {
            let conn = super::open_file(&self.path)?;
            *migrated = true;
            return Ok(conn);
        }
        drop(migrated);
        let conn = Connection::open(&self.path)?;
        super::configure(&conn)?;
        Ok(conn)
    }

    fn checkin(&self, conn: Connection) {
        let mut idle = lock(&self.idle);
        if idle.len() < MAX_IDLE {
            idle.push(conn);
        }
    }
}

/// Both guarded values stay valid even if a holder panicked.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
#[path = "pool/tests.rs"]
mod tests;
