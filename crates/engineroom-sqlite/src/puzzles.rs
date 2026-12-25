//! Build a disposable database alongside the live one. Only publish a closed file.
use engineroom_application::puzzles::{
    Attempt, DEFAULT_GOAL, Daily, Day, History, Overview, PAGE_SIZE, Puzzle, RECENT_DAYS, Recent,
    RecentDays, Score, StoreResult, Topics, daily_target,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::{
    fs::File,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

type Result<T> = StoreResult<T>;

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
    CREATE TABLE metadata(total INTEGER,etag TEXT,topic_mask INTEGER NOT NULL);",
    )?;
    let total = fill(&mut db.prepare("INSERT INTO puzzles VALUES (?,?,?,?,?)")?)?;
    if total == 0 {
        return Err("Nenhum puzzle válido".into());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Importação cancelada".into());
    }
    db.execute_batch("CREATE INDEX difficulty ON puzzles(rating);")?;
    let mask = scan_topics(&db, cancel)?.bits();
    db.execute(
        "INSERT INTO metadata VALUES (?,?,?)",
        params![total, etag, mask],
    )?;
    db.execute_batch("COMMIT")?;
    db.close().map_err(|(_, e)| e)?;
    File::options().write(true).open(&tmp)?.sync_all()?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelado".into());
    }
    tmp.persist(path)?;
    Ok(total)
}
/// Columns of one library row, already checked to hold a playable solution.
struct Row {
    id: String,
    fen: String,
    moves: String,
    rating: i32,
    themes: String,
}
impl Row {
    fn parse(self) -> Option<Puzzle> {
        Puzzle::parse(self.id, self.rating, self.themes, &self.fen, &self.moves)
    }
}

/// Two index seeks around a target, including sparse imports.
fn nearest(
    db: &Connection,
    target: i32,
    pivot: i64,
    topic: Option<&str>,
    recent: &Recent,
) -> Result<Row> {
    // Themes are words of one column.
    let tagged = if topic.is_some() {
        "instr(' '||themes||' ',?3)>0"
    } else {
        "?3 IS NULL"
    };
    let word = topic.map(|topic| format!(" {topic} "));
    let mut best: Option<Row> = None;
    for (op, order) in [(">=", "ASC"), ("<", "DESC")] {
        let sql = format!(
            "SELECT id,rating,themes,fen,moves FROM puzzles WHERE (rating,rowid) {op} (?1,?2) AND {tagged} ORDER BY rating {order},rowid {order} LIMIT 128"
        );
        let mut stmt = db.prepare(&sql)?;
        let mut rows = stmt.query(params![target, pivot, word])?;
        while let Some(r) = rows.next()? {
            // Rejected rows are read in place. Only a winner is copied.
            let text = |i| Ok::<_, rusqlite::Error>(r.get_ref(i)?.as_str()?);
            let (id, rating) = (text(0)?, r.get::<_, i32>(1)?);
            let (fen, moves) = (text(3)?, text(4)?);
            if recent.contains(id)
                || Puzzle::parse(String::new(), rating, String::new(), fen, moves).is_none()
            {
                continue;
            }
            if best
                .as_ref()
                .is_none_or(|b| rating.abs_diff(target) < b.rating.abs_diff(target))
            {
                best = Some(Row {
                    id: id.into(),
                    rating,
                    themes: r.get(2)?,
                    fen: fen.into(),
                    moves: moves.into(),
                });
            }
            break;
        }
    }
    match best {
        Some(row) => Ok(row),
        None if !recent.is_empty() => nearest(db, target, pivot, topic, &Recent::default()),
        None if topic.is_some() => Err("A biblioteca não tem puzzles deste tema".into()),
        None => Err("Não foi possível ler uma solução válida".into()),
    }
}
fn topics(path: &Path) -> Result<Topics> {
    if !path.try_exists()? {
        return Ok(Topics::default());
    }
    let db = open(path)?;
    let mut metadata = db.prepare("SELECT * FROM metadata")?;
    if let Ok(index) = metadata.column_index("topic_mask") {
        let bits = metadata.query_row([], |r| r.get(index))?;
        return Ok(Topics::from_bits(bits));
    }
    // Libraries built before the mask was added can be opened read-only.
    scan_topics(&db, &AtomicBool::new(false))
}

