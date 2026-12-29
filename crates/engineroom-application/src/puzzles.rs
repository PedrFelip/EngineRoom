//! A Lichess line starts with the opponent's last move.
use shakmaty::{CastlingMode, Chess, Move, Position, fen::Fen, uci::UciMove};
use smallvec::SmallVec;
use std::{path::PathBuf, sync::atomic::AtomicBool};

#[derive(Clone, Debug)]
pub struct Puzzle {
    pub id: String,
    pub rating: i32,
    pub themes: String,
    pub position: Chess,
    pub last: Move,
    pub line: MoveLine,
}

impl Puzzle {
    pub fn parse(id: String, rating: i32, themes: String, fen: &str, moves: &str) -> Option<Self> {
        let mut position: Chess = fen
            .parse::<Fen>()
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()?;
        let mut words = moves.split_ascii_whitespace();
        let last = words
            .next()?
            .parse::<UciMove>()
            .ok()?
            .to_move(&position)
            .ok()?;
        position.play_unchecked(last);
        let mut check = position.clone();
        let mut line = MoveLine::new();
        for word in words {
            let m = word.parse::<UciMove>().ok()?.to_move(&check).ok()?;
            check.play_unchecked(m);
            line.push(m);
        }
        if line.len().is_multiple_of(2) {
            return None;
        }
        line.reverse();
        Some(Self {
            id,
            rating,
            themes,
            position,
            last,
            line,
        })
    }

