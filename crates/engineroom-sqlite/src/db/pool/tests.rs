use super::*;

fn count_tables(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'games'",
        [],
        |row| row.get(0),
    )
}

#[test]
fn reuses_the_same_connection_and_migrates_once() {
    let dir = tempfile::tempdir().unwrap();
    let pool = ConnectionPool::new(dir.path().join("pool.db"));
    // TEMP tables are private to one connection: seeing it proves reuse.
    pool.with(|e| e, |c| c.execute_batch("CREATE TEMP TABLE marker (x)"))
        .unwrap();
    pool.with(
        |e| e,
        |c| {
            assert_eq!(count_tables(c)?, 1);
            c.execute_batch("SELECT * FROM temp.marker")
        },
    )
    .expect("idle connection should be reused");
}

#[test]
fn failed_operations_drop_the_connection_and_recheck_the_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pool.db");
    let pool = ConnectionPool::new(path.clone());
    pool.with(|e| e, |_| Ok(())).unwrap();
    // Simulate the file being replaced while the app runs.
    std::fs::remove_file(&path).unwrap();
    let error = pool
        .with(|e| e, |c| c.execute_batch("SELECT * FROM missing_table"))
        .unwrap_err();
    assert!(error.to_string().contains("missing_table"));
    assert_eq!(
        lock(&pool.idle).len(),
        0,
        "failed connection must not be reused"
    );
    let tables = pool.with(|e| e, count_tables).unwrap();
    assert_eq!(tables, 1, "new database is migrated again after a failure");
}

#[test]
fn open_transactions_are_never_returned_to_the_pool() {
    let dir = tempfile::tempdir().unwrap();
    let pool = ConnectionPool::new(dir.path().join("pool.db"));
    pool.with(|e| e, |c| c.execute_batch("BEGIN")).unwrap();
    assert_eq!(lock(&pool.idle).len(), 0);
}

#[test]
fn idle_connections_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let pool = std::sync::Arc::new(ConnectionPool::new(dir.path().join("pool.db")));
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(MAX_IDLE + 2));
    let workers: Vec<_> = (0..MAX_IDLE + 2)
        .map(|_| {
            let pool = pool.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                pool.with(
                    // A failed open must also arrive, or the others wait forever.
                    |e| {
                        barrier.wait();
                        e
                    },
                    |_| {
                        barrier.wait();
                        Ok(())
                    },
                )
                .unwrap();
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    assert_eq!(lock(&pool.idle).len(), MAX_IDLE);
}

#[test]
fn concurrent_first_opens_create_the_database_once() {
    for round in 0..40 {
        let dir = tempfile::tempdir().unwrap();
        let pool = ConnectionPool::new(dir.path().join("pool.db"));
        let barrier = std::sync::Barrier::new(MAX_IDLE + 2);
        std::thread::scope(|scope| {
            for _ in 0..MAX_IDLE + 2 {
                scope.spawn(|| {
                    barrier.wait();
                    let tables = pool.with(|e| e, count_tables);
                    assert_eq!(tables, Ok(1), "round {round}");
                });
            }
        });
    }
}

#[test]
fn open_failure_is_reported_through_the_callback() {
    let dir = tempfile::tempdir().unwrap();
    let pool = ConnectionPool::new(dir.path().join("missing").join("pool.db"));
    let error = pool
        .with(|e| format!("open: {e}"), |_| Ok::<_, String>(()))
        .unwrap_err();
    assert!(error.starts_with("open: "));
}

#[test]
fn connections_use_wal_without_fsync_per_commit() {
    let dir = tempfile::tempdir().unwrap();
    let pool = ConnectionPool::new(dir.path().join("pool.db"));
    let (mode, synchronous) = pool
        .with(
            |e| e,
            |c| {
                let mode: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
                let synchronous: i64 = c.query_row("PRAGMA synchronous", [], |r| r.get(0))?;
                Ok((mode, synchronous))
            },
        )
        .unwrap();
    assert_eq!(mode, "wal");
    assert_eq!(synchronous, 1, "synchronous = NORMAL");
}

#[test]
fn readers_are_not_blocked_by_an_open_write_transaction() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pool.db");
    let pool = ConnectionPool::new(path.clone());
    pool.with(|e| e, |_| Ok(())).unwrap();
    let writer = crate::db::open_file(&path).unwrap();
    writer.busy_timeout(std::time::Duration::ZERO).unwrap();
    writer
        .execute_batch("BEGIN IMMEDIATE; DELETE FROM games;")
        .unwrap();
    let reader = Connection::open(&path).unwrap();
    reader.busy_timeout(std::time::Duration::ZERO).unwrap();
    let games: i64 = reader
        .query_row("SELECT count(*) FROM games", [], |r| r.get(0))
        .expect("WAL readers must not wait for the writer");
    assert_eq!(games, 0);
    writer.execute_batch("COMMIT").unwrap();
}