fn scan_topics(db: &Connection, cancel: &AtomicBool) -> Result<Topics> {
    let mut stmt = db.prepare("SELECT themes FROM puzzles")?;
    let mut rows = stmt.query([])?;
    let mut found = Topics::default();
    while found != Topics::ALL
        && let Some(row) = rows.next()?
    {
        if cancel.load(Ordering::Relaxed) {
            return Err("Importação cancelada".into());
        }
        for word in row.get_ref(0)?.as_str()?.split_ascii_whitespace() {
            found.insert(word);
        }
    }
    Ok(found)
}
pub fn next(path: &Path, rating: i32, topic: Option<&str>, recent: &Recent) -> Result<Puzzle> {
    let db = open(path)?;
    let target: i32 = db.query_row("SELECT ? + random()%151", [rating], |r| r.get(0))?;
    let pivot: i64 = db.query_row("SELECT abs(random() % total) FROM metadata", [], |r| {
        r.get(0)
    })?;
    nearest(&db, target, pivot, topic, recent)?
        .parse()
        .ok_or_else(|| "Não foi possível ler uma solução válida".into())
}

fn profile(dir: &Path) -> Result<Connection> {
    let db = Connection::open(dir.join("puzzle-progress.sqlite3"))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS profile(id INTEGER PRIMARY KEY,rating INTEGER,xp INTEGER,tries INTEGER);
    CREATE TABLE IF NOT EXISTS attempts(seq INTEGER PRIMARY KEY,puzzle TEXT NOT NULL,difficulty INTEGER NOT NULL,outcome TEXT NOT NULL,seconds INTEGER NOT NULL,delta INTEGER NOT NULL,xp INTEGER NOT NULL,played INTEGER DEFAULT(unixepoch()));
    CREATE TABLE IF NOT EXISTS daily(day INTEGER PRIMARY KEY,puzzle TEXT NOT NULL,fen TEXT NOT NULL,moves TEXT NOT NULL,rating INTEGER NOT NULL,themes TEXT NOT NULL,outcome TEXT,seconds INTEGER);
    CREATE TABLE IF NOT EXISTS goal(id INTEGER PRIMARY KEY CHECK(id=1),solves INTEGER NOT NULL);")?;
    Ok(db)
}

