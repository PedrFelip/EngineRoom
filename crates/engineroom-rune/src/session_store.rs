//! Versioned workspace checkpoints. Decode, replay and atomic writes stay off the UI thread.
use crate::{
    game::Game,
    play::{Match, PlaySession},
    session_style::SessionKey,
    state::{ImportSource, Page, Profile, ReviewTab, SettingsSection, WorkspaceReview},
    variation::Variations,
};
use engineroom_backend::review::{
    core,
    types::{Classification, ReviewConfig},
};
use serde::{Deserialize, Serialize};
use shakmaty::{CastlingMode, Chess, Color, Position, fen::Fen, uci::UciMove};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
    thread,
    time::Duration,
};

#[path = "session_database.rs"]
mod database;
use database::Database;

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct ReviewView {
    #[serde(default)]
    pub avatar_key: Option<String>,
    pub ply: usize,
    pub flipped: bool,
    pub tab: ReviewTab,
    pub compact_panel: bool,
    pub variations: Vec<SavedVariation>,
    pub active_variation: Option<usize>,
    pub selected_candidate: usize,
    pub selected_square: Option<usize>,
    pub promotion: Option<(usize, usize)>,
    pub profile: Profile,
    pub depth: usize,
    pub manual_time: bool,
    /// Player whose moves the critical list and training use. Sessions
    /// saved before it existed restore the board-bottom suggestion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<engineroom_backend::review::types::LearningFocus>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedReview {
    #[serde(default)]
    pub folder_id: Option<String>,
    pub key: u64,
    pub config: ReviewConfig,
    pub view: ReviewView,
    pub resume: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedVariation {
    root_ply: usize,
    branch_from: Option<(usize, usize)>,
    fen: String,
    moves: Vec<String>,
    cursor: usize,
    classifications: Vec<Option<Classification>>,
}
impl SavedVariation {
    pub fn capture(lines: &Variations, i: usize) -> Self {
        let v = &lines[i];
        let mut moves = Vec::with_capacity(v.len());
        let mut classifications = Vec::with_capacity(v.len());
        for node in lines.ancestors(i, v.len()).take(v.len()) {
            moves.push(UciMove::from_standard(node.played.expect("non-root move")).to_string());
            classifications.push(node.class);
        }
        moves.reverse();
        classifications.reverse();
        Self {
            root_ply: v.root_ply,
            branch_from: v.branch_from,
            fen: core::fen(&lines.node(i, 0).position),
            moves,
            cursor: v.cursor,
            classifications,
        }
    }
    pub fn restore(
        self,
        game: &Game,
        index: usize,
        previous: &mut Variations,
    ) -> Result<(), String> {
        if self.root_ply > game.moves.len() || self.moves.len() > 2000 {
            return Err("Variação fora dos limites.".into());
        }
        if let Some((parent, split)) = self.branch_from
            && (parent >= index || previous.get(parent).is_none_or(|v| split > v.len()))
        {
            return Err("Ramo de variação inválido.".into());
        }
        let p: Chess = self
            .fen
            .parse::<Fen>()
            .map_err(|e| e.to_string())?
            .into_position(CastlingMode::Standard)
            .map_err(|e| e.to_string())?;
        let (i, start) = if let Some((parent, split)) = self.branch_from {
            if self.root_ply != previous[parent].root_ply
                || self.fen != core::fen(&previous.node(parent, 0).position)
                || split > self.moves.len()
                || self.moves[..split]
                    .iter()
                    .rev()
                    .zip(previous.ancestors(parent, split))
                    .any(|(text, node)| {
                        text.parse::<UciMove>().ok() != node.played.map(UciMove::from_standard)
                    })
            {
                return Err("Prefixo de variação inválido.".into());
            }
            (previous.branch(parent, split), split)
        } else {
            (previous.root(self.root_ply, p), 0)
        };
        for (j, text) in self.moves.into_iter().enumerate().skip(start) {
            let m = text
                .parse::<UciMove>()
                .map_err(|e| e.to_string())?
                .to_move(&previous.current(i).position)
                .map_err(|e| e.to_string())?;
            previous.append(i, m);
            previous.set_class(i, j + 1, self.classifications.get(j).copied().flatten());
        }
        previous[i].cursor = self.cursor.min(previous[i].len());
        Ok(())
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SavedPlay {
    #[serde(default)]
    folder_id: Option<String>,
    #[serde(default)]
    mode: crate::play::PlayMode,
    #[serde(default)]
    show_eval: bool,
    #[serde(default)]
    show_feedback: bool,
    key: u64,
    white: bool,
    rating: u32,
    moves: Vec<String>,
    resigned: bool,
    cursor: usize,
    flipped: bool,
    promotion: Option<(usize, usize)>,
}
impl SavedPlay {
    #[cfg(test)]
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn capture(s: &PlaySession) -> Self {
        Self {
            folder_id: s.folder_id.clone(),
            key: s.key,
            mode: s.game.mode,
            show_eval: s.game.show_eval,
            show_feedback: s.game.show_feedback,
            white: s.game.human.is_white(),
            rating: s.game.rating,
            moves: s
                .game
                .moves
                .iter()
                .map(|m| UciMove::from_standard(*m).to_string())
                .collect(),
            resigned: s.game.reason == Some("Desistência"),
            cursor: s.cursor,
            flipped: s.board.flipped,
            promotion: s.board.promotion,
        }
    }
    fn restore(self) -> Result<PlaySession, String> {
        if self.key == 0
            || self.key > 1_000_000_000
            || !(200..=3200).contains(&self.rating)
            || self.moves.len() > 2000
        {
            return Err("Partida salva fora dos limites.".into());
        }
        let mut game = Match::new(
            if self.white {
                Color::White
            } else {
                Color::Black
            },
            // Keep the original Elo in the name and PGN; only future searches
            // are clamped to the native Stockfish range.
            self.rating,
        );
        game.set_mode(self.mode);
        game.show_eval = self.show_eval;
        game.show_feedback = self.show_feedback;
        for text in self.moves {
            let m = text
                .parse::<UciMove>()
                .map_err(|e| e.to_string())?
                .to_move(game.position())
                .map_err(|e| e.to_string())?;
            game.push(m)?;
        }
        if self.resigned {
            game.resign();
        }
        let cursor = self.cursor.min(game.moves.len());
        let promotion = valid_promotion(&game.game.positions()[cursor], self.promotion);
        Ok(PlaySession {
            key: self.key,
            request: None,
            folder_id: self
                .folder_id
                .filter(|id| !id.is_empty() && !id.contains('/')),
            game,
            cursor,
            error: None,
            board: crate::features::board::BoardView {
                flipped: self.flipped,
                promotion,
                ..Default::default()
            },
        })
    }
}
pub(crate) fn valid_promotion(
    p: &Chess,
    candidate: Option<(usize, usize)>,
) -> Option<(usize, usize)> {
    candidate.filter(|(from, to)| {
        *from < 64
            && *to < 64
            && p.legal_moves().iter().any(|m| {
                m.promotion().is_some()
                    && m.from().is_some_and(|f| f.to_usize() ^ 56 == *from)
                    && crate::review_data::squares(*m).1 == *to
            })
    })
}

fn default_rating() -> u32 {
    1500
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct DraftFields {
    pub history_filter: String,
    pub chess_username: String,
    pub chess_filter: String,
    pub chess_speed: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Document {
    pub version: u32,
    pub reviews: Vec<SavedReview>,
    pub plays: Vec<SavedPlay>,
    /// Global sidebar order of reviews and games; older documents rebuild it.
    #[serde(default)]
    pub session_order: Vec<SessionKey>,
    pub pgn: String,
    #[serde(flatten)]
    pub globals: Globals,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Globals {
    pub active_review: Option<u64>,
    pub active_play: Option<u64>,
    pub page: Page,
    pub previous_page: Page,
    pub section: SettingsSection,
    pub import_source: ImportSource,
    pub profile: Profile,
    pub depth: usize,
    pub manual_time: bool,
    pub sidebar: (bool, f32),
    pub inspector: (bool, f32),
    #[serde(default)]
    pub draft_fields: DraftFields,
    #[serde(default = "default_rating")]
    pub play_rating: u32,
    #[serde(default)]
    pub play_side: crate::play::Side,
    /// The session visited last. Absent in older workspaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_session: Option<SessionKey>,
    /// Absent in legacy workspaces, where preferences supplied folder definitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<crate::session_style::SessionPresentation>,
}
pub(crate) struct Restored {
    pub globals: Globals,
    pub session_order: Vec<SessionKey>,
    pub pgn: String,
    pub reviews: Vec<WorkspaceReview>,
    pub plays: Vec<PlaySession>,
    pub draft: Option<Game>,
}
impl Document {
    pub fn hydrate(self) -> Result<Restored, String> {
        if self.version != VERSION {
            return Err(format!("Versão de sessões não suportada: {}", self.version));
        }
        if self.reviews.len() + self.plays.len() > 256
            || self.pgn.len() > 1_000_000
            || !self.globals.sidebar.1.is_finite()
            || !self.globals.inspector.1.is_finite()
        {
            return Err("Workspace fora dos limites.".into());
        }
        let mut keys = std::collections::BTreeSet::new();
        if self
            .reviews
            .iter()
            .any(|saved| saved.key == 0 || !keys.insert(saved.key))
        {
            return Err("Identificador de revisão duplicado ou inválido.".into());
        }
        keys.clear();
        if self.plays.iter().any(|saved| !keys.insert(saved.key)) {
            return Err("Identificador de partida duplicado.".into());
        }
        let reviews = map_sessions(self.reviews, WorkspaceReview::restore)?;
        let plays = map_sessions(self.plays, SavedPlay::restore)?;
        let draft = if self.globals.page == Page::Configure
            || (self.globals.page == Page::Settings
                && self.globals.previous_page == Page::Configure)
        {
            Some(crate::game::parse(&self.pgn)?)
        } else {
            None
        };
        let mut session_order = Vec::with_capacity(reviews.len() + plays.len());
        let mut seen = std::collections::BTreeSet::new();
        for key in self.session_order {
            let exists = match key {
                crate::session_style::SessionKey::Review(key) => {
                    reviews.iter().any(|entry| entry.key == key)
                }
                crate::session_style::SessionKey::Play(key) => {
                    plays.iter().any(|entry| entry.key == key)
                }
            };
            if exists && seen.insert(key) {
                session_order.push(key);
            }
        }
        for review in &reviews {
            let key = crate::session_style::SessionKey::Review(review.key);
            if seen.insert(key) {
                session_order.push(key);
            }
        }
        for play in &plays {
            let key = crate::session_style::SessionKey::Play(play.key);
            if seen.insert(key) {
                session_order.push(key);
            }
        }
        Ok(Restored {
            globals: self.globals,
            session_order,
            pgn: self.pgn,
            reviews,
            plays,
            draft,
        })
    }
}

/// Threads used to decode and replay sessions. The engine and the backend start
/// at the same time, so restoration leaves them some of the CPU.
const RESTORE_THREADS: usize = 4;

/// Applies `restore` to every session on a few threads, keeping their order.
/// Reports the first failure in session order, as a sequential pass would.
fn map_sessions<T: Send, R: Send>(
    items: Vec<T>,
    restore: impl Fn(T) -> Result<R, String> + Sync,
) -> Result<Vec<R>, String> {
    // Checked first: on Linux, asking for the parallelism reads cgroup files,
    // which costs a good part of a small workspace's restore.
    if items.len() < 2 {
        return items.into_iter().map(restore).collect();
    }
    let threads = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(RESTORE_THREADS)
        .min(items.len());
    let mut slots: Vec<_> = items.iter().map(|_| None).collect();
    // Sessions differ widely in size, so each thread takes the next free one.
    let queue = Mutex::new(items.into_iter().zip(&mut slots));
    let work = || {
        loop {
            let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
            let Some((item, slot)) = next else { break };
            *slot = Some(restore(item));
        }
    };
    thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(work);
        }
        work();
    });
    drop(queue);
    slots
        .into_iter()
        .map(|slot| slot.expect("every session was restored"))
        .collect()
}

/// A checkpoint contains replacement records and tombstones for the touched
/// sessions, plus independent records for changed workspace metadata.
#[derive(Default)]
pub(crate) struct Delta {
    pub globals: Option<Globals>,
    pub order: Option<Vec<SessionKey>>,
    pub pgn: Option<String>,
    pub sessions: Vec<(SessionKey, Option<SavedSession>)>,
}

pub(crate) enum SavedSession {
    Review(Box<SavedReview>),
    Play(SavedPlay),
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.globals.is_none()
            && self.order.is_none()
            && self.pgn.is_none()
            && self.sessions.is_empty()
    }

    pub(crate) fn merge(&mut self, newer: Self) {
        if self.is_empty() {
            *self = newer;
            return;
        }
        if let Some(globals) = newer.globals {
            self.globals = Some(globals);
        }
        if let Some(order) = newer.order {
            self.order = Some(order);
        }
        if let Some(pgn) = newer.pgn {
            self.pgn = Some(pgn);
        }
        // Keep the original registration order, including imported workspaces
        // whose rows are not sorted by key. Only pending changes are searched.
        for change in newer.sessions {
            if let Some(older) = self.sessions.iter_mut().find(|older| older.0 == change.0) {
                *older = change;
            } else {
                self.sessions.push(change);
            }
        }
    }

    fn from_document(doc: Document) -> Self {
        Self {
            globals: Some(doc.globals),
            order: Some(doc.session_order),
            pgn: Some(doc.pgn),
            sessions: doc
                .reviews
                .into_iter()
                .map(|entry| {
                    (
                        SessionKey::Review(entry.key),
                        Some(SavedSession::Review(Box::new(entry))),
                    )
                })
                .chain(
                    doc.plays.into_iter().map(|entry| {
                        (SessionKey::Play(entry.key), Some(SavedSession::Play(entry)))
                    }),
                )
                .collect(),
        }
    }
}

enum Intent {
    Save(Box<Delta>),
    Flush(Box<Delta>, mpsc::Sender<Result<(), String>>),
    Stop,
}

pub(crate) enum Event {
    Loaded(Result<Option<Box<Restored>>, String>),
    Saved {
        result: Result<(), String>,
        requested: bool,
    },
}

pub(crate) struct Store {
    sender: mpsc::Sender<Intent>,
    events: mpsc::Receiver<Event>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Store {
    pub fn open(path: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (sender, intents) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let worker = thread::spawn(move || {
            let sqlite_path = path.with_extension("sqlite3");
            let loaded = Database::load(&sqlite_path, &path);
            let (mut database, mut seed, initial) = match loaded {
                Ok((db, restored, seed)) => (Some(db), seed, Ok(restored)),
                Err(error) => (None, Delta::default(), Err(error)),
            };
            let _ = tx.send(Event::Loaded(initial));
            wake();

            // Failed writes retain the exact pending delta. Later intents
            // merge into it before retry, including the shutdown barrier.
            let mut pending = Delta::default();
            let mut retry_delay = None;
            loop {
                let received = if let Some(delay) = retry_delay {
                    intents.recv_timeout(delay)
                } else {
                    intents
                        .recv()
                        .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                };
                let mut next = match received {
                    Ok(intent) => Some(intent),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let requested = next.is_some();
                let mut stop = false;
                let mut ack = None;
                while let Some(intent) = next {
                    match intent {
                        Intent::Save(delta) => pending.merge(*delta),
                        Intent::Flush(delta, reply) => {
                            pending.merge(*delta);
                            ack = Some(reply);
                            break;
                        }
                        Intent::Stop => {
                            stop = true;
                            break;
                        }
                    }
                    next = intents.try_recv().ok();
                }
                if !pending.is_empty() && !seed.is_empty() {
                    seed.merge(pending);
                    pending = std::mem::take(&mut seed);
                }
                let result = match &mut database {
                    Some(db) if !pending.is_empty() => db.commit(&pending),
                    Some(_) => Ok(()),
                    None => Err("O workspace original foi preservado após erro de leitura.".into()),
                };
                if let Some(reply) = ack {
                    let _ = reply.send(result.clone());
                }
                retry_delay = if result.is_err() && database.is_some() {
                    Some(retry_delay.map_or(Duration::from_secs(2), |delay| {
                        (delay * 2).min(Duration::from_secs(30))
                    }))
                } else {
                    None
                };
                if result.is_ok() {
                    pending = Delta::default();
                }
                let _ = tx.send(Event::Saved { result, requested });
                wake();
                if stop {
                    break;
                }
            }
        });
        Self {
            sender,
            events,
            worker: Some(worker),
        }
    }

    pub fn save(&self, delta: Delta) -> Result<(), Box<Delta>> {
        self.sender
            .send(Intent::Save(Box::new(delta)))
            .map_err(|err| {
                let Intent::Save(delta) = err.0 else {
                    unreachable!("only a save was sent");
                };
                delta
            })
    }

    pub fn flush(&self, delta: Delta) -> Result<(), String> {
        let (ack, rx) = mpsc::channel();
        self.sender
            .send(Intent::Flush(Box::new(delta), ack))
            .map_err(|_| "Gravador de sessões indisponível.".to_string())?;
        rx.recv()
            .map_err(|_| "Gravação de sessões interrompida.".to_string())?
    }

    pub fn drain(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.sender.send(Intent::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
pub(crate) fn benchmark_writer(path: PathBuf, initial: Document) -> impl FnMut(&Delta) {
    let mut database = Database::new(path);
    database
        .commit(&Delta::from_document(initial))
        .expect("benchmark seed commit");
    move |delta| {
        database
            .commit(delta)
            .expect("benchmark incremental commit")
    }
}

/// Reads the legacy JSON workspace, plus the records that seed its database.
fn read(path: &Path) -> Result<Option<(Box<Restored>, Delta)>, String> {
    match fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Ler sessões: {e}")),
        Ok(m) if m.len() > MAX_BYTES => return Err("Arquivo de sessões excede 64 MiB.".into()),
        _ => {}
    }
    let bytes = fs::read(path).map_err(|e| format!("Ler sessões: {e}"))?;
    let doc: Document =
        serde_json::from_slice(&bytes).map_err(|e| format!("Sessões inválidas: {e}"))?;
    let mut original = doc.clone();
    let restored = doc.hydrate()?;
    original.session_order.clone_from(&restored.session_order);
    Ok(Some((Box::new(restored), Delta::from_document(original))))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        session_style::{SessionDropTarget, SessionKey},
        state::{ReviewTab, State},
    };

    fn initial(store: &Store) -> Result<Option<Box<Restored>>, String> {
        match store
            .events
            .recv_timeout(Duration::from_secs(3))
            .expect("initial load")
        {
            Event::Loaded(result) => result,
            Event::Saved { .. } => panic!("loaded event must arrive first"),
        }
    }

    fn load_db(path: &Path) -> Box<Restored> {
        Database::load(&path.with_extension("sqlite3"), path)
            .expect("read database")
            .1
            .expect("workspace exists")
    }

    #[test]
    fn draw_mode_survives_workspace_roundtrip_without_rating_metadata() {
        let mut state = State::default();
        state.play.setup = crate::play::PlaySetup::Draw;
        state.play.draw_side = crate::play::Side::Black;
        state.play.draw_show_feedback = true;
        state.start_play();
        let restored = roundtrip(&mut state);
        let game = &restored.play.sessions[0].game;
        assert_eq!(game.mode, crate::play::PlayMode::Draw);
        assert_eq!(game.human, Color::Black);
        assert!(game.show_feedback && !game.show_eval);
        assert!(game.game.white.contains("Busca pelo empate"));
        assert!(!game.pgn().contains("Elo"));
    }

    #[test]
    fn legacy_training_sessions_keep_their_original_rating_and_clamp_only_future_searches() {
        for (old, search) in [(200, 1320), (3200, 3190)] {
            let mut state = State::default();
            state.start_play();
            let entry = state.play.sessions.first().expect("saved match");
            let mut saved = SavedPlay::capture(entry);
            saved.rating = old;
            saved.show_eval = true;
            let restored = saved
                .restore()
                .expect("legacy match should remain accessible");
            assert_eq!(
                restored.game.rating, old,
                "historical Elo must be preserved"
            );
            assert_eq!(restored.game.search_rating, search);
            assert_eq!(
                restored.game.opponent(),
                crate::play::Opponent::Rated(search)
            );
            assert!(
                restored
                    .game
                    .game
                    .white
                    .contains(&format!("Stockfish {old}"))
                    || restored
                        .game
                        .game
                        .black
                        .contains(&format!("Stockfish {old}"))
            );
            assert!(
                !restored.game.pgn().contains("Elo"),
                "out-of-range Elo is not exported"
            );
            assert!(restored.game.rating_notice().is_some());
            assert!(restored.game.show_eval);
        }
    }

    fn roundtrip(state: &mut State) -> State {
        let bytes = serde_json::to_vec(&state.workspace_document()).expect("serialize workspace");
        let doc: Document = serde_json::from_slice(&bytes).expect("decode workspace");
        let mut restored = State::default();
        restored.restore_workspace(doc.hydrate().expect("replay valid workspace"));
        restored
    }
    #[test]
    fn game_folders_and_visual_order_survive_a_workspace_roundtrip() {
        let mut state = crate::fixtures::play_scene(3);
        let folder = crate::session_style::SessionFolder {
            id: "viagem".into(),
            name: "Viagem".into(),
            color: crate::session_style::SessionColor::Blue,
        };
        state.preferences.sessions.folders.push(folder);
        let games: Vec<u64> = state.play.sessions.iter().map(|entry| entry.key).collect();
        state.move_session(SessionKey::Play(games[0]), Some("viagem".into()));
        state.move_session(SessionKey::Play(games[2]), Some("viagem".into()));
        state.apply_session_drop(
            crate::session_style::DragItem::Session(SessionKey::Play(games[2])),
            SessionDropTarget::Reorder(
                crate::session_style::DragItem::Session(SessionKey::Play(games[0])),
                crate::session_style::InsertSide::Before,
            ),
        );
        let order = state.sessions.order.clone();
        state.toggle_folder("viagem".into());
        let restored = roundtrip(&mut state);
        assert_eq!(restored.sessions.order, order);
        assert_eq!(restored.preferences.sessions, state.preferences.sessions);
        let filed = |key: u64| {
            restored
                .play
                .sessions
                .iter()
                .find(|entry| entry.key == key)
                .expect("restored game")
                .folder_id
                .as_deref()
        };
        assert_eq!(filed(games[0]), Some("viagem"));
        assert_eq!(filed(games[2]), Some("viagem"));
        assert_eq!(filed(games[1]), None);
    }

    #[test]
    fn legacy_workspace_without_play_folders_or_order_still_restores() {
        let state = crate::fixtures::play_scene(2);
        let doc = state.workspace_document();
        let mut value = serde_json::to_value(&doc).expect("encode document");
        value
            .as_object_mut()
            .expect("document object")
            .remove("session_order");
        for play in value["plays"].as_array_mut().expect("plays array") {
            play.as_object_mut()
                .expect("play object")
                .remove("folder_id");
        }
        let legacy: Document = serde_json::from_value(value).expect("legacy document");
        let restored = legacy.hydrate().expect("legacy workspace");
        assert_eq!(restored.plays.len(), 2);
        assert!(restored.plays.iter().all(|play| play.folder_id.is_none()));
        assert_eq!(
            restored.session_order.len(),
            restored.reviews.len() + restored.plays.len()
        );
    }

    #[test]
    fn branch_dto_replays_only_suffix_and_rejects_divergent_prefix() {
        let mut s = State::fixture();
        for square in [52, 36, 12, 28] {
            s.click_square(square);
        }
        s.previous();
        for square in [10, 26] {
            s.click_square(square);
        }
        let mut lines = Variations::default();
        for i in 0..2 {
            let saved = SavedVariation::capture(s.variations(), i);
            let bytes = serde_json::to_vec(&saved).unwrap();
            saved.restore(s.game(), i, &mut lines).unwrap();
            assert_eq!(
                serde_json::to_vec(&SavedVariation::capture(&lines, i)).unwrap(),
                bytes
            );
        }
        assert!(std::ptr::eq(lines.node(0, 1), lines.node(1, 1)));
        let mut bad = SavedVariation::capture(&lines, 1);
        bad.moves[0] = "d2d4".into();
        assert!(bad.restore(s.game(), 2, &mut lines).is_err());
    }
    #[test]
    fn restores_fifteen_games_review_variations_selection_and_draft() {
        let mut s = State::fixture();
        let key = s.workspace.active.expect("review");
        s.activate_review(key);
        s.go_to(4);
        s.explore_candidate();
        let variation = s
            .variations()
            .san(s.active_variation().expect("candidate variation"));
        s.data_mut().review_tab = ReviewTab::Analysis;
        for i in 0..15 {
            s.open_play_setup();
            s.play.rating = 1400 + i * 50;
            s.play.show_eval = i % 2 == 0;
            s.play.show_feedback = i % 3 == 0;
            s.start_play();
            s.click_square(52);
            s.click_square(36);
            if i % 2 == 0 {
                s.first();
            }
        }
        s.sidebar.set_open(false);
        s.review_sidebar.set_width(376.0);
        s.import
            .pgn
            .replace_text("[Event \"Unsaved draft\"]\n\n1. d4 d5 *");
        let mut restored = roundtrip(&mut s);
        assert_eq!(restored.play.sessions.len(), 15);
        for (i, entry) in restored.play.sessions.iter().enumerate() {
            assert_eq!(entry.game.show_eval, i % 2 == 0);
            assert_eq!(entry.game.show_feedback, i % 3 == 0);
            assert!(entry.game.aid_request.is_none());
        }
        assert_eq!(restored.play.active, Some(15));
        assert_eq!(restored.play.cursor(), 0);
        assert_eq!(restored.play.game().expect("game").game.moves, ["e4"]);
        assert!(!restored.sidebar.is_open());
        assert_eq!(restored.review_sidebar.width(), 376.0);
        assert!(restored.import.pgn.text.contains("Unsaved draft"));
        assert!(restored.play.sessions.iter().all(|v| v.request.is_none()));
        restored.activate_play(2);
        assert_eq!(restored.play.cursor(), 1);
        restored.activate_review(key);
        assert_eq!(restored.review_tab(), ReviewTab::Analysis);
        assert_eq!(
            restored
                .variations()
                .san(restored.active_variation().expect("variation restored")),
            variation
        );
        assert!(restored.real_result().is_some());
    }
    #[test]
    fn restores_promotion_and_resignation_without_persisting_process_requests() {
        let mut s = State::default();
        s.start_play();
        for text in [
            "a2a4", "h7h5", "a4a5", "h5h4", "a5a6", "h4h3", "a6b7", "h3g2",
        ] {
            let g = s.play.game_mut().expect("game");
            let m = text
                .parse::<UciMove>()
                .expect("UCI")
                .to_move(g.position())
                .expect("legal move");
            g.push(m).expect("match move");
            s.play.current_mut().expect("selected match").cursor = g.moves.len();
        }
        s.click_square(9);
        s.click_square(0);
        assert_eq!(s.promotion_pending(), Some((9, 0)));
        s.open_settings();
        let mut restored = roundtrip(&mut s);
        assert_eq!(restored.page, Page::Settings);
        restored.navigate(Page::Play);
        assert_eq!(restored.promotion_pending(), Some((9, 0)));
        restored.promote(shakmaty::Role::Knight);
        assert!(
            restored
                .play
                .game()
                .expect("game")
                .game
                .moves
                .last()
                .expect("promotion")
                .contains("=N")
        );
        restored.resign_play();
        let again = roundtrip(&mut restored);
        assert_eq!(again.play.game().expect("game").reason, Some("Desistência"));
    }
    #[test]
    fn restores_incomplete_analysis_as_resumable_not_completed() {
        let mut s = State::fixture();
        s.activate_review(s.workspace.active.expect("review"));
        s.data_mut().set_result(None);
        s.data_mut().real_progress = Some((4, 17));
        s.bridge_error = None;
        let restored = roundtrip(&mut s);
        assert!(restored.real_result().is_none());
        assert_eq!(restored.real_progress(), Some((0, 17)));
        // After restore the entry packs its own resumed progress into
        // the sidebar status.
        let packed = restored
            .session_groups()
            .into_iter()
            .flat_map(|group| group.entries)
            .find_map(|entry| match entry {
                crate::session_style::SessionEntry::Review(slot) => Some(slot),
                crate::session_style::SessionEntry::Play(_) => None,
            })
            .expect("restored review is grouped");
        assert_eq!(packed.status().label(), "Em andamento");
    }
    #[test]
    fn closing_a_session_keeps_it_closed_after_reopening() {
        let mut s = State::fixture();
        let review = s.workspace.active.expect("review");
        s.open_play_setup();
        s.start_play();
        s.open_play_setup();
        s.start_play();
        s.close_play(1);
        s.close_review(review);
        let restored = roundtrip(&mut s);
        assert!(restored.workspace.reviews.is_empty());
        assert_eq!(restored.play.sessions.len(), 1);
        assert_eq!(restored.play.sessions[0].key, 2);
    }
    #[test]
    fn failed_submission_returns_the_unwritten_checkpoint() {
        let (sender, intents) = mpsc::channel();
        drop(intents);
        let (_, events) = mpsc::channel();
        let store = Store {
            sender,
            events,
            worker: None,
        };
        let result = store.save(Delta {
            pgn: Some("1. e4 *".into()),
            ..Delta::default()
        });
        assert_eq!(result.unwrap_err().pgn.as_deref(), Some("1. e4 *"));
    }

    #[test]
    fn flush_is_a_barrier_and_drop_drains_the_last_queued_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::open(path.clone(), || {});
        assert!(matches!(initial(&store), Ok(None)));
        let mut s = State::default();
        s.start_play();
        store
            .save(Delta::from_document(s.workspace_document()))
            .map_err(|_| "save")
            .unwrap();
        s.click_square(52);
        s.click_square(36);
        store
            .flush(Delta {
                sessions: vec![(
                    SessionKey::Play(1),
                    Some(SavedSession::Play(SavedPlay::capture(&s.play.sessions[0]))),
                )],
                ..Delta::default()
            })
            .expect("durable final checkpoint");
        let loaded = load_db(&path);
        assert_eq!(loaded.plays[0].game.game.moves, ["e4"]);
        s.resign_play();
        store
            .save(Delta {
                sessions: vec![(
                    SessionKey::Play(1),
                    Some(SavedSession::Play(SavedPlay::capture(&s.play.sessions[0]))),
                )],
                ..Delta::default()
            })
            .map_err(|_| "save")
            .unwrap();
        drop(store);
        assert_eq!(load_db(&path).plays[0].game.reason, Some("Desistência"));
    }

    #[test]
    fn unsupported_or_corrupt_workspaces_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        for bytes in [b"{broken".as_slice(), b"{\"version\":999}".as_slice()] {
            fs::write(&path, bytes).expect("seed invalid file");
            let store = Store::open(path.clone(), || {});
            assert!(initial(&store).is_err());
            assert!(
                store
                    .flush(Delta::from_document(State::default().workspace_document()))
                    .is_err()
            );
            drop(store);
            assert_eq!(fs::read(&path).expect("preserved file"), bytes);
            assert!(!path.with_extension("sqlite3").exists());
        }
        let db = path.with_extension("sqlite3");
        fs::write(&db, b"broken sqlite").unwrap();
        let store = Store::open(path, || {});
        assert!(initial(&store).is_err());
        assert!(store.flush(Delta::default()).is_err());
        assert_eq!(fs::read(db).unwrap(), b"broken sqlite");
    }

    #[test]
    fn migrates_legacy_order_and_keeps_original_after_incremental_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let state = crate::fixtures::play_scene(3);
        let mut doc = state.workspace_document();
        doc.plays.reverse();
        doc.globals.presentation = None;
        let original = serde_json::to_vec(&doc).unwrap();
        fs::write(&path, &original).unwrap();
        let store = Store::open(path.clone(), || {});
        assert_eq!(initial(&store).unwrap().unwrap().plays[0].key, 3);
        let order = vec![
            SessionKey::Play(3),
            SessionKey::Play(2),
            SessionKey::Review(1),
        ];
        store
            .flush(Delta {
                order: Some(order.clone()),
                sessions: vec![(SessionKey::Play(1), None)],
                ..Delta::default()
            })
            .unwrap();
        let restored = load_db(&path);
        assert_eq!(restored.session_order, order);
        assert_eq!(
            restored
                .plays
                .iter()
                .map(|entry| entry.key)
                .collect::<Vec<_>>(),
            [3, 2]
        );
        assert_eq!(fs::read(path).unwrap(), original);
    }

    #[test]
    fn failed_transaction_rolls_back_and_flush_retries_pending_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::open(path.clone(), || {});
        let mut state = crate::fixtures::play_scene(2);
        store
            .flush(Delta::from_document(state.workspace_document()))
            .unwrap();
        let mut database = rusqlite::Connection::open(path.with_extension("sqlite3")).unwrap();
        let lock = database
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        state.play.sessions[0].cursor = 0;
        state.play.sessions[0].board.flipped = true;
        let first = SavedPlay::capture(&state.play.sessions[0]);
        assert!(
            store
                .flush(Delta {
                    sessions: vec![(SessionKey::Play(1), Some(SavedSession::Play(first)))],
                    ..Delta::default()
                })
                .is_err()
        );
        assert!(!load_db(&path).plays[0].board.flipped);
        lock.rollback().unwrap();
        store
            .flush(Delta {
                pgn: Some("1. e4 *".into()),
                ..Delta::default()
            })
            .unwrap();
        let restored = load_db(&path);
        assert!(restored.plays[0].board.flipped);
        assert_eq!(restored.pgn, "1. e4 *");
        // The move record is already staged when PGN validation fails.
        assert!(
            store
                .flush(Delta {
                    pgn: Some("x".repeat(1_000_001)),
                    sessions: vec![(SessionKey::Play(1), None)],
                    ..Delta::default()
                })
                .is_err()
        );
        assert_eq!(load_db(&path).plays.len(), 2);
        store
            .flush(Delta {
                pgn: Some("1. d4 *".into()),
                ..Delta::default()
            })
            .unwrap();
        assert_eq!(load_db(&path).plays.len(), 1);
    }

    #[test]
    fn reopens_previous_checkpoint_after_writer_process_is_killed() {
        use std::process::{Command, Stdio};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::open(path.clone(), || {});
        let mut state = crate::fixtures::play_scene(2);
        state.import.pgn.replace_text("1. e4 *");
        store
            .flush(Delta::from_document(state.workspace_document()))
            .unwrap();
        drop(store);

        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "session_store::tests::interrupted_write_child",
                "--ignored",
            ])
            .env(
                "ENGINE_ROOM_INTERRUPT_TEST_PATH",
                path.with_extension("sqlite3"),
            )
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let ready = path.with_extension("ready");
        while !ready.exists()
            && std::time::Instant::now() < deadline
            && child.try_wait().unwrap().is_none()
        {
            thread::sleep(Duration::from_millis(10));
        }
        let staged = ready.exists();
        let _ = child.kill();
        child.wait().unwrap();
        assert!(
            staged,
            "child must stage uncommitted writes before being killed"
        );

        let restored = load_db(&path);
        assert_eq!(restored.pgn, "1. e4 *");
        assert_eq!(restored.plays.len(), 2);
    }

    #[test]
    #[ignore = "subprocess fixture for checkpoint interruption"]
    fn interrupted_write_child() {
        let path = PathBuf::from(std::env::var_os("ENGINE_ROOM_INTERRUPT_TEST_PATH").unwrap());
        let mut db = rusqlite::Connection::open(&path).unwrap();
        db.pragma_update(None, "cache_size", 1).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch("DELETE FROM records WHERE kind = 4")
            .unwrap();
        tx.execute(
            "UPDATE records SET payload = ?1 WHERE kind = 2",
            [serde_json::to_vec(&"x".repeat(500_000)).unwrap()],
        )
        .unwrap();
        assert!(
            path.with_file_name("workspace.sqlite3-journal")
                .metadata()
                .unwrap()
                .len()
                > 512
        );
        fs::write(path.with_extension("ready"), b"pending").unwrap();
        thread::park_timeout(Duration::from_secs(30));
        drop(tx);
    }

    #[test]
    fn stale_writer_cannot_replace_a_newer_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let first = Store::open(path.clone(), || {});
        first
            .flush(Delta::from_document(State::default().workspace_document()))
            .unwrap();
        let stale = Store::open(path.clone(), || {});
        assert!(initial(&stale).unwrap().is_some());
        first
            .flush(Delta {
                pgn: Some("1. e4 *".into()),
                ..Delta::default()
            })
            .unwrap();
        let rejected = stale.flush(Delta {
            pgn: Some("1. d4 *".into()),
            ..Delta::default()
        });
        assert!(rejected.unwrap_err().contains("outra instância"));
        assert_eq!(load_db(&path).pgn, "1. e4 *");
    }

    #[test]
    fn retries_without_another_edit_or_flush() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::open(path.clone(), || {});
        assert!(initial(&store).unwrap().is_none());
        store
            .flush(Delta::from_document(State::default().workspace_document()))
            .unwrap();
        assert!(matches!(
            store.events.recv().unwrap(),
            Event::Saved { result: Ok(()), .. }
        ));
        let mut database = rusqlite::Connection::open(path.with_extension("sqlite3")).unwrap();
        let lock = database
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        store
            .save(Delta {
                pgn: Some("1. e4 *".into()),
                ..Delta::default()
            })
            .map_err(|_| "save")
            .unwrap();
        assert!(matches!(
            store.events.recv_timeout(Duration::from_secs(3)).unwrap(),
            Event::Saved { result: Err(_), .. }
        ));
        lock.rollback().unwrap();
        assert!(matches!(
            store.events.recv_timeout(Duration::from_secs(5)).unwrap(),
            Event::Saved { result: Ok(()), .. }
        ));
        assert_eq!(load_db(&path).pgn, "1. e4 *");
    }

    #[test]
    fn corrupt_moves_and_duplicate_keys_are_rejected_before_hydration() {
        let mut s = State::default();
        s.start_play();
        let mut doc = s.workspace_document();
        doc.plays[0].moves.push("e2e5".into());
        assert!(doc.hydrate().is_err());
        let mut doc = s.workspace_document();
        doc.plays.push(doc.plays[0].clone());
        assert!(doc.hydrate().is_err());
    }

    #[test]
    fn parallel_restore_keeps_order_and_reports_the_first_failure() {
        // Early items are the slowest, so completion order differs from input.
        let slow = |i: u64| {
            thread::sleep(Duration::from_micros((40 - i) * 50));
            Ok(i)
        };
        let all: Vec<u64> = (0..40).collect();
        assert_eq!(map_sessions(all.clone(), slow).unwrap(), all);
        let failing = |i: u64| {
            slow(i).and_then(|i| {
                if i % 10 == 7 {
                    Err(format!("falha {i}"))
                } else {
                    Ok(i)
                }
            })
        };
        assert_eq!(map_sessions(all, failing).unwrap_err(), "falha 7");
        assert!(map_sessions(Vec::<u64>::new(), slow).unwrap().is_empty());
    }

    #[test]
    fn many_reviews_reopen_from_the_database_with_results_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.sqlite3");
        let legacy = dir.path().join("workspace.json");
        let mut document = State::fixture().workspace_document();
        let template = document.reviews[0].clone();
        document.reviews = (1..=12)
            .rev()
            .map(|key| SavedReview {
                key,
                ..template.clone()
            })
            .collect();
        document.session_order.clear();
        drop(benchmark_writer(path.clone(), document));
        let (_, restored, seed) = Database::load(&path, &legacy).unwrap();
        let restored = restored.unwrap();
        assert!(seed.is_empty(), "an existing database is not rewritten");
        let keys: Vec<_> = restored.reviews.iter().map(|r| r.key).collect();
        assert_eq!(keys, (1..=12).rev().collect::<Vec<_>>());
        assert!(
            restored
                .reviews
                .iter()
                .all(|r| r.persisted().config.initial_result.is_some())
        );

        // One corrupt review still refuses the whole workspace.
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute(
            "UPDATE records SET payload = x'7B' WHERE kind = 3 AND key = '5'",
            [],
        )
        .unwrap();
        drop(db);
        let error = Database::load(&path, &legacy)
            .err()
            .expect("corrupt review");
        assert!(error.contains("Sessões inválidas"), "{error}");
    }
}

