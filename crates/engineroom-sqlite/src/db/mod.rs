pub mod cache;
pub mod evidence;
pub mod games;
mod import;
mod migrations;
pub use import::import_legacy;
pub mod mode;
pub mod pool;
pub mod stats;

pub fn open_file(path: &std::path::Path) -> rusqlite::Result<rusqlite::Connection> {
    let conn = rusqlite::Connection::open(path)?;
    configure(&conn)?;
    migrations::migrate(&conn)?;
    Ok(conn)
}

/// Uses write-ahead logging so commits append to `<db>-wal` instead of
/// rewriting pages through a rollback journal, and readers never wait for a
/// writer. With WAL, `synchronous = NORMAL` skips the fsync on each commit:
/// a power loss can drop the latest commits, but cannot corrupt the database.
/// The cache can be recomputed and saved reviews are rarely written.
///
/// `journal_mode` is stored in the file; filesystems without shared memory
/// keep their previous mode, which SQLite reports instead of failing.
fn configure(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
}

#[cfg(test)]
pub fn open_memory() -> rusqlite::Result<rusqlite::Connection> {
    let conn = rusqlite::Connection::open_in_memory()?;
    migrations::migrate(&conn)?;
    Ok(conn)
}