    pub fn attempt(&mut self, m: Move) -> bool {
        if self.line.is_empty() || !self.position.is_legal(m) {
            return false;
        }
        let mut next = self.position.clone();
        next.play_unchecked(m);
        if next.is_checkmate() {
            self.line.clear();
        } else if self.line.last() != Some(&m) {
            return false;
        } else {
            self.line.pop();
        }
        self.last = m;
        if let Some(reply) = self.line.pop() {
            next.play_unchecked(reply);
            self.last = reply;
        }
        self.position = next;
        true
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Score {
    pub rating: i32,
    pub xp: i64,
    pub tries: i64,
}
impl Default for Score {
    fn default() -> Self {
        Self {
            rating: 1500,
            xp: 0,
            tries: 0,
        }
    }
}
impl Score {
    pub fn record(&mut self, difficulty: i32, won: bool, seconds: f64, target: f64) {
        let expected = 1.0 / (1.0 + 10f64.powf((difficulty - self.rating) as f64 / 400.0));
        let k = if self.tries < 20 { 48.0 } else { 24.0 };
        self.rating += (k * (f64::from(won) - expected)).round() as i32;
        self.tries += 1;
        self.practice(won, seconds, target);
    }
    /// An attempt that earns XP but says nothing about the rating, because the
    /// player knew what to look for.
    pub fn practice(&mut self, won: bool, seconds: f64, target: f64) {
        if won {
            self.xp += 100 + (50.0 * (1.0 - seconds / target).clamp(0.0, 1.0)).round() as i64;
        }
    }
}

/// Each level costs 250 XP more than the previous one, starting at 500.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub number: i64,
    /// XP earned inside this level.
    pub earned: i64,
    /// XP this level takes to complete.
    pub cost: i64,
}
impl Level {
    pub fn of(xp: i64) -> Self {
        let mut level = Self {
            number: 1,
            earned: xp.max(0),
            cost: 500,
        };
        while level.earned >= level.cost {
            level.earned -= level.cost;
            level.number += 1;
            level.cost += 250;
        }
        level
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub solved_today: u32,
    /// Consecutive days with an attempt. Today only breaks it once it is over.
    pub days: u32,
    pub best_days: u32,
    pub best_streak: u32,
    pub best_day: u32,
    pub best_rating: Option<i32>,
    pub hardest: Option<i32>,
}

/// Running totals over the append-only attempts, oldest first. Each attempt is
/// folded once, so a new one never needs the previous ones again.
#[derive(Clone, Copy, Debug, Default)]
pub struct History {
    /// Sequence number of the last folded attempt.
    pub seq: i64,
    day: i64,
    days: u32,
    best_days: u32,
    streak: u32,
    best_streak: u32,
    solved: u32,
    best_day: u32,
    /// Rating change since the first attempt, and its highest point.
    change: i32,
    peak: Option<i32>,
    hardest: Option<i32>,
}
impl History {
    /// `day` is a local day number and `seq` starts at one.
    pub fn add(&mut self, seq: i64, day: i64, won: bool, difficulty: i32, delta: i32) {
        if self.seq == 0 || day != self.day {
            self.days = if self.seq != 0 && day == self.day + 1 {
                self.days + 1
            } else {
                1
            };
            self.best_days = self.best_days.max(self.days);
            self.solved = 0;
            self.day = day;
        }
        self.seq = seq;
        self.change += delta;
        self.peak = self.peak.max(Some(self.change));
        if won {
            self.streak += 1;
            self.solved += 1;
            self.best_streak = self.best_streak.max(self.streak);
            self.best_day = self.best_day.max(self.solved);
            self.hardest = self.hardest.max(Some(difficulty));
        } else {
            self.streak = 0;
        }
    }
    /// `rating` is the one after the last folded attempt.
    pub fn progress(&self, rating: i32, today: i64) -> Progress {
        Progress {
            solved_today: if self.day == today { self.solved } else { 0 },
            days: if (today - 1..=today).contains(&self.day) {
                self.days
            } else {
                0
            },
            best_days: self.best_days,
            best_streak: self.best_streak,
            best_day: self.best_day,
            best_rating: self.peak.map(|peak| rating - self.change + peak),
            hardest: self.hardest,
        }
    }
}

/// One recorded attempt, as listed in the history.
#[derive(Clone, Debug)]
pub struct Attempt {
    pub id: String,
    pub difficulty: i32,
    pub outcome: String,
    pub seconds: u64,
    pub delta: i32,
    pub xp: i64,
    pub date: String,
}

#[derive(Clone, Debug)]
pub struct Daily {
    pub puzzle: Puzzle,
    /// Outcome and seconds of the first attempt.
    pub result: Option<(String, u64)>,
}

#[derive(Clone, Debug)]
pub struct Overview {
    pub today: i64,
    /// `today` as day and month, for display.
    pub date: String,
    /// Unix time when `today` ends in the local time zone.
    pub until: i64,
    pub goal: u32,
    pub progress: Progress,
    /// Pass it to the next [`PuzzleStore::overview`], which then reads only
    /// newer attempts.
    pub history: History,
    pub daily: Option<Daily>,
    /// The last [`RECENT_DAYS`] days that had an attempt, oldest first.
    pub days: RecentDays,
    /// Rating before the first attempt of `days`, or the current one.
    pub rating_before: i32,
    /// The [`TOPICS`] the library has puzzles of.
    pub topics: Topics,
}

/// Lichess themes offered for focused training, in display order.
pub const TOPICS: [&str; 12] = [
    "fork",
    "pin",
    "mateIn1",
    "mateIn2",
    "sacrifice",
    "discoveredAttack",
    "deflection",
    "attraction",
    "rookEndgame",
    "pawnEndgame",
    "defensiveMove",
    "hangingPiece",
];

/// Longer imported lines spill to the heap.
pub type MoveLine = SmallVec<[Move; 8]>;

/// A clock change can put additional dates inside the query window.
pub type RecentDays = SmallVec<[Day; RECENT_DAYS as usize]>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Topics(u16);

impl Topics {
    pub const ALL: Self = Self(u16::MAX >> (u16::BITS as usize - TOPICS.len()));

    /// Persisted by topic index. Append new topics without reordering existing ones.
    pub fn bits(self) -> u16 {
        self.0
    }

    pub fn from_bits(bits: u16) -> Self {
        Self(bits & Self::ALL.0)
    }

    pub fn insert(&mut self, word: &str) {
        if let Some(index) = TOPICS.iter().position(|topic| *topic == word) {
            self.0 |= 1 << index;
        }
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = &'static str> {
        TOPICS
            .into_iter()
            .enumerate()
            .filter_map(|(index, topic)| (self.0 & (1 << index) != 0).then_some(topic))
    }
}

/// Days covered by [`Overview::days`], today included.
pub const RECENT_DAYS: i64 = 30;

/// One local day with at least one attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    /// Same numbering as [`Overview::today`].
    pub day: i64,
    pub solved: u32,
    /// Rating after the last attempt of the day.
    pub rating: i32,
}

pub const DEFAULT_GOAL: u32 = 10;
/// Attempts shown per history page. The store returns one more when there
/// is a next page.
pub const PAGE_SIZE: usize = 20;

/// What a training session starts from.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub total: usize,
    /// The library is the packaged selection, not a full or custom one.
    pub starter: bool,
    pub score: Score,
    pub recent: Recent,
}

