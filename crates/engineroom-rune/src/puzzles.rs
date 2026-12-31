//! State of a training session.
//!
//! Disk and network work belongs to the backend: this module sends typed
//! commands and queries through its [`BackendHandle`] and applies the
//! [`PuzzleEvent`]s that come back. It never touches a file or a thread.
use crate::{audio::Sound, file_dialog::FileDialog};
use engineroom_backend::{
    puzzles::{
        self, Daily, History, Level, Loaded, Overview, Progress, Puzzle, Recent, Score,
        UpdateSource,
    },
    runtime::{BackendError, BackendHandle, Command, PuzzleEvent, Query, Service},
};
use shakmaty::{Position, Role, Square};
use std::time::{Duration, Instant, SystemTime};

/// Wakes the page when a new day may have started.
const NEW_DAY: rune::WakeKey = rune::WakeKey::new(0x7075_7a7a);
pub const GOALS: [u32; 4] = [5, 10, 20, 30];
fn unix_time() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Replacement of the library, from the file selection to the last event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Import {
    Picking,
    /// `automatic` is the silent refresh of the packaged selection.
    Running {
        automatic: bool,
    },
    Cancelling {
        automatic: bool,
    },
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
    /// One theme, for XP and the goal only.
    Topic,
}

/// Where keyboard focus goes after a change, so Enter never reaches a control
/// that merely took the place of the one in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Clear,
    Next,
}

/// Rating changes always show their sign.
pub fn signed(n: i32) -> String {
    if n < 0 {
        format!("−{}", n.unsigned_abs())
    } else {
        format!("+{n}")
    }
}

/// Everything that belongs to one puzzle on the board. Each mode keeps its own.
#[derive(Default)]
pub struct Round {
    /// Where the player starts and every move since, for the replay.
    start: shakmaty::Chess,
    played: puzzles::MoveLine,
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
    /// Rating change recorded for this puzzle.
    delta: Option<i32>,
    /// When the puzzle replaced another one under the pointer.
    arrived: Option<Instant>,
    /// The daily puzzle was already recorded, so this round never scores.
    pub practice: bool,
    pub seconds: u64,
    pub target: u64,
    /// Day of a daily puzzle.
    day: Option<i64>,
}
impl Round {
    pub(crate) fn new(p: Puzzle, day: Option<i64>) -> Self {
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
    /// Whether the player, not the side to move at the end, has the black pieces.
    pub fn plays_black(&self) -> bool {
        self.start.turn().is_black()
    }
    fn in_progress(&self) -> bool {
        self.current.is_some()
            && !self.done()
            && (self.failed || self.started.is_some() || !self.paused.is_zero())
    }
    /// The second press of a double click on "next" must not cost the new puzzle.
    fn settled(&self) -> bool {
        self.arrived
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(500))
    }
    pub fn done(&self) -> bool {
        self.current.as_ref().is_some_and(|p| p.line.is_empty())
    }
    pub fn hint_squares(&self) -> Option<(usize, usize)> {
        let p = self.current.as_ref()?;
        Some(crate::review_data::squares(*p.line.last()?))
    }
}

const PROGRESS_ERROR: &str = "Não foi possível ler o progresso dos puzzles.";