/// Saves the score and the attempt together. `daily` marks the puzzle of that day.
pub fn record(dir: &Path, s: Score, a: &Attempt, daily: Option<i64>) -> Result<()> {
    let mut db = profile(dir)?;
    let tx = db.transaction()?;
    // Claim the daily result before changing any score or attempt history.
    if let Some(day) = daily
        && tx.execute(
            "UPDATE daily SET outcome=?,seconds=? WHERE day=? AND puzzle=? AND outcome IS NULL",
            params![a.outcome, a.seconds, day, a.id],
        )? == 0
    {
        return Ok(());
    }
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

pub fn set_goal(dir: &Path, solves: u32) -> Result<()> {
    profile(dir)?.execute("INSERT OR REPLACE INTO goal VALUES (1,?)", [solves])?;
    Ok(())
}

/// Local day number of a Unix time, with the instants where that day starts and ends.
const DAY: &str =
    "SELECT CAST(julianday(?1,'unixepoch','localtime','start of day')+0.5 AS INTEGER),
    unixepoch(?1,'unixepoch','localtime','start of day','utc'),
    unixepoch(?1,'unixepoch','localtime','start of day','+1 day','utc')";

pub fn overview(library: &Path, dir: &Path, history: History) -> Result<Overview> {
    let now: i64 = profile(dir)?.query_row("SELECT unixepoch()", [], |r| r.get(0))?;
    overview_at(library, dir, history, now)
}
fn overview_at(library: &Path, dir: &Path, mut history: History, now: i64) -> Result<Overview> {
    let mut db = profile(dir)?;
    let (today, _, until): (i64, i64, i64) =
        db.query_row(DAY, [now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let date = db.query_row(
        "SELECT strftime('%d/%m',?,'unixepoch','localtime')",
        [now],
        |r| r.get(0),
    )?;
    let daily = daily(&db, library, today)?;
    let topics = topics(library)?;
    // The rating must match the last attempt read.
    let tx = db.transaction()?;
    fold(&tx, &mut history)?;
    let rating = score(&tx)?.rating;
    let progress = history.progress(rating, today);
    let (days, rating_before) = recent_days(&tx, today, rating)?;
    let goal = tx
        .query_row("SELECT solves FROM goal", [], |r| r.get(0))
        .optional()?
        .unwrap_or(DEFAULT_GOAL);
    Ok(Overview {
        today,
        date,
        until,
        goal,
        progress,
        history,
        daily,
        days,
        rating_before,
        topics,
    })
}

/// Folds the attempts after `history.seq`. Attempts come in time order, so the
/// time zone is only consulted when one falls outside the current day.
fn fold(db: &Connection, history: &mut History) -> Result<()> {
    let mut day_of = db.prepare(DAY)?;
    let mut stmt = db.prepare(
        "SELECT seq,played,outcome='Acerto',difficulty,delta FROM attempts WHERE seq>? ORDER BY seq",
    )?;
    let mut rows = stmt.query([history.seq])?;
    let (mut day, mut start, mut end) = (0, 0, 0);
    while let Some(r) = rows.next()? {
        let played: i64 = r.get(1)?;
        if !(start..end).contains(&played) {
            (day, start, end) =
                day_of.query_row([played], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        }
        history.add(r.get(0)?, day, r.get(2)?, r.get(3)?, r.get(4)?);
    }
    Ok(())
}

/// Walks back from the last attempt, so only the days shown are read. `rating`
/// is the one after that attempt.
fn recent_days(db: &Connection, today: i64, mut rating: i32) -> Result<(RecentDays, i32)> {
    let mut day_of = db.prepare(DAY)?;
    let mut stmt =
        db.prepare("SELECT played,outcome='Acerto',delta FROM attempts ORDER BY seq DESC")?;
    let mut rows = stmt.query([])?;
    let (mut day, mut start, mut end) = (0, 0, 0);
    let mut days = RecentDays::new();
    while let Some(r) = rows.next()? {
        let played: i64 = r.get(0)?;
        if !(start..end).contains(&played) {
            (day, start, end) =
                day_of.query_row([played], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        }
        if day <= today - RECENT_DAYS {
            break;
        }
        // A clock moved back and forth must not split or repeat a day.
        if days.last().is_none_or(|last| day < last.day) {
            days.push(Day {
                day,
                solved: 0,
                rating,
            });
        }
        if let Some(last) = days.last_mut() {
            last.solved += r.get::<_, u32>(1)?;
        }
        rating -= r.get::<_, i32>(2)?;
    }
    days.reverse();
    Ok((days, rating))
}

/// The puzzle is stored on first use, so replacing the library keeps it.
fn daily(db: &Connection, library: &Path, today: i64) -> Result<Option<Daily>> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM daily WHERE day=?)",
        [today],
        |r| r.get(0),
    )?;
    if !exists {
        let (total, _) = metadata(library)?;
        if total == 0 {
            return Ok(None);
        }
        let (target, pivot) = daily_target(today, total as i64);
        let row = nearest(&open(library)?, target, pivot, None, &recent(db)?)?;
        // Another window may have chosen it first.
        db.execute(
            "INSERT OR IGNORE INTO daily(day,puzzle,fen,moves,rating,themes) VALUES (?,?,?,?,?,?)",
            params![today, row.id, row.fen, row.moves, row.rating, row.themes],
        )?;
    }
    let (row, result) = db.query_row(
        "SELECT puzzle,fen,moves,rating,themes,outcome,seconds FROM daily WHERE day=?",
        [today],
        |r| {
            let outcome: Option<String> = r.get(5)?;
            let seconds: Option<u64> = r.get(6)?;
            Ok((
                Row {
                    id: r.get(0)?,
                    fen: r.get(1)?,
                    moves: r.get(2)?,
                    rating: r.get(3)?,
                    themes: r.get(4)?,
                },
                outcome.zip(seconds),
            ))
        },
    )?;
    Ok(row.parse().map(|puzzle| Daily { puzzle, result }))
}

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

fn recent(db: &Connection) -> Result<Recent> {
    let mut stmt = db.prepare(
        "SELECT puzzle FROM (SELECT seq,puzzle FROM attempts ORDER BY seq DESC LIMIT ?) ORDER BY seq",
    )?;
    let mut rows = stmt.query([Recent::SIZE])?;
    let mut recent = Recent::default();
    while let Some(r) = rows.next()? {
        recent.push(r.get_ref(0)?.as_str()?);
    }
    Ok(recent)
}
fn score(db: &Connection) -> Result<Score> {
    Ok(db
        .query_row("SELECT rating,xp,tries FROM profile WHERE id=1", [], |r| {
            Ok(Score {
                rating: r.get(0)?,
                xp: r.get(1)?,
                tries: r.get(2)?,
            })
        })
        .optional()?
        .unwrap_or_default())
}
pub fn progress(dir: &Path) -> Result<(Score, Recent)> {
    let db = profile(dir)?;
    Ok((score(&db)?, recent(&db)?))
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
            None,
        )
        .unwrap();
    }
    let (score, recent) = progress(dir.path()).unwrap();
    assert_eq!(score.tries, 21);
    assert!(recent.newest(1).contains("21") && recent.contains("0"));
    assert_eq!(history(dir.path(), 0).unwrap()[0].id, "21");
    assert_eq!(history(dir.path(), 1).unwrap().len(), 2);
}