/// Where a new library comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateSource {
    /// Refreshes the packaged selection, at most once a day.
    Starter,
    /// The complete Lichess database.
    Lichess,
    /// A CSV file, optionally compressed with Zstandard.
    File(PathBuf),
}

pub type StoreResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Puzzle library and progress. Every method blocks on disk or network, so
/// the runtime calls it outside the async workers.
///
/// [`Self::update`] may run at the same time as the other methods: it
/// publishes a finished library atomically, and readers keep the old one
/// until then.
pub trait PuzzleStore: Send + Sync {
    /// Prepares the packaged library on first use and reads the profile.
    ///
    /// # Errors
    /// Returns an error if the library cannot be built or the profile read.
    fn load(&self) -> StoreResult<Loaded>;
    /// Picks a puzzle near `rating` that is not in `recent`, on `topic` (one
    /// of [`TOPICS`]) if given.
    ///
    /// # Errors
    /// Returns an error if the library has no playable puzzle.
    fn next(&self, rating: i32, topic: Option<&str>, recent: &Recent) -> StoreResult<Puzzle>;
    /// Reads the day, the goal and the progress since `history`.
    ///
    /// # Errors
    /// Returns an error if the profile or the library cannot be read.
    fn overview(&self, history: History) -> StoreResult<Overview>;
    /// One page of attempts, newest first.
    ///
    /// # Errors
    /// Returns an error if the profile cannot be read.
    fn history(&self, page: usize) -> StoreResult<Vec<Attempt>>;
    /// Saves the score and the attempt together. `daily` marks the puzzle of
    /// that day.
    ///
    /// # Errors
    /// Returns an error if nothing was saved.
    fn record(&self, score: Score, attempt: &Attempt, daily: Option<i64>) -> StoreResult<()>;
    /// # Errors
    /// Returns an error if the goal was not saved.
    fn set_goal(&self, solves: u32) -> StoreResult<()>;
    /// Replaces the library and returns its size, or `None` when it is
    /// already current. `progress` receives the validated puzzles so far.
    ///
    /// # Errors
    /// Returns an error if `cancel` was set or the source is not usable. The
    /// previous library is then intact.
    fn update(
        &self,
        source: &UpdateSource,
        progress: &dyn Fn(usize),
        cancel: &AtomicBool,
    ) -> StoreResult<Option<usize>>;
}

