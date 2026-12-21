//! State and effects for a local training session. Import and play run independently.
use crate::audio::Sound;
use engineroom_backend::host::puzzles::{self, Puzzle, Result, Score};
use shakmaty::{Position, Role, Square};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Loaded = ((usize, bool), (Score, Vec<String>));
type Job<T> = Option<JoinHandle<Result<T>>>;
fn database() -> Result<PathBuf> {
    let dir = crate::desktop_paths::data_dir()?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("puzzles.sqlite3"))
}
fn finished<T>(job: &mut Job<T>) -> Option<Result<T>> {
    if !job.as_ref()?.is_finished() {
        return None;
    }
    Some(
        job.take()?
            .join()
            .unwrap_or_else(|_| Err("Falha na tarefa de puzzles".into())),
    )
}

#[derive(Default)]
pub struct Training {
    playback: Vec<(shakmaty::Chess, shakmaty::Move)>,
    pub motion: crate::puzzle_motion::Motion,
    pub history_open: bool,
    pub page: usize,
    pub history: Vec<puzzles::Attempt>,
    history_job: Job<Vec<puzzles::Attempt>>,
    pub hint: u8,
    pub wrong: Option<usize>,
    pub auto_next: bool,
    advance: Option<Instant>,
    pub library_open: bool,
    pub attempts: u32,
    pub wins: u32,
    pub streak: u32,
    pub results: std::collections::VecDeque<bool>,
    pub current: Option<Puzzle>,
    pub selected: Option<usize>,
    pub promotion: Option<usize>,
    pub flipped: bool,
    pub total: usize,
    pub starter: bool,
    fixture: bool,
    recent: Vec<String>,
    paused: Duration,
    pub score: Score,
    pub feedback: String,
    pub status: String,
    pub failed: bool,
    pub seconds: u64,
    pub target: u64,
    started: Option<Instant>,
    initialized: bool,
    load: Job<Loaded>,
    fetch: Job<Puzzle>,
    automatic: bool,
    save: Job<()>,
    import: Job<Option<usize>>,
    count: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}
