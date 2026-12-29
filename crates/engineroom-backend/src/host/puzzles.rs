//! Puzzle store of the desktop host: the SQLite files in the data directory
//! plus the downloads and imports that build a new library.
use super::puzzle_store::{self, metadata};
use engineroom_application::puzzles::{
    Attempt, History, Loaded, Overview, Puzzle, PuzzleStore, Recent, Score, StoreResult as Result,
    UpdateSource,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// `puzzles.sqlite3` (library) and `puzzle-progress.sqlite3` (profile) in
/// one directory.
pub(super) struct PuzzleFiles {
    dir: PathBuf,
    library: PathBuf,
}
impl PuzzleFiles {
    pub(super) fn new(dir: PathBuf) -> Self {
        let library = dir.join("puzzles.sqlite3");
        Self { dir, library }
    }
}
impl PuzzleStore for PuzzleFiles {
    fn load(&self) -> Result<Loaded> {
        let (total, starter) = initialize(&self.library)?;
        let (score, recent) = puzzle_store::progress(&self.dir)?;
        Ok(Loaded {
            total,
            starter,
            score,
            recent,
        })
    }
    fn next(&self, rating: i32, topic: Option<&str>, recent: &Recent) -> Result<Puzzle> {
        puzzle_store::next(&self.library, rating, topic, recent)
    }
    fn overview(&self, history: History) -> Result<Overview> {
        puzzle_store::overview(&self.library, &self.dir, history)
    }
    fn history(&self, page: usize) -> Result<Vec<Attempt>> {
        puzzle_store::history(&self.dir, page)
    }
    fn record(&self, score: Score, attempt: &Attempt, daily: Option<i64>) -> Result<()> {
        puzzle_store::record(&self.dir, score, attempt, daily)
    }
    fn set_goal(&self, solves: u32) -> Result<()> {
        puzzle_store::set_goal(&self.dir, solves)
    }
    fn update(
        &self,
        source: &UpdateSource,
        progress: &dyn Fn(usize),
        cancel: &AtomicBool,
    ) -> Result<Option<usize>> {
        match source {
            UpdateSource::Starter => refresh(&self.library, progress, cancel),
            UpdateSource::Lichess => update(&self.library, None, progress, cancel),
            UpdateSource::File(file) => update(&self.library, Some(file), progress, cancel),
        }
    }
}

fn update(
    path: &Path,
    source: Option<&Path>,
    progress: &dyn Fn(usize),
    cancel: &AtomicBool,
) -> Result<Option<usize>> {
    let mut etag = String::new();
    let input: Box<dyn Read> = if let Some(file) = source {
        let f = std::fs::File::open(file)?;
        if file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zst"))
        {
            Box::new(zstd::Decoder::new(f)?)
        } else {
            Box::new(f)
        }
    } else {
        let (_, old) = metadata(path).unwrap_or_default();
        let Some((tag, response)) =
            super::lichess_download(if old.starts_with(PREFIX) { "" } else { &old })?
        else {
            return Ok(None);
        };
        etag = tag;
        Box::new(zstd::Decoder::new(response)?)
    };
    prepare(path, &etag, input, progress, cancel).map(Some)
}

const PREFIX: &str = "starter-v2:";
const STARTER: &str = r#"starter-v2:"6b0f3441-128994a6""#;
const SIZE: usize = 100_000;

/// Check only the packaged selection. User imports and full libraries are opt-in.
fn refresh(path: &Path, progress: &dyn Fn(usize), cancel: &AtomicBool) -> Result<Option<usize>> {
    let (_, tag) = metadata(path)?;
    let Some(old) = tag.strip_prefix(PREFIX) else {
        return Ok(None);
    };
    let stamp = path.with_extension("checked");
    if stamp
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|elapsed| elapsed.as_secs() < 86400)
    {
        return Ok(None);
    }
    let result = if let Some((new, response)) = super::lichess_download(old)? {
        if new.is_empty() {
            return Err("Versão do Lichess ausente".into());
        }
        // Stop reading the compressed stream as soon as the selection is complete.
        Some(prepare(
            path,
            &format!("{PREFIX}{new}"),
            zstd::Decoder::new(response.take(32 * 1024 * 1024))?,
            progress,
            cancel,
        )?)
    } else {
        None
    };
    std::fs::write(stamp, [])?;
    Ok(result)
}
fn initialize(path: &Path) -> Result<(usize, bool)> {
    let (total, tag) = metadata(path)?;
    if total > 0 && tag != "starter-v1" {
        return Ok((total, tag.starts_with(PREFIX)));
    }
    let total = prepare(
        path,
        STARTER,
        zstd::Decoder::new(include_bytes!("starter.csv.zst").as_slice())?,
        &|_| {},
        &AtomicBool::new(false),
    )?;
    Ok((total, true))
}

