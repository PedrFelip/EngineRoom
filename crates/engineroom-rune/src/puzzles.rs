//! State and effects for a local training session. Import and play run independently.
use crate::audio::Sound;
use engineroom_backend::host::puzzles::{
    self, Daily, History, Level, Overview, Progress, Puzzle, Recent, Result, Score,
};
use shakmaty::{Position, Role, Square};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};

type Loaded = ((usize, bool), (Score, Recent));
/// Wakes the page when a new day may have started.
const NEW_DAY: rune::WakeKey = rune::WakeKey::new(0x7075_7a7a);
pub const GOALS: [u32; 4] = [5, 10, 20, 30];
type Job<T> = Option<JoinHandle<Result<T>>>;
fn database() -> Result<PathBuf> {
    let dir = crate::desktop_paths::data_dir()?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("puzzles.sqlite3"))
}
fn unix_time() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
fn joined<T>(job: JoinHandle<Result<T>>) -> Result<T> {
    job.join()
        .unwrap_or_else(|_| Err("Falha na tarefa de puzzles".into()))
}
fn finished<T>(job: &mut Job<T>) -> Option<Result<T>> {
    if !job.as_ref()?.is_finished() {
        return None;
    }
    job.take().map(joined)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Home,
    Training,
    History,
    Library,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Adaptive,
    Daily,
}

/// Everything that belongs to one puzzle on the board. Each mode keeps its own.
#[derive(Default)]
pub struct Round {
    /// Where the player starts and every move since, for the replay.
    start: shakmaty::Chess,
    played: Vec<shakmaty::Move>,
    pub motion: crate::puzzle_motion::Motion,
    pub hint: u8,
    pub wrong: Option<usize>,
    pub current: Option<Puzzle>,
    pub selected: Option<usize>,
    pub promotion: Option<usize>,
    pub flipped: bool,
    paused: Duration,
    started: Option<Instant>,
    pub feedback: String,
    /// Level or goal reached with this puzzle.
    pub notice: String,
    pub failed: bool,
    /// The daily puzzle was already recorded, so this round never scores.
    pub practice: bool,
    pub seconds: u64,
    pub target: u64,
    /// Day of a daily puzzle.
    day: Option<i64>,
}
impl Round {
    fn new(p: Puzzle, day: Option<i64>) -> Self {
        let mut round = Self {
            flipped: p.position.turn().is_black(),
            target: 15 * p.line.len().div_ceil(2) as u64,
            day,
            start: p.position.clone(),
            current: Some(p),
            ..Default::default()
        };
        round.enter();
        round
    }
    /// Shows the opponent's move again, until the player starts.
    fn enter(&mut self) {
        if self.started.is_none()
            && self.paused.is_zero()
            && self.played.is_empty()
            && let Some(p) = &self.current
        {
            self.motion.clear();
            self.motion
                .push(&p.position, p.last, true, 0.22, Some(move_sound(p.last)));
        }
    }
    fn pause(&mut self) {
        if let Some(start) = self.started.take() {
            self.paused += start.elapsed();
        }
    }
    pub fn done(&self) -> bool {
        self.current.as_ref().is_some_and(|p| p.line.is_empty())
    }
    pub fn hint_squares(&self) -> Option<(usize, usize)> {
        let p = self.current.as_ref()?;
        Some(crate::review_data::squares(*p.line.last()?))
    }
}