#[cfg(test)]
mod perf_fixture {
    #[test]
    #[ignore = "writes the reproducible startup workspace fixture on request"]
    fn write_startup_fixture() {
        let path = std::env::var_os("ENGINE_ROOM_PERF_WORKSPACE").expect("set fixture output path");
        let mut state = crate::fixtures::play_scene(15);
        // The usability benches activate session 1 in their resets, so the restored
        // workspace must open on it: row 1 is the only sidebar row every launch builds.
        state.activate_play(1);
        let doc = state.workspace_document();
        std::fs::write(path, serde_json::to_vec(&doc).expect("fixture JSON"))
            .expect("write fixture");
    }

    #[test]
    #[ignore = "writes the 200-ply review usability fixture on request"]
    fn write_review_fixture() {
        let path = std::env::var_os("ENGINE_ROOM_PERF_REVIEW").expect("set fixture output path");
        let mut state = crate::state::State::fixture();
        let pgn = format!("{} *", "Nf3 Nf6 Ng1 Ng8 ".repeat(50));
        state.data_mut().game = crate::game::parse(&pgn).expect("long headless game is legal");
        state.data_mut().set_result(None);
        state.data_mut().real_progress = None;
        state.import.pgn.replace_text(pgn);
        state.prepare();
        state.start_review();
        state.bridge_error = None;
        let doc = state.workspace_document();
        std::fs::write(path, serde_json::to_vec(&doc).expect("fixture JSON"))
            .expect("write fixture");
    }