/// The last 100 puzzles as a flat ring of packed ids.
#[derive(Clone, Copy, Debug)]
pub struct Recent {
    ids: [u64; Self::SIZE],
    /// Ids ever pushed. The next slot is `count % SIZE`.
    count: usize,
}
impl Default for Recent {
    fn default() -> Self {
        Self {
            ids: [0; Self::SIZE],
            count: 0,
        }
    }
}
impl Recent {
    pub const SIZE: usize = 100;
    /// Lichess ids have five ASCII characters and fit whole. Longer ones, from
    /// other files, are hashed with the top bit set, which ASCII never uses.
    /// A collision there only skips one candidate.
    fn pack(id: &str) -> u64 {
        if id.len() <= 8 {
            id.bytes().fold(0, |n, b| n << 8 | u64::from(b))
        } else {
            let hash = id.bytes().fold(0xcbf2_9ce4_8422_2325, |n: u64, b| {
                (n ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
            });
            hash | 1 << 63
        }
    }
    pub fn push(&mut self, id: &str) {
        self.ids[self.count % Self::SIZE] = Self::pack(id);
        self.count += 1;
    }
    pub fn contains(&self, id: &str) -> bool {
        self.ids[..self.count.min(Self::SIZE)].contains(&Self::pack(id))
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    /// Only the last `limit` ids, for libraries smaller than the ring.
    #[must_use]
    pub fn newest(&self, limit: usize) -> Self {
        let kept = self.count.min(Self::SIZE).min(limit);
        let mut newest = Self::default();
        for i in self.count - kept..self.count {
            newest.ids[newest.count] = self.ids[i % Self::SIZE];
            newest.count += 1;
        }
        newest
    }
}

/// Difficulty and position in the library for the puzzle of a day.
/// The same day and library always give the same pair.
pub fn daily_target(day: i64, total: i64) -> (i32, i64) {
    // SplitMix64 spreads consecutive days over the whole library.
    let mut z = (day as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (
        1200 + (z % 601) as i32,
        ((z >> 16) % total.max(1) as u64) as i64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn topic_mask_preserves_display_order_and_ignores_unknowns() {
        let mut topics = Topics::default();
        topics.insert("unknown");
        assert!(topics.is_empty());
        for word in ["pin", "fork", "pin"] {
            topics.insert(word);
        }
        assert!(topics.iter().eq(["fork", "pin"]));
        for word in TOPICS {
            topics.insert(word);
        }
        assert_eq!(topics, Topics::ALL);
        assert!(topics.iter().eq(TOPICS));
    }

    #[test]
    fn imported_lines_can_exceed_inline_capacity() {
        let fen = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let parse = |moves| Puzzle::parse(String::new(), 1500, String::new(), fen, moves).unwrap();
        assert!(!parse("e2e4 e7e5").line.spilled());
        let puzzle = parse("e2e4 e7e5 g1f3 b8c6 f1c4 f8c5 c2c3 g8f6 d2d4 e5d4");
        assert_eq!(puzzle.line.len(), 9);
        assert!(puzzle.line.spilled());
    }

    #[test]
    fn levels_get_longer_and_start_at_one() {
        let of = |xp| {
            let l = Level::of(xp);
            (l.number, l.earned, l.cost)
        };
        assert_eq!(of(-5), (1, 0, 500));
        assert_eq!(of(499), (1, 499, 500));
        assert_eq!(of(500), (2, 0, 750));
        assert_eq!(of(1250), (3, 0, 1000));
    }
    #[test]
    fn records_and_days_come_from_the_history() {
        assert_eq!(
            History::default().progress(1500, 10),
            Progress::default(),
            "no attempts, no records"
        );
        // Rating goes 1500 → 1520 → 1540 → 1525 → 1545 → 1535.
        let mut h = History::default();
        for (seq, (day, won, delta)) in [
            (6, true, 20),
            (6, true, 20),
            (9, false, -15),
            (10, true, 20),
            (10, false, -10),
        ]
        .into_iter()
        .enumerate()
        {
            h.add(seq as i64 + 1, day, won, 1500 + delta, delta);
        }
        let p = h.progress(1535, 10);
        assert_eq!(
            p,
            Progress {
                solved_today: 1,
                days: 2,
                best_days: 2,
                best_streak: 2,
                best_day: 2,
                best_rating: Some(1545),
                hardest: Some(1520),
            }
        );
        let tomorrow = h.progress(1535, 11);
        assert_eq!((tomorrow.days, tomorrow.solved_today), (2, 0));
        assert_eq!(h.progress(1535, 12).days, 0);
        // A rating that only fell peaks after the first attempt, not before it.
        let mut h = History::default();
        h.add(1, 1, false, 1500, -26);
        h.add(2, 1, false, 1500, -28);
        assert_eq!(h.progress(1446, 1).best_rating, Some(1474));
    }
    #[test]
    fn recent_ids_wrap_and_keep_only_the_newest() {
        let mut r = Recent::default();
        assert!(r.is_empty() && !r.contains(""));
        for i in 0..150 {
            r.push(&format!("{i:05}"));
        }
        assert!(!r.contains("00049") && r.contains("00050") && r.contains("00149"));
        let newest = r.newest(2);
        assert!(!newest.contains("00147"));
        assert!(newest.contains("00148") && newest.contains("00149"));
        assert!(r.newest(0).is_empty());
        r.push("um-id-bem-comprido-1");
        assert!(r.contains("um-id-bem-comprido-1") && !r.contains("um-id-bem-comprido-2"));
    }
    #[test]
    fn daily_target_is_stable_and_varies() {
        assert_eq!(daily_target(20, 100), daily_target(20, 100));
        let days: std::collections::HashSet<_> =
            (0..100).map(|d| daily_target(d, 100_000)).collect();
        assert_eq!(days.len(), 100);
        assert!(
            days.iter()
                .all(|(r, n)| (1200..=1800).contains(r) && (0..100_000).contains(n))
        );
        daily_target(1, 0);
    }
    #[test]
    fn line_and_speed() {
        let mut p = Puzzle::parse(
            "0000D".into(),
            1460,
            String::new(),
            "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
            "d3d6 f8d8 d6d8 f6d8",
        )
        .unwrap();
        assert!(p.position.turn().is_black());
        assert!(p.attempt(*p.line.last().unwrap()));
        assert_eq!(p.line.len(), 1);
        assert!(p.attempt(*p.line.last().unwrap()));
        assert!(p.line.is_empty());
        let mut fast = Score::default();
        let mut slow = fast;
        fast.record(1500, true, 3., 30.);
        slow.record(1500, true, 40., 30.);
        assert_eq!(fast.rating, slow.rating);
        assert!(fast.xp > slow.xp);
    }
}