impl Training {
    pub fn show_history(&mut self, page: usize) {
        if self.history_job.is_some() || self.save.is_some() {
            return;
        }
        self.advance = None;
        self.library_open = false;
        self.history_open = true;
        self.page = page;
        self.history.clear();
        self.history_job = Some(thread::spawn(move || {
            puzzles::history(database()?.parent().unwrap(), page)
        }));
    }
    pub fn loading_history(&self) -> bool {
        self.history_job.is_some() || self.save.is_some()
    }
    pub fn toggle_auto(&mut self) {
        self.auto_next = !self.auto_next;
        self.advance = None;
    }
    pub fn hint_squares(&self) -> Option<(usize, usize)> {
        let p = self.current.as_ref()?;
        Some(crate::review_data::squares(*p.line.last()?))
    }
    pub fn help(&mut self) {
        let Some((from, to)) = self.hint_squares() else {
            return;
        };
        if self.hint >= 2 {
            return;
        }
        self.motion.clear();
        self.motion.cue = Some(Sound::Hint);
        self.hint += 1;
        self.wrong = None;
        self.record(false, "Dica");
        self.selected = Some(from);
        self.feedback = if self.hint == 1 {
            format!("Mova a peça de {}.", Square::new((from ^ 56) as u32))
        } else {
            format!(
                "Jogue de {} para {}.",
                Square::new((from ^ 56) as u32),
                Square::new((to ^ 56) as u32)
            )
        };
    }
    pub fn toggle_library(&mut self) {
        self.advance = None;
        self.history_open = false;
        self.library_open = !self.library_open
    }
    pub fn fixture() -> Self {
        let current = Puzzle::parse(
            "0000D".into(),
            1460,
            "advantage endgame short".into(),
            "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
            "d3d6 f8d8 d6d8 f6d8",
        );
        Self {
            current,
            fixture: true,
            initialized: true,
            flipped: true,
            total: 100_000,
            starter: true,
            target: 30,
            ..Default::default()
        }
    }
    pub fn busy(&self) -> bool {
        self.load.is_some() || self.import.is_some()
    }
    pub fn importing(&self) -> bool {
        self.import.is_some()
    }
    pub fn waiting(&self) -> bool {
        self.fetch.is_some() || self.save.is_some()
    }
    pub fn cancel(&mut self) {
        self.status = "Cancelando importação…".into();
        self.stop.store(true, Ordering::Relaxed)
    }
    pub fn update(&mut self, local: bool) {
        if self.busy() {
            return;
        }
        self.automatic = false;
        self.status = if local {
            "Selecione o arquivo…"
        } else {
            "Consultando o Lichess…"
        }
        .into();
        self.stop = Arc::default();
        self.count = Arc::default();
        let stop = self.stop.clone();
        let count = self.count.clone();
        self.import = Some(thread::spawn(move || {
            let file = if local {
                let Some(file) = rfd::FileDialog::new()
                    .add_filter("Lichess", &["csv", "zst"])
                    .pick_file()
                else {
                    return Err("Seleção cancelada".into());
                };
                Some(file)
            } else {
                None
            };
            puzzles::update(&database()?, file.as_deref(), &count, &stop)
        }));
    }
    pub fn next(&mut self) {
        if self.waiting() || self.total == 0 {
            return;
        }
        self.advance = None;
        let limit = 100.min(self.total.saturating_sub(1));
        let recent = self.recent[self.recent.len().saturating_sub(limit)..].to_vec();
        let rating = self.score.rating;
        self.fetch = Some(thread::spawn(move || {
            puzzles::next(&database()?, rating, &recent)
        }));
    }
    fn present(&mut self, p: Puzzle) {
        self.playback.clear();
        self.flipped = p.position.turn().is_black();
        self.selected = None;
        self.promotion = None;
        self.hint = 0;
        self.wrong = None;
        self.failed = false;
        self.feedback.clear();
        self.seconds = 0;
        self.target = 15 * p.line.len().div_ceil(2) as u64;
        self.started = None;
        self.paused = Duration::ZERO;
        self.recent.push(p.id.clone());
        if self.recent.len() > 100 {
            self.recent.remove(0);
        }
        self.motion.clear();
        self.motion
            .push(&p.position, p.last, true, 0.22, Some(move_sound(p.last)));
        self.current = Some(p);
    }
    pub fn poll(&mut self, visible: bool, tx: &mut rune::Tx) -> bool {
        let mut changed = false;
        if visible && !self.initialized {
            self.initialized = true;
            self.load = Some(thread::spawn(|| {
                let path = database()?;
                Ok((
                    puzzles::initialize(&path)?,
                    puzzles::progress(path.parent().unwrap())?,
                ))
            }));
            changed = true;
        }
        if let Some(result) = finished(&mut self.load) {
            match result {
                Ok(((total, starter), (score, recent))) => {
                    self.recent = recent;
                    self.starter = starter;
                    self.total = total;
                    self.score = score;
                    self.next();
                    if starter && !self.fixture {
                        self.automatic = true;
                        let count = self.count.clone();
                        let stop = self.stop.clone();
                        self.import = Some(thread::spawn(move || {
                            puzzles::refresh(&database()?, &count, &stop)
                        }));
                    }
                }
                Err(e) => self.status = e.to_string(),
            }
            changed = true;
        }
        if let Some(result) = finished(&mut self.save) {
            if let Err(e) = result {
                self.status = format!("Erro ao salvar progresso: {e}")
            }
            changed = true;
        }
        if let Some(result) = finished(&mut self.import) {
            self.status = match result {
                Ok(Some(n)) => {
                    self.starter = self.automatic;
                    self.total = n;
                    if self.current.is_none() {
                        self.initialized = false;
                        tx.wake_after(Duration::ZERO);
                    }
                    "Base preparada".into()
                }
                Ok(None) if self.automatic => String::new(),
                Err(_) if self.automatic => {
                    "Atualização adiada. A biblioteca offline continua disponível.".into()
                }
                Ok(None) => "A base já está atualizada".into(),
                Err(e) => e.to_string(),
            };
            changed = true;
        } else if visible && self.importing() && !self.stop.load(Ordering::Relaxed) {
            let n = self.count.load(Ordering::Relaxed);
            if n > 0 {
                let status = format!("Preparando a base · {n} puzzles validados");
                changed |= status != self.status;
                self.status = status;
            }
        }
        if let Some(result) = finished(&mut self.fetch) {
            match result {
                Ok(p) => {
                    self.present(p);
                }
                Err(e) => self.status = e.to_string(),
            }
            changed = true;
        }
        if let Some(result) = finished(&mut self.history_job) {
            match result {
                Ok(rows) => self.history = rows,
                Err(e) => self.status = e.to_string(),
            }
            changed = true;
        }
        let training = visible && !self.library_open && !self.history_open;
        if !training {
            self.advance = None;
        }
        if let Some(deadline) = self.advance {
            if Instant::now() >= deadline && !self.waiting() {
                self.next();
                changed = true;
            } else {
                tx.wake_after(Duration::from_millis(100));
            }
        }
        if training
            && !self.motion.frame().is_some_and(|step| step.entering)
            && self.current.as_ref().is_some_and(|p| !p.line.is_empty())
            && !self.failed
        {
            let seconds =
                (self.paused + self.started.get_or_insert_with(Instant::now).elapsed()).as_secs();
            changed |= seconds != self.seconds;
            self.seconds = seconds;
            tx.wake_after(Duration::from_millis(250));
        }
        if !training && let Some(start) = self.started.take() {
            self.paused += start.elapsed();
        }
        if self.busy() || self.waiting() || self.history_job.is_some() {
            tx.wake_after(Duration::from_millis(
                if self.importing() && !self.waiting() {
                    250
                } else {
                    40
                },
            ))
        }
        changed && visible
    }
    fn record(&mut self, won: bool, outcome: &str) {
        if self.failed {
            return;
        }
        self.failed = !won;
        self.attempts += 1;
        self.wins += u32::from(won);
        self.streak = if won { self.streak + 1 } else { 0 };
        if self.results.len() == 10 {
            self.results.pop_front();
        }
        self.results.push_back(won);
        let before = self.score;
        let elapsed =
            self.paused.as_secs_f64() + self.started.map_or(0., |t| t.elapsed().as_secs_f64());
        self.seconds = elapsed as u64;
        self.score.record(
            self.current.as_ref().unwrap().rating,
            won,
            elapsed,
            self.target as f64,
        );
        self.feedback = format!(
            "{} · {:+} rating · +{} XP",
            if won { "Resolvido!" } else { "Tente novamente" },
            self.score.rating - before.rating,
            self.score.xp - before.xp
        );
        if won && self.auto_next {
            self.advance = Some(Instant::now() + Duration::from_millis(1500));
        }
        if self.fixture {
            return;
        }
        let score = self.score;
        let p = self.current.as_ref().unwrap();
        let attempt = puzzles::Attempt {
            id: p.id.clone(),
            difficulty: p.rating,
            outcome: outcome.into(),
            seconds: self.seconds,
            delta: score.rating - before.rating,
            xp: score.xp - before.xp,
            date: String::new(),
        };
        self.save = Some(thread::spawn(move || {
            puzzles::record(database()?.parent().unwrap(), score, &attempt)
        }));
    }
    pub fn replay(&mut self) {
        self.advance = None;
        self.motion.clear();
        for (position, m) in &self.playback {
            self.motion
                .push(position, *m, false, 0.58, Some(move_sound(*m)));
        }
    }
    pub fn reveal(&mut self) {
        self.motion.clear();
        self.motion.cue = Some(Sound::Hint);
        self.hint = 0;
        self.wrong = None;
        self.record(false, "Solução");
        self.selected = None;
        self.promotion = None;
        let p = self.current.as_mut().unwrap();
        let mut moves = Vec::new();
        while let Some(m) = p.line.pop() {
            moves.push(shakmaty::san::San::from_move(&p.position, m).to_string());
            p.position.play_unchecked(m);
            p.last = m;
            self.playback.push((p.position.clone(), m));
            self.motion
                .push(&p.position, m, false, 0.46, Some(move_sound(m)));
        }
        self.feedback = format!("Solução · {}", moves.join(" "));
    }
    pub fn click(&mut self, index: usize, role: Option<Role>) {
        if self.promotion.is_some() && role.is_none() {
            return;
        }
        let Some(p) = self.current.as_mut() else {
            return;
        };
        if p.line.is_empty() {
            return;
        }
        self.motion.clear();
        if let Some(from) = self.selected {
            let legal = p.position.legal_moves();
            if let Some(m) = legal.into_iter().find(|&m| {
                crate::review_data::squares(m) == (from, index)
                    && (role.is_none() || m.promotion() == role)
            }) {
                if m.promotion().is_some() && role.is_none() {
                    self.promotion = Some(index);
                    return;
                }
                self.promotion = None;
                self.selected = None;
                self.hint = 0;
                self.wrong = None;
                let mut after = p.position.clone();
                after.play_unchecked(m);
                if !p.attempt(m) {
                    self.motion.cue = Some(Sound::Wrong);
                    self.wrong = Some(index);
                    if self.failed {
                        self.feedback = "Lance incorreto. Tente novamente.".into()
                    } else {
                        self.record(false, "Erro")
                    }
                } else if p.line.is_empty() {
                    self.playback.push((after.clone(), m));
                    self.motion.push(
                        &after,
                        m,
                        false,
                        0.18,
                        Some(if self.failed {
                            Sound::Correct
                        } else {
                            Sound::Solved
                        }),
                    );
                    if self.failed {
                        self.feedback = "Concluído após tentativa".into()
                    } else {
                        self.record(true, "Acerto")
                    }
                } else {
                    self.playback.push((after.clone(), m));
                    self.playback.push((p.position.clone(), p.last));
                    self.motion
                        .push(&after, m, false, 0.19, Some(Sound::Correct));
                    self.motion
                        .push(&p.position, p.last, false, 0.18, Some(move_sound(p.last)));
                    self.feedback = "Correto! Continue.".into()
                }
                return;
            }
        }
        self.wrong = None;
        self.selected = (self.selected != Some(index)
            && p.position
                .board()
                .color_at(Square::new((index ^ 56) as u32))
                == Some(p.position.turn()))
        .then_some(index);
    }
}

