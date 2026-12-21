//! Build a disposable database alongside the live one. Only publish a closed file.
use engineroom_application::puzzles::{Puzzle, Score};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    fs::File,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn open(path: &Path) -> Result<Connection> {
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}
pub fn metadata(path: &Path) -> Result<(usize, String)> {
    if !path.try_exists()? {
        return Ok((0, String::new()));
    }
    Ok(
        open(path)?.query_row("SELECT total,etag FROM metadata", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?,
    )
}

pub fn build(
    path: &Path,
    etag: &str,
    mut fill: impl FnMut(&mut rusqlite::Statement<'_>) -> Result<usize>,
    cancel: &AtomicBool,
) -> Result<usize> {
    let dir = path.parent().ok_or("Diretório da biblioteca inválido")?;
    // An interrupted import can leave a large temporary file. Only the holder
    // of this lock may reclaim it or publish a new version.
    let lock = File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path.with_extension("import.lock"))?;
    lock.try_lock()
        .map_err(|_| "Já existe uma importação em andamento")?;
    let partial = path.with_extension("sqlite3.partial");
    if partial.try_exists()? {
        std::fs::remove_file(&partial)?;
    }
    let tmp = tempfile::Builder::new()
        .prefix(partial.file_name().ok_or("Arquivo temporário inválido")?)
        .rand_bytes(0)
        .tempfile_in(dir)?
        .into_temp_path();

    let db = Connection::open(&tmp)?;
    db.execute_batch(
        "PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA cache_size=-16384;
    BEGIN; CREATE TABLE puzzles(id TEXT,fen TEXT,moves TEXT,rating INTEGER,themes TEXT);
    CREATE TABLE metadata(total INTEGER,etag TEXT);",
    )?;
    let total = fill(&mut db.prepare("INSERT INTO puzzles VALUES (?,?,?,?,?)")?)?;
    if total == 0 {
        return Err("Nenhum puzzle válido".into());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Importação cancelada".into());
    }
    db.execute_batch("CREATE INDEX difficulty ON puzzles(rating);")?;
    db.execute("INSERT INTO metadata VALUES (?,?)", params![total, etag])?;
    db.execute_batch("COMMIT")?;
    db.close().map_err(|(_, e)| e)?;
    File::options().write(true).open(&tmp)?.sync_all()?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelado".into());
    }
    tmp.persist(path)?;
    Ok(total)
}
pub fn next(path: &Path, rating: i32, recent: &[String]) -> Result<Puzzle> {
    let db = open(path)?;
    // Two index seeks around a random target, including sparse imports.
    let target: i32 = db.query_row("SELECT ? + random()%151", [rating], |r| r.get(0))?;
    let pivot: i64 = db.query_row("SELECT abs(random() % total) FROM metadata", [], |r| {
        r.get(0)
    })?;
    let mut best: Option<Puzzle> = None;
    for (op, order) in [(">=", "ASC"), ("<", "DESC")] {
        let sql = format!(
            "SELECT id,rating,themes,fen,moves FROM puzzles WHERE (rating,rowid) {op} (?,?) ORDER BY rating {order},rowid {order} LIMIT 128"
        );
        let mut stmt = db.prepare(&sql)?;
        let mut rows = stmt.query(params![target, pivot])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            if !recent.contains(&id)
                && let Some(p) = Puzzle::parse(
                    id,
                    r.get(1)?,
                    r.get(2)?,
                    &r.get::<_, String>(3)?,
                    &r.get::<_, String>(4)?,
                )
            {
                if best
                    .as_ref()
                    .is_none_or(|b| p.rating.abs_diff(target) < b.rating.abs_diff(target))
                {
                    best = Some(p);
                }
                break;
            }
        }
    }
    if let Some(p) = best {
        return Ok(p);
    }
    if !recent.is_empty() {
        return next(path, rating, &[]);
    }
    Err("Não foi possível ler uma solução válida".into())
}

#[derive(Clone)]
pub struct Attempt {
    pub id: String,
    pub difficulty: i32,
    pub outcome: String,
    pub seconds: u64,
    pub delta: i32,
    pub xp: i64,
    pub date: String,
}
fn profile(dir: &Path) -> Result<Connection> {
    let db = Connection::open(dir.join("puzzle-progress.sqlite3"))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS profile(id INTEGER PRIMARY KEY,rating INTEGER,xp INTEGER,tries INTEGER);
    CREATE TABLE IF NOT EXISTS attempts(seq INTEGER PRIMARY KEY,puzzle TEXT NOT NULL,difficulty INTEGER NOT NULL,outcome TEXT NOT NULL,seconds INTEGER NOT NULL,delta INTEGER NOT NULL,xp INTEGER NOT NULL,played INTEGER DEFAULT(unixepoch()));")?;
    Ok(db)
}

pub fn record(dir: &Path, s: Score, a: &Attempt) -> Result<()> {
    let mut db = profile(dir)?;
    let tx = db.transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO profile VALUES (1,?,?,?)",
        params![s.rating, s.xp, s.tries],
    )?;
    tx.execute(
        "INSERT INTO attempts(puzzle,difficulty,outcome,seconds,delta,xp) VALUES(?,?,?,?,?,?)",
        params![a.id, a.difficulty, a.outcome, a.seconds, a.delta, a.xp],
    )?;
    tx.commit()?;
    Ok(())
}

pub const PAGE_SIZE: usize = 20;
pub fn history(dir: &Path, page: usize) -> Result<Vec<Attempt>> {
    let db = profile(dir)?;
    let mut stmt=db.prepare("SELECT puzzle,difficulty,outcome,seconds,delta,xp,strftime('%d/%m/%Y %H:%M',played,'unixepoch','localtime') FROM attempts ORDER BY seq DESC LIMIT ? OFFSET ?")?;
    Ok(stmt
        .query_map(params![PAGE_SIZE + 1, page * PAGE_SIZE], |r| {
            Ok(Attempt {
                id: r.get(0)?,
                difficulty: r.get(1)?,
                outcome: r.get(2)?,
                seconds: r.get(3)?,
                delta: r.get(4)?,
                xp: r.get(5)?,
                date: r.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn progress(dir: &Path) -> Result<(Score, Vec<String>)> {
    let db = profile(dir)?;
    let mut stmt = db.prepare("SELECT puzzle FROM attempts ORDER BY seq DESC LIMIT 100")?;
    let mut recent = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    recent.reverse();
    let score = db
        .query_row("SELECT rating,xp,tries FROM profile WHERE id=1", [], |r| {
            Ok(Score {
                rating: r.get(0)?,
                xp: r.get(1)?,
                tries: r.get(2)?,
            })
        })
        .optional()?
        .unwrap_or_default();
    Ok((score, recent))
}

#[test]
fn attempts_survive_reopen_and_page_in_reverse_order() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..22 {
        record(
            dir.path(),
            Score {
                tries: i,
                ..Default::default()
            },
            &Attempt {
                id: i.to_string(),
                difficulty: 1500,
                outcome: "Acerto".into(),
                seconds: 3,
                delta: 8,
                xp: 140,
                date: String::new(),
            },
        )
        .unwrap();
    }
    let (score, recent) = progress(dir.path()).unwrap();
    assert_eq!(score.tries, 21);
    assert_eq!(recent.last().unwrap(), "21");
    assert_eq!(history(dir.path(), 0).unwrap()[0].id, "21");
    assert_eq!(history(dir.path(), 1).unwrap().len(), 2);
}