#[cfg(test)]
fn library(dir: &Path, name: &str, ids: std::ops::Range<usize>) -> std::path::PathBuf {
    let path = dir.join(name);
    build(
        &path,
        "test",
        |insert| {
            for i in ids.clone() {
                insert.execute((
                    i.to_string(),
                    "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
                    "d3d6 f8d8 d6d8 f6d8",
                    1200 + i as i32 % 600,
                    "",
                ))?;
            }
            Ok(ids.len())
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    path
}
#[cfg(test)]
fn attempt(id: &str, outcome: &str) -> Attempt {
    Attempt {
        id: id.into(),
        difficulty: 1500,
        outcome: outcome.into(),
        seconds: 7,
        delta: 10,
        xp: 100,
        date: String::new(),
    }
}

#[test]
fn daily_puzzle_survives_a_new_library_and_records_the_first_result() {
    let dir = tempfile::tempdir().unwrap();
    let noon = 1_790_000_000;
    let old = library(dir.path(), "old", 0..500);
    let first = overview_at(&old, dir.path(), History::default(), noon).unwrap();
    assert!((noon + 1..=noon + 90_000).contains(&first.until));
    let id = first.daily.unwrap().puzzle.id;
    let new = library(dir.path(), "new", 1000..1500);
    let again = overview_at(&new, dir.path(), History::default(), noon).unwrap();
    assert_eq!(again.daily.unwrap().puzzle.id, id);

    let day = Some(first.today);
    record(dir.path(), Score::default(), &attempt(&id, "Erro"), day).unwrap();
    let duplicate = Score {
        rating: 1600,
        xp: 100,
        tries: 2,
    };
    record(dir.path(), duplicate, &attempt(&id, "Acerto"), day).unwrap();
    let saved = progress(dir.path()).unwrap().0;
    assert_eq!((saved.rating, saved.xp, saved.tries), (1500, 0, 0));
    let attempts = history(dir.path(), 0).unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(attempts[0].outcome, "Erro");
    assert_eq!(
        overview_at(&new, dir.path(), History::default(), noon)
            .unwrap()
            .progress
            .solved_today,
        0
    );
    let done = overview_at(&new, dir.path(), History::default(), noon)
        .unwrap()
        .daily
        .unwrap();
    assert_eq!(done.result, Some(("Erro".into(), 7)));

    let next = overview_at(&new, dir.path(), History::default(), first.until).unwrap();
    assert_eq!(next.today, first.today + 1);
    let next = next.daily.unwrap();
    assert!(next.result.is_none() && next.puzzle.id != id);
    assert!(
        overview_at(
            &dir.path().join("none"),
            dir.path(),
            History::default(),
            noon + 900_000
        )
        .unwrap()
        .daily
        .is_none()
    );
}

#[test]
fn a_profile_from_the_first_version_gains_goals_and_records() {
    let dir = tempfile::tempdir().unwrap();
    let db = Connection::open(dir.path().join("puzzle-progress.sqlite3")).unwrap();
    db.execute_batch(
        "CREATE TABLE profile(id INTEGER PRIMARY KEY,rating INTEGER,xp INTEGER,tries INTEGER);
        CREATE TABLE attempts(seq INTEGER PRIMARY KEY,puzzle TEXT NOT NULL,difficulty INTEGER NOT NULL,outcome TEXT NOT NULL,seconds INTEGER NOT NULL,delta INTEGER NOT NULL,xp INTEGER NOT NULL,played INTEGER DEFAULT(unixepoch()));
        INSERT INTO profile VALUES (1,1530,260,3);
        INSERT INTO attempts(puzzle,difficulty,outcome,seconds,delta,xp) VALUES
        ('a',1510,'Acerto',4,24,130),('b',1620,'Acerto',4,26,130),('c',1500,'Dica',4,-20,0);",
    )
    .unwrap();
    drop(db);
    let lib = library(dir.path(), "lib", 0..10);
    let o = overview(&lib, dir.path(), History::default()).unwrap();
    assert_eq!(o.goal, DEFAULT_GOAL);
    assert_eq!((o.progress.solved_today, o.progress.best_streak), (2, 2));
    assert_eq!(o.progress.best_rating, Some(1550));
    assert_eq!(o.progress.hardest, Some(1620));
    let mut won = attempt("d", "Acerto");
    won.difficulty = 1700;
    let score = Score {
        rating: 1560,
        xp: 260,
        tries: 4,
    };
    record(dir.path(), score, &won, None).unwrap();
    let more = overview(&lib, dir.path(), o.history).unwrap();
    let full = overview(&lib, dir.path(), History::default()).unwrap();
    assert_eq!(more.progress, full.progress);
    assert_eq!((more.history.seq, more.progress.solved_today), (4, 3));
    assert_eq!(more.progress.hardest, Some(1700));
    set_goal(dir.path(), 20).unwrap();
    assert_eq!(
        overview(&lib, dir.path(), History::default()).unwrap().goal,
        20
    );
    assert_eq!(progress(dir.path()).unwrap().0.xp, 260);
}

#[test]
#[ignore = "measures the scan of a long history"]
fn overview_of_a_long_history() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path(), "lib", 0..10);
    profile(dir.path())
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100000)
            INSERT INTO attempts(puzzle,difficulty,outcome,seconds,delta,xp,played)
            SELECT i,1500,iif(i%4,'Acerto','Erro'),5,1,100,unixepoch()-(100000-i)*400 FROM n;",
        )
        .unwrap();
    let start = std::time::Instant::now();
    let o = overview(&lib, dir.path(), History::default()).unwrap();
    println!("100k attempts: {:?}, {:?}", start.elapsed(), o.progress);
    record(dir.path(), Score::default(), &attempt("x", "Acerto"), None).unwrap();
    let start = std::time::Instant::now();
    overview(&lib, dir.path(), o.history).unwrap();
    println!("one more: {:?}", start.elapsed());
}