fn prepare(
    path: &Path,
    etag: &str,
    input: impl Read,
    progress: &dyn Fn(usize),
    cancel: &AtomicBool,
) -> Result<usize> {
    let mut csv = csv::Reader::from_reader(input.take(4_000_000_001));
    let headers = csv.headers()?.clone();
    let mut columns = [0; 5];
    for (slot, name) in columns
        .iter_mut()
        .zip(["PuzzleId", "FEN", "Moves", "Rating", "Themes"])
    {
        *slot = headers
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("Coluna ausente: {name}"))?;
    }
    let [id, fen, moves, rating, themes] = columns;
    let pack = etag.starts_with(PREFIX);
    let popularity = headers.iter().position(|h| h == "Popularity");
    let mut bins = [0usize; 101];
    let mut row = csv::StringRecord::new();
    super::puzzle_store::build(
        path,
        etag,
        |insert| {
            // A different window may have installed a custom library while HTTP was pending.
            if pack {
                let (total, old) = metadata(path)?;
                if total > 0 && old != "starter-v1" && !old.starts_with(PREFIX) {
                    return Err("Biblioteca alterada durante a atualização".into());
                }
            }
            let mut n = 0;
            while csv.read_record(&mut row)? {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Importação cancelada".into());
                }
                let level = row[rating].parse::<i32>()?;
                if !(0..=10000).contains(&level)
                    || row[id].is_empty()
                    || row.as_slice().len() > 8192
                {
                    return Err(format!("Registro inválido na linha {}", n + 2).into());
                }
                if pack && let Some(i) = popularity {
                    let bin = &mut bins[level as usize / 100];
                    if row[i].parse::<i32>()? < 85 || *bin >= 10_000 {
                        continue;
                    }
                    *bin += 1;
                }
                if Puzzle::parse(String::new(), level, String::new(), &row[fen], &row[moves])
                    .is_none()
                {
                    return Err(format!("Solução inválida na linha {}", n + 2).into());
                }
                insert.execute((&row[id], &row[fen], &row[moves], level, &row[themes]))?;
                n += 1;
                if pack && n == SIZE {
                    break;
                }
                if n % 4096 == 0 {
                    progress(n)
                }
            }
            if pack && n != SIZE {
                return Err("Seleção incompleta".into());
            }
            if csv.position().byte() >= 4_000_000_000 {
                return Err("Base excede 4 GB".into());
            }
            progress(n);
            Ok(n)
        },
        cancel,
    )
}

#[cfg(test)]
mod tests {
    use super::{puzzle_store::next, *};
    #[test]
    #[ignore = "downloads a fresh selection from Lichess"]
    fn refresh_live_pack() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let count = |_| {};
        let stop = AtomicBool::new(false);
        prepare(
            &path,
            r#"starter-v2:"old""#,
            zstd::Decoder::new(include_bytes!("starter.csv.zst").as_slice()).unwrap(),
            &count,
            &stop,
        )
        .unwrap();
        assert_eq!(refresh(&path, &count, &stop).unwrap(), Some(SIZE));
        std::fs::remove_file(path.with_extension("checked")).unwrap();
        assert_eq!(refresh(&path, &count, &stop).unwrap(), None);
    }

    #[test]
    fn replace_only_after_success() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("db");
        assert_eq!(initialize(&db).unwrap(), (SIZE, true));
        assert_eq!(
            next(&db, 1500, None, &Recent::default())
                .unwrap()
                .line
                .len()
                % 2,
            1
        );
        let file = dir.path().join("local.csv.zst");
        let csv = "PuzzleId,FEN,Moves,Rating,Themes,NewColumn\n0000D,5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27,d3d6 f8d8 d6d8 f6d8,1460,advantage,extra\n";
        let import = |stop| update(&db, Some(&file), &|_| {}, &AtomicBool::new(stop));
        std::fs::write(&file, zstd::encode_all(csv.as_bytes(), 1).unwrap()).unwrap();
        assert_eq!(import(false).unwrap(), Some(1));
        assert_eq!(initialize(&db).unwrap(), (1, false));
        assert!(import(true).is_err());
        std::fs::write(
            &file,
            zstd::encode_all(csv.replace("d3d6", "a1a1").as_bytes(), 1).unwrap(),
        )
        .unwrap();
        assert!(import(false).is_err());
        assert_eq!(metadata(&db).unwrap().0, 1);
        assert_eq!(
            next(&db, 1500, None, &Recent::default()).unwrap().id,
            "0000D"
        );
    }
    #[test]
    #[ignore = "downloads the entire Lichess database"]
    fn full_import() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("db");
        let run = || update(&db, None, &|_| {}, &AtomicBool::new(false));
        assert!(run().unwrap().unwrap() > 1_000_000);
        assert!(run().unwrap().is_none());
        assert!(next(&db, 1500, None, &Recent::default()).is_ok());
    }
}