#[derive(Default)]
pub struct Training {
    pub screen: Screen,
    pub mode: Mode,
    pub round: Round,
    /// The rounds of the modes off screen, by [`Mode`].
    parked: [Round; 3],
    /// The theme of the [`Mode::Topic`] round.
    pub topic: Option<&'static str>,
    pub overview: Option<Overview>,
    /// The daily goal's menu.
    pub goal_open: bool,
    /// Whether the hub shows every record.
    pub records_open: bool,
    reading_overview: bool,
    retry_overview_at: Option<i64>,
    /// Something changed after the overview was requested.
    stale: bool,
    pub page: usize,
    pub history: Vec<puzzles::Attempt>,
    reading_history: bool,
    pub auto_next: bool,
    advance: Option<Instant>,
    pub attempts: u32,
    pub wins: u32,
    pub streak: u32,
    pub results: std::collections::VecDeque<bool>,
    pub total: usize,
    pub starter: bool,
    /// The packaged selection was loaded and not compared with the published one.
    starter_unchecked: bool,
    fixture: bool,
    recent: Recent,
    pub score: Score,
    pub status: String,
    /// The next puzzle or the attempts could not be read.
    pub fetch_error: Option<String>,
    pub history_error: Option<String>,
    pub focus: Option<Focus>,
    /// Set once, when the page is first shown.
    backend: Option<BackendHandle>,
    wake: Option<rune::Waker>,
    started: bool,
    loading: bool,
    fetching: bool,
    /// Writes not acknowledged yet.
    saving: usize,
    import: Option<Import>,
    dialog: Option<FileDialog>,
}
impl Training {
    pub fn training(&self) -> bool {
        self.screen == Screen::Training
    }
    pub fn home(&mut self) {
        self.advance = None;
        self.round.pause();
        self.screen = Screen::Home;
        self.focus = Some(Focus::Clear);
    }
    fn switch(&mut self, mode: Mode) {
        if self.mode != mode {
            self.advance = None;
            self.round.pause();
            self.fetch_error = None;
            std::mem::swap(&mut self.round, &mut self.parked[self.mode as usize]);
            self.mode = mode;
            std::mem::swap(&mut self.round, &mut self.parked[mode as usize]);
        }
    }
    /// The round of `mode`, on screen or not.
    fn round_of(&mut self, mode: Mode) -> &mut Round {
        if self.mode == mode {
            &mut self.round
        } else {
            &mut self.parked[mode as usize]
        }
    }
    pub fn in_progress(&self, mode: Mode) -> bool {
        let round = if self.mode == mode {
            &self.round
        } else {
            &self.parked[mode as usize]
        };
        // An old daily round is replaced, not resumed.
        round.in_progress()
            && (mode != Mode::Daily || round.day == self.overview.as_ref().map(|o| o.today))
    }
    /// Resumes the adaptive puzzle, or brings a new one after a finished round.
    pub fn open_adaptive(&mut self) {
        self.switch(Mode::Adaptive);
        self.resume();
    }
    /// Trains one theme, resuming its puzzle if there is one.
    pub fn open_topic(&mut self, topic: &'static str) {
        self.switch(Mode::Topic);
        if self.topic != Some(topic) {
            self.topic = Some(topic);
            self.round = Round::default();
        }
        self.resume();
    }
    /// The puzzle after this one: the same theme, or adaptive training.
    pub fn open_next(&mut self) {
        match (self.mode, self.topic) {
            (Mode::Topic, Some(topic)) => self.open_topic(topic),
            _ => self.open_adaptive(),
        }
    }
    fn resume(&mut self) {
        self.screen = Screen::Training;
        self.focus = Some(Focus::Clear);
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
        self.focus = Some(Focus::Clear);
        if self.round.day == Some(today) {
            self.round.enter();
            return;
        }
        self.recent.push(&daily.puzzle.id);
        self.round = Round::new(daily.puzzle, Some(today));
        if daily.result.is_some() {
            self.practice();
        }
    }
    fn practice(&mut self) {
        self.round.failed = true;
        self.round.practice = true;
        self.round.feedback = "Resultado de hoje já registrado. Esta rodada não pontua.".into();
    }
    /// Plays the recorded daily puzzle again, without scoring.
    pub fn retry_daily(&mut self) {
        if self.mode != Mode::Daily || !self.round.done() {
            return;
        }
        let day = self.round.day;
        if let Some(daily) = self.overview.as_ref().and_then(|o| o.daily.clone()) {
            self.round = Round::new(daily.puzzle, day);
            self.practice();
            self.focus = Some(Focus::Clear);
        }
    }
    /// Keyboard commands of the visible screen. Returns whether the key was used.
    pub fn key(&mut self, key: &rune::Key, reduced_motion: bool) -> bool {
        let letter = match key {
            rune::Key::Text(text) => text.to_ascii_uppercase(),
            rune::Key::Escape => crate::shortcuts::ESC.into(),
            rune::Key::Enter => "Enter".into(),
            _ => return false,
        };
        let done = self.round.done();
        let playing = self.round.current.is_some() && !done;
        match (self.screen, letter.as_str()) {
            (Screen::Home, "1" | "Enter") => self.open_adaptive(),
            (Screen::Home, "2") => self.open_daily(),
            (Screen::History | Screen::Library, crate::shortcuts::ESC) => self.home(),
            (Screen::Training, letter) => {
                if let Some(index) = self.round.promotion {
                    if letter == crate::shortcuts::ESC {
                        self.round.promotion = None;
                        self.round.selected = None;
                    } else if let Some(role) = crate::shortcuts::promotion(letter) {
                        self.click(index, Some(role));
                    } else {
                        return false;
                    }
                    return true;
                }
                match letter {
                    crate::shortcuts::HINT if playing => self.help(),
                    crate::shortcuts::SOLUTION if playing => self.reveal(),
                    crate::shortcuts::NEXT | "Enter" if done || self.fetch_error.is_some() => {
                        self.open_next()
                    }
                    crate::shortcuts::REPLAY if done && !reduced_motion => self.replay(),
                    crate::shortcuts::FLIP => self.round.flipped = !self.round.flipped,
                    crate::shortcuts::AUTO if self.mode != Mode::Daily => self.toggle_auto(),
                    crate::shortcuts::ESC if self.round.selected.is_some() => {
                        self.round.selected = None
                    }
                    crate::shortcuts::ESC => self.home(),
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }
    pub fn started(&self) -> bool {
        self.started
    }
    /// Connects the session to the backend and loads the library.
    pub fn start(&mut self, backend: BackendHandle, wake: Option<rune::Waker>) {
        self.started = true;
        self.backend = Some(backend);
        self.wake = wake;
        self.status.clear();
        self.load();
    }
    /// There is no backend yet. Returns whether the message changed.
    pub fn unavailable(&mut self, error: &str) -> bool {
        let changed = self.status != error;
        if changed {
            self.status = error.into();
        }
        changed
    }
    fn send(&self, command: Command) -> Result<(), BackendError> {
        self.backend
            .as_ref()
            .ok_or(BackendError::Unavailable(Service::Puzzles))?
            .send(command)
    }
    fn query(&self, query: Query) -> Result<(), BackendError> {
        self.backend
            .as_ref()
            .ok_or(BackendError::Unavailable(Service::Puzzles))?
            .query(query)
    }
    pub fn retry_library(&mut self) {
        if self.started && self.unread() && !self.reading_overview {
            if self.retry_overview_at.is_some() {
                self.refresh();
            } else {
                self.status.clear();
                self.load();
            }
        }
    }
    fn load_failed(&mut self) {
        self.status = "Não foi possível abrir a biblioteca de puzzles.".into();
    }
    fn load(&mut self) {
        match self.query(Query::LoadPuzzles) {
            Ok(()) => self.loading = true,
            Err(_) => self.load_failed(),
        }
    }
    /// The backend saves in submission order, so the last score always wins.
    fn store(&mut self, command: Command) {
        if self.fixture {
            return;
        }
        match self.send(command) {
            Ok(()) => self.saving += 1,
            Err(e) => self.save_failed(&e),
        }
    }
    fn save_failed(&mut self, error: &BackendError) {
        self.status = format!("Erro ao salvar progresso: {error}");
    }
    pub fn set_goal(&mut self, solves: u32) {
        let Some(o) = &mut self.overview else { return };
        o.goal = solves;
        // Drop a reading that started with the previous goal.
        self.stale = true;
        self.store(Command::SetPuzzleGoal(solves));
    }
    fn refresh(&mut self) {
        if self.fixture {
            return;
        }
        if self.reading_overview {
            self.stale = true;
            return;
        }
        self.stale = false;
        let history = self
            .overview
            .as_ref()
            .map_or_else(History::default, |o| o.history);
        match self.query(Query::PuzzleOverview(history)) {
            Ok(()) => self.reading_overview = true,
            Err(_) => self.overview_failed(),
        }
    }
    fn overview_failed(&mut self) {
        self.status = PROGRESS_ERROR.into();
        self.retry_overview_at = Some(unix_time() + 60);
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
        self.retry_overview_at = None;
        if self.status == PROGRESS_ERROR {
            self.status.clear();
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
        if self.loading_history() {
            return;
        }
        self.advance = None;
        self.screen = Screen::History;
        self.page = page;
        self.history.clear();
        self.history_error = None;
        if self.fixture {
            self.history = self.fixture_history();
            return;
        }
        match self.query(Query::PuzzleHistory { page }) {
            Ok(()) => self.reading_history = true,
            Err(e) => self.history_error = Some(e.to_string()),
        }
    }
    pub fn loading_history(&self) -> bool {
        self.reading_history || self.saving > 0
    }
    pub fn toggle_auto(&mut self) {
        self.auto_next = !self.auto_next;
        self.advance = None;
    }
    /// Pointer versions of the commands that cost rating.
    pub fn press_help(&mut self) {
        if self.round.settled() {
            self.help();
        }
    }
    pub fn press_reveal(&mut self) {
        if self.round.settled() {
            self.reveal();
        }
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
        let first = !self.round.failed;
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
        if first && let Some(delta) = self.round.delta {
            self.round
                .feedback
                .push_str(&format!(" Dica usada: {} de rating.", signed(delta)));
        }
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
                days: puzzles::RecentDays::new(),
                rating_before: 1500,
                topics: puzzles::Topics::ALL,
            }),
            fixture: true,
            started: true,
            total: 100_000,
            starter: true,
            ..Default::default()
        }
    }
    fn fixture_history(&self) -> Vec<puzzles::Attempt> {
        if self.score.tries == 0 {
            return Vec::new();
        }
        [
            ("Acerto", 1716, 12, 14, 130),
            ("Erro", 1702, 48, -13, 0),
            ("Dica", 1650, 168, -14, 0),
            ("Acerto", 1688, 9, 12, 142),
            ("Solução", 1935, 75, -9, 0),
        ]
        .into_iter()
        .enumerate()
        .map(
            |(i, (outcome, difficulty, seconds, delta, xp))| puzzles::Attempt {
                id: format!("0a24{i}"),
                difficulty,
                outcome: outcome.into(),
                seconds,
                delta,
                xp,
                date: format!("21/12/2026 14:{:02}", 46 - i),
            },
        )
        .collect()
    }
    /// A solve that reaches both the goal and a level.
    pub fn fixture_celebrating() -> Self {
        let mut t = Self::fixture_with_progress();
        t.open_adaptive();
        t.score.xp = 10_950;
        for square in [Square::F8, Square::D8, Square::F6, Square::D8] {
            t.click(square.to_usize() ^ 56, None);
        }
        let mut now = t.overview.clone().unwrap();
        now.progress.solved_today = now.goal;
        t.receive(now);
        t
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
        o.today = 31;
        o.rating_before = 1642;
        // (days ago, solves, rating at the end of the day)
        o.days = [
            (29, 6, 1650),
            (27, 9, 1661),
            (26, 3, 1648),
            (24, 8, 1655),
            (22, 12, 1670),
            (21, 5, 1662),
            (19, 7, 1659),
            (17, 10, 1676),
            (15, 4, 1668),
            (13, 11, 1690),
            (12, 8, 1701),
            (10, 6, 1712),
            (8, 2, 1689),
            (6, 6, 1674),
            (5, 10, 1681),
            (4, 12, 1698),
            (3, 4, 1677),
            (1, 11, 1691),
            (0, 7, 1684),
        ]
        .into_iter()
        .map(|(ago, solved, rating)| puzzles::Day {
            day: o.today - ago,
            solved,
            rating,
        })
        .collect();
        t
    }
    pub fn busy(&self) -> bool {
        self.loading || self.import.is_some()
    }
    /// Nothing could be read, and the status says why.
    pub fn unread(&self) -> bool {
        self.overview.is_none()
            && (self.retry_overview_at.is_some() || (!self.busy() && !self.status.is_empty()))
    }
    pub fn importing(&self) -> bool {
        self.import.is_some()
    }
    pub fn waiting(&self) -> bool {
        self.fetching || self.saving > 0
    }
    pub fn cancel(&mut self) {
        match self.import {
            Some(Import::Picking) => {
                // Dropping the worker closes the pending selection.
                self.dialog = None;
                self.import = None;
                self.status = "Seleção cancelada".into();
            }
            Some(Import::Running { automatic }) => {
                self.import = Some(Import::Cancelling { automatic });
                self.status = "Cancelando importação…".into();
                if let Err(e) = self.send(Command::CancelPuzzleUpdate) {
                    self.status = e.to_string();
                }
            }
            Some(Import::Cancelling { .. }) | None => {}
        }
    }
    pub fn update(&mut self, local: bool) {
        if self.busy() || self.fixture {
            return;
        }
        if local {
            self.pick();
        } else {
            self.status = "Consultando o Lichess…".into();
            self.replace_library(UpdateSource::Lichess);
        }
    }
    fn replace_library(&mut self, source: UpdateSource) {
        let automatic = source == UpdateSource::Starter;
        self.import = match self.send(Command::UpdatePuzzles(source)) {
            Ok(()) => Some(Import::Running { automatic }),
            Err(e) => {
                self.status = e.to_string();
                None
            }
        };
    }
    fn request_file(&mut self) -> Result<(), String> {
        if self.dialog.is_none() {
            let wake = self.wake.clone().ok_or("indisponível")?;
            self.dialog = Some(FileDialog::puzzles(move || wake()).map_err(|e| e.to_string())?);
        }
        let dialog = self.dialog.as_ref().ok_or("indisponível")?;
        dialog.request().map_err(|e| e.to_string())
    }
    fn pick(&mut self) {
        match self.request_file() {
            Ok(()) => {
                self.import = Some(Import::Picking);
                self.status = "Selecione o arquivo…".into();
            }
            Err(e) => self.status = format!("Seletor de arquivos: {e}"),
        }
    }
    fn poll_pick(&mut self) -> bool {
        let picks = self
            .dialog
            .as_ref()
            .map_or_else(Vec::new, |dialog| dialog.drain());
        let changed = !picks.is_empty();
        for pick in picks {
            self.import = None;
            match pick {
                Ok(Some(file)) => {
                    self.status = "Lendo o arquivo…".into();
                    self.replace_library(UpdateSource::File(file));
                }
                Ok(None) => self.status = "Seleção cancelada".into(),
                Err(e) => self.status = format!("Seletor de arquivos: {e}"),
            }
        }
        changed
    }
    pub fn next(&mut self) {
        if self.waiting() {
            return;
        }
        self.advance = None;
        self.fetch_error = None;
        if self.total == 0 {
            return;
        }
        if self.fixture {
            if let Some(daily) = self.overview.as_ref().and_then(|o| o.daily.clone()) {
                let mode = match self.mode {
                    Mode::Topic => Mode::Topic,
                    _ => Mode::Adaptive,
                };
                self.present(daily.puzzle, mode);
            }
            return;
        }
        let mut recent = self.recent.newest(self.total.saturating_sub(1));
        if self.total > 1
            && let Some(daily) = self.overview.as_ref().and_then(|o| o.daily.as_ref())
        {
            recent.push(&daily.puzzle.id);
        }
        let rating = self.score.rating;
        let topic = self.topic.filter(|_| self.mode == Mode::Topic);
        match self.query(Query::NextPuzzle {
            rating,
            topic,
            recent: Box::new(recent),
        }) {
            Ok(()) => self.fetching = true,
            Err(e) => self.fetch_error = Some(e.to_string()),
        }
    }
    fn present(&mut self, p: Puzzle, mode: Mode) {
        self.advance = None;
        self.recent.push(&p.id);
        let round = self.round_of(mode);
        *round = Round::new(p, None);
        round.arrived = Some(Instant::now());
        if self.mode == mode && self.training() {
            self.focus = Some(Focus::Clear);
        }
    }
    /// Applies one backend result.
    pub fn apply(&mut self, event: PuzzleEvent) {
        match event {
            PuzzleEvent::Loaded(result) => {
                self.loading = false;
                match result {
                    Ok(loaded) => self.loaded(*loaded),
                    Err(_) => self.load_failed(),
                }
            }
            PuzzleEvent::Next { topic, result } => {
                self.fetching = false;
                let mode = match topic {
                    // The person moved on to another theme meanwhile.
                    Some(_) if topic != self.topic => return,
                    Some(_) => Mode::Topic,
                    None => Mode::Adaptive,
                };
                match result {
                    Ok(p) => self.present(*p, mode),
                    // Opening that mode again asks again.
                    Err(_) if mode == Mode::Adaptive && self.mode == Mode::Topic => {}
                    Err(_) if mode == Mode::Topic && self.mode != Mode::Topic => {}
                    Err(e) => self.fetch_error = Some(e.to_string()),
                }
            }
            PuzzleEvent::Overview(result) => {
                self.reading_overview = false;
                if self.stale {
                    // A pending save refreshes once it is written.
                    if self.saving == 0 {
                        self.refresh();
                    }
                } else {
                    match result {
                        Ok(overview) => self.receive(*overview),
                        Err(_) => self.overview_failed(),
                    }
                }
            }
            PuzzleEvent::History { page, result } => {
                self.reading_history = false;
                if page == self.page {
                    match result {
                        Ok(rows) => self.history = rows,
                        Err(e) => self.history_error = Some(e.to_string()),
                    }
                }
            }
            PuzzleEvent::Saved(result) => {
                self.saving = self.saving.saturating_sub(1);
                if let Err(e) = result {
                    self.save_failed(&e);
                }
                if self.saving == 0 {
                    self.refresh();
                }
            }
            PuzzleEvent::UpdateProgress(n) => {
                if self.retry_overview_at.is_none()
                    && matches!(self.import, Some(Import::Running { .. }))
                {
                    self.status = format!("Preparando a base · {n} puzzles validados");
                }
            }
            PuzzleEvent::Updated(result) => self.updated(result),
        }
    }
    fn loaded(&mut self, loaded: Loaded) {
        self.recent = loaded.recent;
        self.starter = loaded.starter;
        self.total = loaded.total;
        self.score = loaded.score;
        self.refresh();
        self.next();
        self.starter_unchecked = self.starter;
    }
    /// Looks for a newer packaged selection once the page itself is open, so
    /// that merely starting the app never downloads it. Returns whether it ran.
    pub fn refresh_starter(&mut self) -> bool {
        if !self.starter_unchecked || self.import.is_some() {
            return false;
        }
        self.starter_unchecked = false;
        self.replace_library(UpdateSource::Starter);
        true
    }
    fn updated(&mut self, result: Result<Option<usize>, BackendError>) {
        let automatic = matches!(
            self.import.take(),
            Some(Import::Running { automatic: true } | Import::Cancelling { automatic: true })
        );
        let status = match result {
            Ok(Some(n)) => {
                self.starter = automatic;
                self.total = n;
                if self.round_of(Mode::Adaptive).current.is_some() {
                    self.refresh();
                } else {
                    self.load();
                }
                "Base preparada".into()
            }
            Ok(None) if automatic => String::new(),
            Err(_) if automatic => {
                "Atualização adiada. A biblioteca offline continua disponível.".into()
            }
            Ok(None) => "A base já está atualizada".into(),
            Err(BackendError::Cancelled) => "Importação cancelada".into(),
            Err(e) => e.to_string(),
        };
        self.status = if automatic && self.retry_overview_at.is_some() {
            PROGRESS_ERROR.into()
        } else {
            status
        };
    }
    /// Advances the clocks of the page. `overview_visible` also covers the start
    /// page, which shows today's puzzle and goal. Backend results come through
    /// [`Self::apply`], and the backend wakes the window for them.
    pub fn poll(&mut self, visible: bool, overview_visible: bool, tx: &mut rune::Tx) -> bool {
        let mut changed = self.poll_pick();
        if overview_visible
            && !self.fixture
            && !self.reading_overview
            && let Some(until) = self
                .retry_overview_at
                .or_else(|| self.overview.as_ref().map(|o| o.until))
        {
            let left = until - unix_time();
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
        let target = self.round.target as f64;
        let topic = self.mode == Mode::Topic;
        if topic {
            self.score.practice(won, elapsed, target);
        } else {
            let rating = self.round.current.as_ref().unwrap().rating;
            self.score.record(rating, won, elapsed, target);
        }
        let delta = self.score.rating - before.rating;
        self.round.delta = (!topic).then_some(delta);
        self.round.feedback = if topic && won {
            format!("Resolvido! · +{} XP", self.score.xp - before.xp)
        } else if topic {
            "Lance incorreto. Tente de novo.".into()
        } else if won {
            format!(
                "Resolvido! · {} de rating · +{} XP",
                signed(delta),
                self.score.xp - before.xp
            )
        } else {
            format!(
                "Lance incorreto · {} de rating. Tente de novo, sem nova perda.",
                signed(delta)
            )
        };
        if won && self.auto_next && self.mode != Mode::Daily {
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
            delta,
            xp: score.xp - before.xp,
            date: String::new(),
        };
        let day = self.round.day;
        self.store(Command::RecordPuzzle {
            score,
            attempt,
            daily: day,
        });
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
        let first = !self.round.failed;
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
        if first && let Some(delta) = self.round.delta {
            self.round
                .feedback
                .push_str(&format!(" · {} de rating", signed(delta)));
        }
        self.focus = Some(Focus::Next);
    }
    pub fn click(&mut self, index: usize, role: Option<Role>) {
        if role.is_none() && self.round.promotion.take().is_some() {
            // The board cancels a pending choice and takes the click as a new one.
            self.round.selected = None;
        }
        let hinted = self.round.hint > 0
            && self
                .round
                .hint_squares()
                .is_some_and(|(from, _)| from == index);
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
                        self.round.feedback =
                            "Lance incorreto. Tente de novo, sem nova perda.".into()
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
                    self.focus = Some(Focus::Next);
                    if self.round.practice {
                        self.round.feedback = "Concluído. Treino livre, sem pontuação.".into()
                    } else if self.round.failed {
                        self.round.feedback = self.round.delta.map_or_else(
                            || "Concluído".into(),
                            |delta| format!("Concluído · {} de rating", signed(delta)),
                        )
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
                    self.round.feedback = format!(
                        "Correto! O adversário jogou {}. Sua vez.",
                        shakmaty::san::San::from_move(&after, p.last)
                    )
                }
                return;
            }
        }
        self.round.wrong = None;
        // The hint already selected this piece. Pressing it must not undo that.
        if hinted {
            self.round.selected = Some(index);
            return;
        }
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
    fn a_topic_earns_xp_without_moving_the_rating_or_the_other_rounds() {
        let mut t = Training::fixture();
        t.open_daily();
        t.open_adaptive();
        t.open_topic("fork");
        assert!(
            t.round.current.is_none(),
            "it asks for a puzzle of the topic"
        );
        t.next();
        let before = t.score;
        for (from, to) in [(Square::F8, Square::D8), (Square::F6, Square::D8)] {
            play(&mut t, from, to);
        }
        assert!(t.round.done() && t.score.xp > before.xp);
        assert_eq!(
            (t.score.rating, t.score.tries),
            (before.rating, before.tries)
        );
        assert!(!t.round.feedback.contains("rating"), "{}", t.round.feedback);
        t.open_next();
        assert_eq!((t.mode, t.topic), (Mode::Topic, Some("fork")));
        t.open_adaptive();
        assert!(!t.round.done(), "adaptive kept its own puzzle");
        t.open_topic("pin");
        assert!(t.round.current.is_none(), "another topic starts over");
    }
    #[test]
    fn a_topic_mistake_costs_nothing() {
        let mut t = Training::fixture();
        t.open_topic("fork");
        t.next();
        let before = t.score.rating;
        t.help();
        t.reveal();
        assert_eq!(t.score.rating, before);
        assert!(!t.round.feedback.contains("rating"), "{}", t.round.feedback);
    }
    #[test]
    fn a_puzzle_of_an_abandoned_topic_is_dropped() {
        let mut t = Training::fixture();
        let puzzle = t.round.current.clone().unwrap();
        t.open_topic("fork");
        t.open_topic("pin");
        t.fetching = true;
        t.apply(PuzzleEvent::Next {
            topic: Some("fork"),
            result: Ok(Box::new(puzzle.clone())),
        });
        assert!(!t.fetching && t.round.current.is_none());
        t.open_daily();
        t.apply(PuzzleEvent::Next {
            topic: Some("pin"),
            result: Ok(Box::new(puzzle)),
        });
        assert_eq!(t.mode, Mode::Daily);
        assert!(t.parked[Mode::Topic as usize].current.is_some());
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
        t.present(
            Puzzle {
                id: "novo".into(),
                ..p
            },
            Mode::Adaptive,
        );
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
        t.click(Square::A7.to_usize() ^ 56, None);
        assert!(t.round.promotion.is_none(), "the board cancels it too");
        assert!(t.round.selected.is_some());
        t.round.selected = None;
        play(&mut t, Square::A7, Square::A8);
        t.key(&rune::Key::Text("1".into()), false);
        assert!(t.round.done() && !t.round.failed);
    }
    #[test]
    fn costs_are_shown_and_focus_follows_the_round() {
        let mut t = Training::fixture();
        t.open_adaptive();
        assert_eq!(t.focus, Some(Focus::Clear));
        t.help();
        assert!(t.round.feedback.ends_with("Dica usada: −27 de rating."));
        // Pressing the hinted piece keeps it selected, so the next press moves.
        play(&mut t, Square::F8, Square::D8);
        assert_eq!(
            t.round.feedback,
            "Correto! O adversário jogou Qxd8. Sua vez."
        );
        play(&mut t, Square::F6, Square::D8);
        assert_eq!(t.round.feedback, "Concluído · −27 de rating");
        assert_eq!(t.focus, Some(Focus::Next));
    }
    #[test]
    fn a_double_press_on_next_does_not_cost_the_new_puzzle() {
        let mut t = Training::fixture();
        t.open_adaptive();
        t.reveal();
        let tries = t.score.tries;
        t.next();
        t.press_help();
        t.press_reveal();
        assert_eq!((t.round.hint, t.score.tries), (0, tries));
        assert!(!t.round.done());
        t.help();
        assert_eq!(t.round.hint, 1, "the keyboard is deliberate");
    }
    #[test]
    fn a_finished_daily_puzzle_can_be_practised_again() {
        let mut t = Training::fixture();
        t.open_daily();
        assert!(!t.in_progress(Mode::Daily));
        play(&mut t, Square::F8, Square::E8);
        assert!(t.in_progress(Mode::Daily));
        t.reveal();
        assert!(!t.in_progress(Mode::Daily));
        t.retry_daily();
        assert!(t.round.practice && !t.round.done());
        play(&mut t, Square::F8, Square::D8);
        play(&mut t, Square::F6, Square::D8);
        assert_eq!(t.round.feedback, "Concluído. Treino livre, sem pontuação.");
        assert_eq!(t.score.tries, 1);
    }
    #[test]
    fn fixtures_never_start_disk_work() {
        let mut t = Training::fixture_with_progress();
        t.show_history(0);
        assert!(!t.reading_history && !t.history.is_empty());
        t.set_goal(20);
        t.refresh();
        t.next();
        assert!(!t.waiting() && !t.reading_overview);
    }
}