#[test]
fn recent_days_end_at_the_current_rating() {
    let dir = tempfile::tempdir().unwrap();
    let lib = library(dir.path(), "lib", 0..10);
    let now = 1_790_000_000;
    let empty = overview_at(&lib, dir.path(), History::default(), now).unwrap();
    assert_eq!((empty.days, empty.rating_before), (RecentDays::new(), 1500));
    let db = profile(dir.path()).unwrap();
    db.execute("INSERT INTO profile VALUES (1,1530,0,4)", [])
        .unwrap();
    let day = 86_400;
    for (ago, outcome, delta) in [
        (40 * day, "Acerto", 100),
        (2 * day, "Acerto", 20),
        (2 * day - 60, "Erro", -15),
        (0, "Acerto", 25),
    ] {
        db.execute(
            "INSERT INTO attempts(puzzle,difficulty,outcome,seconds,delta,xp,played)
             VALUES ('p',1500,?,5,?,0,?)",
            params![outcome, delta, now - ago],
        )
        .unwrap();
    }
    let o = overview_at(&lib, dir.path(), History::default(), now).unwrap();
    let days: Vec<_> = o
        .days
        .iter()
        .map(|d| (o.today - d.day, d.solved, d.rating))
        .collect();
    assert_eq!(days, [(2, 1, 1505), (0, 1, 1530)]);
    assert_eq!(o.rating_before, 1500, "the attempt from 40 days ago is out");
    // A clock set back leaves an older day after a newer one.
    db.execute(
        "INSERT INTO attempts(puzzle,difficulty,outcome,seconds,delta,xp,played)
         VALUES ('p',1500,'Erro',5,0,0,?)",
        [now - 2 * day],
    )
    .unwrap();
    let o = overview_at(&lib, dir.path(), History::default(), now).unwrap();
    assert!(o.days.windows(2).all(|pair| pair[0].day < pair[1].day));
}