#[derive(Default)]
pub struct Training {
    pub screen: Screen,
    pub mode: Mode,
    pub round: Round,
    /// The round of the other mode.
    parked: Round,
    pub overview: Option<Overview>,
    overview_job: Job<Overview>,
    /// Something changed while `overview_job` was reading.
    stale: bool,
    pub page: usize,
    pub history: Vec<puzzles::Attempt>,
    history_job: Job<Vec<puzzles::Attempt>>,
    pub auto_next: bool,
    advance: Option<Instant>,
    pub attempts: u32,
    pub wins: u32,
    pub streak: u32,
    pub results: std::collections::VecDeque<bool>,
    pub total: usize,
    pub starter: bool,
    fixture: bool,
    recent: Recent,
    pub score: Score,
    pub status: String,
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
    pub fn training(&self) -> bool {
        self.screen == Screen::Training
    }
    pub fn home(&mut self) {
        self.advance = None;
        self.round.pause();
        self.screen = Screen::Home;
    }
    fn switch(&mut self, mode: Mode) {
        if self.mode != mode {
            self.advance = None;
            self.round.pause();
            std::mem::swap(&mut self.round, &mut self.parked);
            self.mode = mode;
        }
    }
    /// The adaptive round, on screen or not.
    fn adaptive(&mut self) -> &mut Round {
        match self.mode {
            Mode::Adaptive => &mut self.round,
            Mode::Daily => &mut self.parked,
        }
    }
    pub fn has_adaptive_in_progress(&self) -> bool {
        let round = match self.mode {
            Mode::Adaptive => &self.round,
            Mode::Daily => &self.parked,
        };
        !round.done() && (round.started.is_some() || !round.paused.is_zero())
    }
    /// Resumes the adaptive puzzle, or brings a new one after a finished round.
    pub fn open_adaptive(&mut self) {
        self.switch(Mode::Adaptive);
        self.screen = Screen::Training;
        if self.round.current.is_none() || self.round.done() {
            // A pending save only delays it.
            self.advance = Some(Instant::now());
        } else {
            self.round.enter();
        }
    }
    pub fn open_daily(&mut self) {
        let Some((today, daily)) = self
            .overview
            .as_ref()
            .and_then(|o| Some((o.today, o.daily.clone()?)))
        else {
            return;
        };
        self.switch(Mode::Daily);
        self.screen = Screen::Training;
        if self.round.day == Some(today) {
            self.round.enter();
            return;
        }
        self.recent.push(&daily.puzzle.id);
        self.round = Round::new(daily.puzzle, Some(today));
        if daily.result.is_some() {
            self.round.failed = true;
            self.round.practice = true;
            self.round.feedback = "Resultado de hoje já registrado. Esta rodada não pontua.".into();
        }
    }
    /// Keyboard commands of the visible screen. Returns whether the key was used.
    pub fn key(&mut self, key: &rune::Key, reduced_motion: bool) -> bool {
        let letter = match key {
            rune::Key::Text(text) => text.to_lowercase(),
            rune::Key::Escape => "esc".into(),
            rune::Key::Enter => "enter".into(),
            _ => return false,
        };
        let done = self.round.done();
        let playing = self.round.current.is_some() && !done;
        match (self.screen, letter.as_str()) {
            (Screen::Home, "1" | "enter") => self.open_adaptive(),
            (Screen::Home, "2") => self.open_daily(),
            (Screen::History | Screen::Library, "esc") => self.home(),
            (Screen::Training, letter) => {
                if let Some(index) = self.round.promotion {
                    match letter {
                        "1" => self.click(index, Some(Role::Queen)),
                        "2" => self.click(index, Some(Role::Rook)),
                        "3" => self.click(index, Some(Role::Bishop)),
                        "4" => self.click(index, Some(Role::Knight)),
                        "esc" => {
                            self.round.promotion = None;
                            self.round.selected = None;
                        }
                        _ => return false,
                    }
                    return true;
                }
                match letter {
                    "h" if playing => self.help(),
                    "s" if playing => self.reveal(),
                    "n" if done => self.open_adaptive(),
                    "r" if done && !reduced_motion => self.replay(),
                    "f" => self.round.flipped = !self.round.flipped,
                    "a" if self.mode == Mode::Adaptive => self.toggle_auto(),
                    "esc" if self.round.selected.is_some() => self.round.selected = None,
                    "esc" => self.home(),
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }
    /// Queues a write after any pending one, so the last score always wins.
    fn store(&mut self, work: impl FnOnce(&Path) -> Result<()> + Send + 'static) {
        if self.fixture {
            return;
        }
        let before = self.save.take();
        self.save = Some(thread::spawn(move || {
            let before = before.map_or(Ok(()), joined);
            work(database()?.parent().unwrap())?;
            before
        }));
    }
    pub fn set_goal(&mut self, solves: u32) {
        let Some(o) = &mut self.overview else { return };
        o.goal = solves;
        // Drop a reading that started with the previous goal.
        self.stale = true;
        self.store(move |dir| puzzles::set_goal(dir, solves));
    }
    fn refresh(&mut self) {
        if self.fixture {
            return;
        }
        if self.overview_job.is_some() {
            self.stale = true;
            return;
        }
        self.stale = false;
        let history = self
            .overview
            .as_ref()
            .map_or_else(History::default, |o| o.history);
        self.overview_job = Some(thread::spawn(move || {
            let library = database()?;
            puzzles::overview(&library, library.parent().unwrap(), history)
        }));
    }
    fn receive(&mut self, new: Overview) {
        if self.overview.as_ref().is_some_and(|old| {
            old.today == new.today
                && old.goal == new.goal
                && old.progress.solved_today < new.goal
                && new.progress.solved_today >= new.goal
        }) {
            self.notify("Meta diária concluída!");
        }
        self.overview = Some(new);
    }
    fn notify(&mut self, text: &str) {
        if !self.round.notice.is_empty() {
            self.round.notice.push_str(" · ");
        }
        self.round.notice.push_str(text);
    }
    pub fn show_history(&mut self, page: usize) {
        if self.history_job.is_some() || self.save.is_some() {
            return;
        }
        self.advance = None;
        self.screen = Screen::History;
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
    pub fn help(&mut self) {
        let Some((from, to)) = self.round.hint_squares() else {
            return;
        };
        if self.round.hint >= 2 {
            return;
        }
        self.round.motion.clear();
        self.round.motion.cue = Some(Sound::Hint);
        self.round.hint += 1;
        self.round.wrong = None;
        self.record(false, "Dica");
        self.round.selected = Some(from);
        self.round.feedback = if self.round.hint == 1 {
            format!("Mova a peça de {}.", Square::new((from ^ 56) as u32))
        } else {
            format!(
                "Jogue de {} para {}.",
                Square::new((from ^ 56) as u32),
                Square::new((to ^ 56) as u32)
            )
        };
    }
    pub fn show_library(&mut self) {
        self.advance = None;
        self.screen = Screen::Library;
    }
    pub fn fixture() -> Self {
        let puzzle = Puzzle::parse(
            "0000D".into(),
            1460,
            "advantage endgame short".into(),
            "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
            "d3d6 f8d8 d6d8 f6d8",
        )
        .unwrap();
        Self {
            round: Round::new(puzzle.clone(), None),
            overview: Some(Overview {
                today: 1,
                date: "21/12".into(),
                until: i64::MAX,
                goal: puzzles::DEFAULT_GOAL,
                progress: Progress::default(),
                history: History::default(),
                daily: Some(Daily {
                    puzzle,
                    result: None,
                }),
            }),
            fixture: true,
            initialized: true,
            total: 100_000,
            starter: true,
            ..Default::default()
        }
    }
    /// The hub after a few weeks of training.
    pub fn fixture_with_progress() -> Self {
        let mut t = Self::fixture();
        t.score = Score {
            rating: 1684,
            xp: 9_340,
            tries: 96,
        };
        let o = t.overview.as_mut().unwrap();
        o.progress = Progress {
            solved_today: 7,
            days: 5,
            best_days: 12,
            best_streak: 14,
            best_day: 23,
            best_rating: Some(1712),
            hardest: Some(1935),
        };
        o.daily.as_mut().unwrap().result = Some(("Acerto".into(), 12));
        t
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
        if self.waiting() {
            return;
        }
        self.advance = None;
        if self.total == 0 {
            return;
        }
        let mut recent = self.recent.newest(self.total.saturating_sub(1));
        if self.total > 1
            && let Some(daily) = self.overview.as_ref().and_then(|o| o.daily.as_ref())
        {
            recent.push(&daily.puzzle.id);
        }
        let rating = self.score.rating;
        self.fetch = Some(thread::spawn(move || {
            puzzles::next(&database()?, rating, &recent)
        }));
    }
    fn present(&mut self, p: Puzzle) {
        self.advance = None;
        self.recent.push(&p.id);
        *self.adaptive() = Round::new(p, None);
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
                    self.refresh();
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
            self.refresh();
            changed = true;
        }
        if let Some(result) = finished(&mut self.import) {
            self.status = match result {
                Ok(Some(n)) => {
                    self.starter = self.automatic;
                    self.total = n;
                    if self.adaptive().current.is_some() {
                        self.refresh();
                    } else {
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
        if let Some(result) = finished(&mut self.overview_job) {
            if self.stale {
                // A pending save refreshes once it is written.
                if self.save.is_none() {
                    self.refresh();
                }
            } else {
                match result {
                    Ok(overview) => self.receive(overview),
                    Err(e) => {
                        self.status = format!("Erro ao ler progresso: {e}");
                        if let Some(o) = &mut self.overview {
                            o.until = unix_time() + 60;
                        }
                    }
                }
            }
            changed = true;
        }
        if visible
            && !self.fixture
            && self.overview_job.is_none()
            && let Some(o) = &self.overview
        {
            let left = o.until - unix_time();
            if left <= 0 {
                self.refresh();
            } else {
                // Short waits also notice a new day after the computer sleeps.
                tx.wake_after_key(NEW_DAY, Duration::from_secs(left.min(60) as u64));
            }
        }
        let training = visible && self.training();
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
        let round = &mut self.round;
        if training
            && !round.motion.frame().is_some_and(|step| step.entering)
            && round.current.is_some()
            && !round.done()
            && !round.failed
        {
            let seconds =
                (round.paused + round.started.get_or_insert_with(Instant::now).elapsed()).as_secs();
            changed |= seconds != round.seconds;
            round.seconds = seconds;
            tx.wake_after(Duration::from_millis(250));
        }
        if !training {
            round.pause();
        }
        if self.busy()
            || self.waiting()
            || self.history_job.is_some()
            || self.overview_job.is_some()
        {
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
        if self.round.failed {
            return;
        }
        self.round.failed = !won;
        self.attempts += 1;
        self.wins += u32::from(won);
        self.streak = if won { self.streak + 1 } else { 0 };
        if self.results.len() == 10 {
            self.results.pop_front();
        }
        self.results.push_back(won);
        let before = self.score;
        let elapsed = self.round.paused.as_secs_f64()
            + self.round.started.map_or(0., |t| t.elapsed().as_secs_f64());
        self.round.seconds = elapsed as u64;
        self.score.record(
            self.round.current.as_ref().unwrap().rating,
            won,
            elapsed,
            self.round.target as f64,
        );
        self.round.feedback = format!(
            "{} · {:+} rating · +{} XP",
            if won { "Resolvido!" } else { "Tente novamente" },
            self.score.rating - before.rating,
            self.score.xp - before.xp
        );
        if won && self.auto_next && self.mode == Mode::Adaptive {
            self.advance = Some(Instant::now() + Duration::from_millis(1500));
        }
        let level = Level::of(self.score.xp).number;
        if level > Level::of(before.xp).number {
            self.notify(&format!("Nível {level} alcançado!"));
        }
        let score = self.score;
        let p = self.round.current.as_ref().unwrap();
        let attempt = puzzles::Attempt {
            id: p.id.clone(),
            difficulty: p.rating,
            outcome: outcome.into(),
            seconds: self.round.seconds,
            delta: score.rating - before.rating,
            xp: score.xp - before.xp,
            date: String::new(),
        };
        let day = self.round.day;
        self.store(move |dir| puzzles::record(dir, score, &attempt, day));
    }
    pub fn replay(&mut self) {
        self.advance = None;
        let round = &mut self.round;
        round.motion.clear();
        let mut position = round.start.clone();
        for &m in &round.played {
            position.play_unchecked(m);
            round
                .motion
                .push(&position, m, false, 0.58, Some(move_sound(m)));
        }
    }
    pub fn reveal(&mut self) {
        self.round.motion.clear();
        self.round.motion.cue = Some(Sound::Hint);
        self.round.hint = 0;
        self.round.wrong = None;
        self.record(false, "Solução");
        self.round.selected = None;
        self.round.promotion = None;
        let p = self.round.current.as_mut().unwrap();
        let mut moves = Vec::new();
        while let Some(m) = p.line.pop() {
            moves.push(shakmaty::san::San::from_move(&p.position, m).to_string());
            p.position.play_unchecked(m);
            p.last = m;
            self.round.played.push(m);
            self.round
                .motion
                .push(&p.position, m, false, 0.46, Some(move_sound(m)));
        }
        self.round.feedback = format!("Solução · {}", moves.join(" "));
    }
    pub fn click(&mut self, index: usize, role: Option<Role>) {
        if self.round.promotion.is_some() && role.is_none() {
            return;
        }
        let Some(p) = self.round.current.as_mut() else {
            return;
        };
        if p.line.is_empty() {
            return;
        }
        self.round.motion.clear();
        if let Some(from) = self.round.selected {
            let legal = p.position.legal_moves();
            if let Some(m) = legal.into_iter().find(|&m| {
                crate::review_data::squares(m) == (from, index)
                    && (role.is_none() || m.promotion() == role)
            }) {
                if m.promotion().is_some() && role.is_none() {
                    self.round.promotion = Some(index);
                    return;
                }
                self.round.promotion = None;
                self.round.selected = None;
                self.round.hint = 0;
                self.round.wrong = None;
                let mut after = p.position.clone();
                after.play_unchecked(m);
                if !p.attempt(m) {
                    self.round.motion.cue = Some(Sound::Wrong);
                    self.round.wrong = Some(index);
                    if self.round.failed {
                        self.round.feedback = "Lance incorreto. Tente novamente.".into()
                    } else {
                        self.record(false, "Erro")
                    }
                } else if p.line.is_empty() {
                    self.round.played.push(m);
                    self.round.motion.push(
                        &after,
                        m,
                        false,
                        0.18,
                        Some(if self.round.failed {
                            Sound::Correct
                        } else {
                            Sound::Solved
                        }),
                    );
                    if self.round.failed {
                        self.round.feedback = "Concluído após tentativa".into()
                    } else {
                        self.record(true, "Acerto")
                    }
                } else {
                    self.round.played.push(m);
                    self.round.played.push(p.last);
                    self.round
                        .motion
                        .push(&after, m, false, 0.19, Some(Sound::Correct));
                    self.round.motion.push(
                        &p.position,
                        p.last,
                        false,
                        0.18,
                        Some(move_sound(p.last)),
                    );
                    self.round.feedback = "Correto! Continue.".into()
                }
                return;
            }
        }
        self.round.wrong = None;
        self.round.selected = (self.round.selected != Some(index)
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
        assert_eq!(t.round.selected, Some(5));
        t.help();
        assert_eq!(t.round.hint, 2);
        t.click(3, None);
        assert_eq!(t.round.hint, 0);
        t.reveal();
        assert_eq!(t.score.tries, 1);
        assert_eq!(t.score.xp, 0);
    }
    #[test]
    fn wrong_move_retries_without_scoring_twice() {
        let mut t = Training::fixture();
        play(&mut t, Square::F8, Square::E8);
        assert!(t.round.failed);
        assert_eq!(t.score.tries, 1);
        assert_eq!(t.round.current.as_ref().unwrap().line.len(), 3);
        play(&mut t, Square::F8, Square::D8);
        play(&mut t, Square::F6, Square::D8);
        assert!(t.round.current.as_ref().unwrap().line.is_empty());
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
        assert_eq!(t.round.played.len(), 3);
        assert_eq!(t.score.tries, 1);
        assert!(t.round.motion.tick(0., true, false));
        assert_eq!(t.round.motion.cue.take(), Some(Sound::Move));
        t.round.motion.tick(0.6, true, false);
        assert_eq!(t.round.motion.cue.take(), Some(Sound::Capture));
        assert_eq!((t.wins, t.attempts, t.streak), (1, 1, 1));
        let mut t = Training::fixture();
        t.reveal();
        assert!(t.round.failed);
        assert_eq!(t.score.tries, 1);
        assert!(t.round.current.unwrap().line.is_empty());
    }
    #[test]
    fn each_mode_keeps_its_own_round() {
        let mut t = Training::fixture();
        t.open_adaptive();
        play(&mut t, Square::F8, Square::D8);
        t.round.seconds = 9;
        t.home();
        t.open_daily();
        assert_eq!(t.mode, Mode::Daily);
        assert_eq!(t.round.current.as_ref().unwrap().line.len(), 3);
        play(&mut t, Square::F8, Square::E8);
        assert!(t.round.failed);
        t.home();
        t.open_adaptive();
        assert_eq!(t.round.seconds, 9);
        assert_eq!(t.round.current.as_ref().unwrap().line.len(), 1);
        t.open_daily();
        assert!(t.round.failed, "leaving does not reset the daily attempt");
        assert_eq!(t.score.tries, 1);
        // A new day brings a new round.
        t.overview.as_mut().unwrap().today = 2;
        t.open_daily();
        assert!(!t.round.failed);
        assert_eq!(t.round.day, Some(2));
    }
    #[test]
    fn a_new_adaptive_puzzle_never_replaces_the_daily_board() {
        let mut t = Training::fixture();
        t.open_daily();
        let p = t.round.current.clone().unwrap();
        t.present(Puzzle {
            id: "novo".into(),
            ..p
        });
        assert_eq!(t.round.current.as_ref().unwrap().id, "0000D");
        t.open_adaptive();
        assert_eq!(t.round.current.as_ref().unwrap().id, "novo");
    }
    #[test]
    fn a_recorded_daily_puzzle_does_not_score_again() {
        let mut t = Training::fixture_with_progress();
        let before = (t.score.rating, t.score.xp, t.score.tries);
        t.open_daily();
        assert!(t.round.practice);
        play(&mut t, Square::F8, Square::D8);
        play(&mut t, Square::F6, Square::D8);
        assert!(t.round.done());
        assert_eq!((t.score.rating, t.score.xp, t.score.tries), before);
        assert_eq!((t.attempts, t.streak), (0, 0));
    }
    #[test]
    fn goal_and_level_are_announced_once() {
        let mut t = Training::fixture();
        t.score.xp = 450;
        t.open_adaptive();
        play(&mut t, Square::F8, Square::D8);
        play(&mut t, Square::F6, Square::D8);
        assert_eq!(t.round.notice, "Nível 2 alcançado!");
        let mut now = t.overview.clone().unwrap();
        now.progress.solved_today = now.goal;
        t.receive(now.clone());
        assert_eq!(
            t.round.notice,
            "Nível 2 alcançado! · Meta diária concluída!"
        );
        t.round.notice.clear();
        now.progress.solved_today += 1;
        t.receive(now.clone());
        // Lowering the goal below today's solves is not an achievement.
        now.goal = 5;
        t.receive(now);
        assert!(t.round.notice.is_empty());
    }
    #[test]
    fn keys_follow_the_visible_screen() {
        let text = |c: &str| rune::Key::Text(c.into());
        let mut t = Training::fixture();
        assert!(!t.key(&text("h"), false), "no puzzle commands on the hub");
        assert!(t.key(&rune::Key::Enter, false));
        assert!(t.training() && t.mode == Mode::Adaptive);
        assert!(!t.key(&text("n"), false), "cannot skip an open puzzle");
        assert!(t.key(&text("H"), false));
        assert_eq!(t.round.hint, 1);
        assert!(t.key(&rune::Key::Escape, false), "clears the selection");
        assert!(t.training() && t.round.selected.is_none());
        assert!(t.key(&text("s"), false));
        assert!(t.round.done());
        assert!(!t.key(&text("r"), true), "no replay with reduced motion");
        assert!(t.key(&text("r"), false));
        assert!(t.key(&rune::Key::Escape, false));
        assert_eq!(t.screen, Screen::Home);
        assert!(t.key(&text("2"), false));
        assert_eq!(t.mode, Mode::Daily);
        assert!(!t.key(&text("a"), false), "auto advance is adaptive only");
        t.show_library();
        assert!(t.key(&rune::Key::Escape, false));
        assert_eq!(t.screen, Screen::Home);
    }
    #[test]
    fn promotion_accepts_keys_and_can_be_cancelled() {
        let mut t = Training::fixture();
        t.round = Round::new(
            Puzzle::parse(
                "p".into(),
                1500,
                String::new(),
                "7k/P7/8/8/8/8/8/K7 b - - 0 1",
                "h8h7 a7a8q",
            )
            .unwrap(),
            None,
        );
        t.open_adaptive();
        play(&mut t, Square::A7, Square::A8);
        assert!(t.round.promotion.is_some());
        assert!(!t.key(&rune::Key::Text("h".into()), false));
        t.key(&rune::Key::Escape, false);
        assert!(t.round.promotion.is_none() && t.training());
        play(&mut t, Square::A7, Square::A8);
        t.key(&rune::Key::Text("1".into()), false);
        assert!(t.round.done() && !t.round.failed);
    }
}