    /// Startup cost of a saved workspace: `load` runs on the storage thread
    /// (SQLite, JSON, replay and validation), `apply` on the UI thread.
    #[test]
    #[ignore = "opt-in restore metrics"]
    fn restore_metrics_workspace() {
        use super::{Database, SavedReview, benchmark_writer};
        use crate::state::State;
        use engineroom_metrics::{Kind, Report, Samples, alloc};
        use std::time::Instant;
        const ROUNDS: usize = 12;
        let report = Report::from_env("restore");
        let template = State::fixture_with(&crate::fixtures::long_pgn(80)).workspace_document();
        for count in [1, 8, 32, 100] {
            let dir = tempfile::tempdir().unwrap();
            let legacy = dir.path().join("workspace.json");
            let path = legacy.with_extension("sqlite3");
            let mut document = template.clone();
            document.session_order.clear();
            document.reviews = (1..=count)
                .map(|key| SavedReview {
                    key,
                    ..template.reviews[0].clone()
                })
                .collect();
            document.globals.active_review = Some(1);
            drop(benchmark_writer(path.clone(), document));
            let [mut load, mut apply, mut peak] = [(); 3].map(|()| Samples::default());
            for round in 0..ROUNDS {
                alloc::reset_peak();
                let live = alloc::live_bytes();
                let start = Instant::now();
                let (_, restored, _) = Database::load(&path, &legacy).unwrap();
                let loaded = start.elapsed();
                let grown = alloc::peak_bytes().saturating_sub(live);
                let mut state = State::default();
                let start = Instant::now();
                state.restore_workspace(*restored.expect("saved workspace"));
                let applied = start.elapsed();
                assert_eq!(state.workspace.reviews.len(), count as usize);
                if round >= 2 {
                    load.push(loaded.as_micros() as u64);
                    apply.push(applied.as_micros() as u64);
                    peak.push(grown as u64);
                }
            }
            let case = format!("workspace-{count}");
            report.summary(&case, "load", "us", Kind::Timing, &load.summary());
            report.summary(&case, "apply_ui", "us", Kind::Timing, &apply.summary());
            report.summary(&case, "peak_live", "bytes", Kind::Memory, &peak.summary());
        }
    }
}