#[test]
fn rare_topic_after_twenty_thousand_rows_is_saved_and_visible_in_legacy_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lib");
    build(
        &path,
        "test",
        |insert| {
            for i in 0..=20_000 {
                insert.execute((
                    i.to_string(),
                    "",
                    "",
                    1500,
                    if i == 20_000 { "fork" } else { "short" },
                ))?;
            }
            Ok(20_001)
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    let db = Connection::open(&path).unwrap();
    let mask: u16 = db
        .query_row("SELECT topic_mask FROM metadata", [], |r| r.get(0))
        .unwrap();
    assert!(Topics::from_bits(mask).iter().eq(["fork"]));
    assert!(topics(&path).unwrap().iter().eq(["fork"]));
    db.execute_batch("ALTER TABLE metadata DROP COLUMN topic_mask")
        .unwrap();
    assert!(topics(&path).unwrap().iter().eq(["fork"]));
}

#[test]
fn a_topic_limits_the_puzzles_and_repeats_once_all_are_recent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lib");
    build(
        &path,
        "test",
        |insert| {
            for i in 0..300 {
                insert.execute((
                    i.to_string(),
                    "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
                    "d3d6 f8d8 d6d8 f6d8",
                    1200 + i,
                    if i % 100 == 0 {
                        "short fork"
                    } else {
                        "forked pin"
                    },
                ))?;
            }
            Ok(300)
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(topics(&path).unwrap().iter().eq(["fork", "pin"]));
    let mut recent = Recent::default();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..3 {
        let puzzle = next(&path, 2900, Some("fork"), &recent).unwrap();
        assert_eq!(puzzle.themes, "short fork");
        recent.push(&puzzle.id);
        seen.insert(puzzle.id);
    }
    assert_eq!(seen.len(), 3, "new ones come first");
    assert!(next(&path, 2900, Some("fork"), &recent).is_ok());
    assert!(next(&path, 1500, Some("mateIn1"), &recent).is_err());
}

#[test]
#[ignore = "measures rare topics in a large library"]
fn topic_search_in_a_large_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lib");
    let total = 1_000_000;
    build(
        &path,
        "test",
        |insert| {
            for i in 0..total {
                insert.execute((
                    i.to_string(),
                    "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
                    "d3d6 f8d8 d6d8 f6d8",
                    400 + (i as i64 * 7919 % 2800) as i32,
                    // One in a hundred, spread over every rating.
                    if i % 101 == 0 {
                        "pawnEndgame short"
                    } else {
                        "middlegame short crushing"
                    },
                ))?;
            }
            Ok(total)
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    for rating in [500, 1500, 3000] {
        let start = std::time::Instant::now();
        next(&path, rating, Some("pawnEndgame"), &Recent::default()).unwrap();
        println!("rating {rating}: {:?}", start.elapsed());
    }
}
