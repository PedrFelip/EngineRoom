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
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Idle connections kept after use. Extra concurrent callers open their own
/// connection, which is dropped once returned to a full pool.
const MAX_IDLE: usize = 4;

pub struct ConnectionPool {
    path: PathBuf,
    idle: Mutex<Vec<Connection>>,
    migrated: AtomicBool,
}

impl ConnectionPool {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            idle: Mutex::new(Vec::with_capacity(MAX_IDLE)),
            migrated: AtomicBool::new(false),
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
            self.migrated.store(false, Ordering::Release);
        }
        result
    }

    fn checkout(&self) -> rusqlite::Result<Connection> {
        if let Some(conn) = self.lock().pop() {
            return Ok(conn);
        }
        let conn = Connection::open(&self.path)?;
        super::configure(&conn)?;
        if !self.migrated.load(Ordering::Acquire) {
            super::migrations::migrate(&conn)?;
            self.migrated.store(true, Ordering::Release);
        }
        Ok(conn)
    }

    fn checkin(&self, conn: Connection) {
        let mut idle = self.lock();
        if idle.len() < MAX_IDLE {
            idle.push(conn);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Connection>> {
        // The vector is always valid, even if a holder panicked.
        self.idle.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
#[path = "pool/tests.rs"]
mod tests;