fn move_sound(m: shakmaty::Move) -> Sound {
    if m.is_capture() {
        Sound::Capture
    } else {
        Sound::Move
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn play(t: &mut Training, from: Square, to: Square) {
        t.click(from.to_usize() ^ 56, None);
        t.click(to.to_usize() ^ 56, None);
    }
    #[test]
    fn progressive_help_counts_once() {
        let mut t = Training::fixture();
        t.help();
        assert_eq!(t.selected, Some(5));
        t.help();
        assert_eq!(t.hint, 2);
        t.click(3, None);
        assert_eq!(t.hint, 0);
        t.reveal();
        assert_eq!(t.score.tries, 1);
        assert_eq!(t.score.xp, 0);
    }
    #[test]
    fn wrong_move_retries_without_scoring_twice() {
        let mut t = Training::fixture();
        play(&mut t, Square::F8, Square::E8);
        assert!(t.failed);
        assert_eq!(t.score.tries, 1);
        assert_eq!(t.current.as_ref().unwrap().line.len(), 3);
        play(&mut t, Square::F8, Square::D8);
        play(&mut t, Square::F6, Square::D8);
        assert!(t.current.as_ref().unwrap().line.is_empty());
        assert_eq!(t.score.tries, 1);
        assert_eq!(t.score.xp, 0);
        assert_eq!((t.wins, t.attempts, t.streak), (0, 1, 0));
    }
    #[test]
    fn success_and_reveal_score_once() {
        let mut t = Training::fixture();
        play(&mut t, Square::F8, Square::D8);
        assert_eq!(t.score.tries, 0);
        play(&mut t, Square::F6, Square::D8);
        assert_eq!(t.score.tries, 1);
        assert!(t.score.xp >= 100);
        t.replay();
        assert_eq!(t.playback.len(), 3);
        assert_eq!(t.score.tries, 1);
        assert!(t.motion.tick(0., true, false));
        assert_eq!(t.motion.cue.take(), Some(Sound::Move));
        t.motion.tick(0.6, true, false);
        assert_eq!(t.motion.cue.take(), Some(Sound::Capture));
        assert_eq!((t.wins, t.attempts, t.streak), (1, 1, 1));
        let mut t = Training::fixture();
        t.reveal();
        assert!(t.failed);
        assert_eq!(t.score.tries, 1);
        assert!(t.current.unwrap().line.is_empty());
    }
}
