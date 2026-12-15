//! Local games against Stockfish, independent of review and variation state.
use crate::features::board::{BoardIntent, BoardView, Persisted};
use crate::game::Game;
use engineroom_backend::runtime::BackendError;
use shakmaty::{Chess, Color, EnPassantMode, Move, Position, fen::Fen, san::SanPlus, uci::UciMove};

pub const MIN_ELO: u32 = 1320;
pub const MAX_ELO: u32 = 3190;
// Only the bundled Stockfish 19 native range is exported as Elo metadata.
const NATIVE_ELO: std::ops::RangeInclusive<u32> = 1320..=3190;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Side {
    #[default]
    White,
    Black,
    Random,
}

/// One match against Stockfish: the single owner of its board, cursor,
/// engine request and view state. `Play` only selects one by key; nothing
/// is copied in or out when the selection changes.
#[derive(Clone)]
pub struct PlaySession {
    pub request: Option<u64>,
    pub key: u64,
    /// Session-local folder membership, shared with review sessions.
    pub folder_id: Option<String>,
    pub game: Match,
    pub cursor: usize,
    pub error: Option<String>,
    /// Board presentation. Orientation and the pending promotion are saved;
    /// the square selection and the compact list are reset on activation.
    pub board: BoardView,
}

impl PlaySession {
    /// Board fields a match writes to its checkpoint.
    pub(crate) const BOARD: Persisted = Persisted::OrientationAndPromotion;

    pub fn new(key: u64, game: Match) -> Self {
        Self {
            request: None,
            key,
            folder_id: None,
            board: BoardView {
                flipped: game.human.is_black(),
                ..BoardView::default()
            },
            game,
            cursor: 0,
            error: None,
        }
    }
    /// Whether the human may move on the visible board right now.
    pub fn can_move(&self) -> bool {
        self.game.human_turn() && self.cursor == self.game.moves.len() && self.request.is_none()
    }
    /// Whether the engine owes this match a reply that has not been requested.
    pub fn awaits_engine(&self) -> bool {
        self.game.result.is_none()
            && !self.game.human_turn()
            && self.request.is_none()
            && self.error.is_none()
    }
    /// Changes saved fields; the caller marks the match (`current_mut`).
    pub fn push_move(&mut self, m: Move) {
        self.error = self.game.push(m).err();
        self.cursor = self.game.moves.len();
        self.board.apply(BoardIntent::Select(None), Self::BOARD);
    }
    /// Applies the engine reply. A reader following the live end of the
    /// game keeps following it; one browsing history stays where it is.
    pub fn apply_engine_reply(&mut self, result: Result<String, String>) {
        self.request = None;
        let following = self.cursor == self.game.moves.len();
        self.error = result.and_then(|text| self.game.engine_move(&text)).err();
        if following {
            self.cursor = self.game.moves.len();
        }
    }
    pub fn apply_aid(&mut self, result: Result<Vec<(usize, i32)>, String>) {
        self.game.aid_request = None;
        match result {
            Ok(scores) => {
                self.game
                    .evaluations
                    .resize(self.game.game.positions().len(), None);
                for (ply, cp) in scores {
                    if let Some(value) = self.game.evaluations.get_mut(ply) {
                        *value = Some(cp);
                    }
                }
            }
            Err(error) => self.game.aid_error = Some(error),
        }
    }
    /// Changes the saved cursor and may clear the saved promotion; the
    /// caller marks the match (`current_mut`).
    pub fn go_to(&mut self, ply: usize) {
        self.cursor = ply.min(self.game.moves.len());
        self.board.apply(BoardIntent::ClearInput, Self::BOARD);
    }
    /// Changes the saved result and may clear the saved promotion; the
    /// caller marks the match (`current_mut`).
    pub fn resign(&mut self) {
        self.game.resign();
        self.board.apply(BoardIntent::ClearInput, Self::BOARD);
    }
}

/// Board controls used while the Play page shows no match (setup screen).
/// Writes land here and are discarded by the next match; no session reads it.
pub type IdleBoard = BoardView;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaySetup {
    #[default]
    Normal,
    SpecialModes,
    Draw,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PlayMode {
    #[default]
    Normal,
    Draw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opponent {
    Rated(u32),
    Draw,
}

/// Setup choices plus the open matches, selected by key.
pub struct Play {
    pub setup: PlaySetup,
    pub show_eval: bool,
    pub show_feedback: bool,
    /// Separate choices preserve the pending normal-match configuration.
    pub draw_side: Side,
    pub draw_show_eval: bool,
    pub draw_show_feedback: bool,
    pub sessions: crate::checkpoint_entries::Entries<PlaySession>,
    /// Key of the selected match. It stays selected while another page is
    /// visible; `Page::Play` shows it again on return.
    pub active: Option<u64>,
    pub next_key: u64,
    pub rating: u32,
    pub side: Side,
    /// Last issued engine request id, shared by moves and training aids.
    pub request: u64,
    pub idle: IdleBoard,
}
impl Default for Play {
    fn default() -> Self {
        Self {
            setup: PlaySetup::Normal,
            show_eval: false,
            show_feedback: false,
            draw_side: Side::White,
            draw_show_eval: false,
            draw_show_feedback: false,
            sessions: Default::default(),
            active: None,
            next_key: 0,
            rating: 1500,
            side: Side::White,
            request: 0,
            idle: IdleBoard::default(),
        }
    }
}

impl Play {
    pub fn session_index(&self, key: u64) -> Option<usize> {
        self.sessions.iter().position(|entry| entry.key == key)
    }
    pub fn session(&self, key: u64) -> Option<&PlaySession> {
        self.sessions.iter().find(|entry| entry.key == key)
    }
    pub fn session_mut(&mut self, key: u64) -> Option<&mut PlaySession> {
        let index = self.session_index(key)?;
        self.sessions.get_mut(index)
    }
    /// The selected match, read in place.
    pub fn current(&self) -> Option<&PlaySession> {
        self.session(self.active?)
    }
    pub fn current_mut(&mut self) -> Option<&mut PlaySession> {
        let key = self.active?;
        self.session_mut(key)
    }
    pub fn game(&self) -> Option<&Match> {
        self.current().map(|entry| &entry.game)
    }
    pub fn game_mut(&mut self) -> Option<&mut Match> {
        self.current_mut().map(|entry| &mut entry.game)
    }
    pub fn cursor(&self) -> usize {
        self.current().map_or(0, |entry| entry.cursor)
    }
    /// The selected match is waiting for the engine's reply.
    pub fn thinking(&self) -> bool {
        self.current().is_some_and(|entry| entry.request.is_some())
    }
    pub fn error(&self) -> Option<&String> {
        self.current()?.error.as_ref()
    }
    pub fn next_request(&mut self) -> u64 {
        self.request += 1;
        self.request
    }
    /// Applies `update` to the selected match. The update reports whether
    /// it touched saved data, so unsaved fields never mark the match.
    pub fn update_current<R>(
        &mut self,
        update: impl FnOnce(&mut PlaySession) -> (R, bool),
    ) -> Option<R> {
        let index = self.session_index(self.active?)?;
        Some(self.sessions.update(index, update))
    }
    pub fn request_index(&self, request: u64) -> Option<usize> {
        self.sessions
            .iter()
            .position(|entry| entry.request == Some(request))
    }
    pub fn aid_request_index(&self, request: u64) -> Option<usize> {
        self.sessions
            .iter()
            .position(|entry| entry.game.aid_request == Some(request))
    }
}

#[derive(Clone)]
pub struct Match {
    pub mode: PlayMode,
    pub show_eval: bool,
    pub show_feedback: bool,
    pub evaluations: Vec<Option<i32>>,
    pub aid_request: Option<u64>,
    pub aid_error: Option<String>,
    pub game: Game,
    pub human: Color,
    /// Rating recorded in the saved match and its PGN; never rewritten.
    pub rating: u32,
    /// Rating actually sent to the engine when continuing an out-of-range legacy match.
    pub search_rating: u32,
    pub moves: Vec<Move>,
    pub result: Option<&'static str>,
    pub reason: Option<&'static str>,
}
impl Match {
    pub fn new(human: Color, rating: u32) -> Self {
        let mut game = Game::empty();
        let engine = format!("Stockfish {rating}");
        (game.white, game.black) = if human.is_white() {
            ("Você".into(), engine)
        } else {
            (engine, "Você".into())
        };
        game.ratings[usize::from(human.is_white())] =
            NATIVE_ELO.contains(&rating).then(|| rating.to_string());
        game.event = "Partida contra Stockfish".into();
        Self {
            mode: PlayMode::Normal,
            show_eval: false,
            show_feedback: false,
            evaluations: Vec::new(),
            aid_request: None,
            aid_error: None,
            game,
            human,
            rating,
            search_rating: rating.clamp(MIN_ELO, MAX_ELO),
            moves: Vec::new(),
            result: None,
            reason: None,
        }
    }
    pub fn rating_notice(&self) -> Option<String> {
        (self.mode == PlayMode::Normal && self.rating != self.search_rating).then(|| {
            format!(
                "Partida antiga: Elo original {}. O motor usará {} Elo daqui em diante.",
                self.rating, self.search_rating
            )
        })
    }
    pub fn set_mode(&mut self, mode: PlayMode) {
        self.mode = mode;
        if mode == PlayMode::Draw {
            let opponent = "Stockfish · Busca pelo empate".to_owned();
            if self.human.is_white() {
                self.game.black = opponent;
            } else {
                self.game.white = opponent;
            }
            self.game.ratings = [None, None];
            self.game.event = "Busca pelo empate".into();
        }
    }
    pub fn opponent_label(&self) -> String {
        match self.mode {
            PlayMode::Normal => format!("Stockfish {}", self.rating),
            PlayMode::Draw => "Busca pelo empate".into(),
        }
    }
    pub fn opponent(&self) -> Opponent {
        match self.mode {
            PlayMode::Normal => Opponent::Rated(self.search_rating),
            PlayMode::Draw => Opponent::Draw,
        }
    }
    pub fn position(&self) -> &Chess {
        self.game
            .positions()
            .last()
            .expect("a match always has its starting position")
    }
    pub fn human_turn(&self) -> bool {
        self.result.is_none() && self.position().turn() == self.human
    }
    pub fn push(&mut self, m: Move) -> Result<(), String> {
        if self.result.is_some() || !self.position().is_legal(m) {
            return Err("O motor retornou um lance inválido.".into());
        }
        let san = SanPlus::from_move(self.position().clone(), m).to_string();
        let mut next = self.position().clone();
        next.play_unchecked(m);
        self.game.record_packed_move(m, next.is_check());
        self.game.moves.push(san);
        self.moves.push(m);
        self.game.push_position(next);
        self.finish_if_terminal();
        Ok(())
    }
    pub fn engine_move(&mut self, text: &str) -> Result<(), String> {
        if self.human_turn() || self.result.is_some() {
            return Err("Resposta do motor fora de turno.".into());
        }
        let m = text
            .parse::<UciMove>()
            .map_err(|e| e.to_string())?
            .to_move(self.position())
            .map_err(|e| e.to_string())?;
        self.push(m)
    }
    fn finish_if_terminal(&mut self) {
        let p = self.position();
        let terminal = if p.is_checkmate() {
            Some((
                if p.turn().is_white() { "0-1" } else { "1-0" },
                "Xeque-mate",
            ))
        } else if p.is_stalemate() {
            Some(("1/2-1/2", "Afogamento"))
        } else if p.is_insufficient_material() {
            Some(("1/2-1/2", "Material insuficiente"))
        } else if p.halfmoves() >= 100 {
            Some(("1/2-1/2", "Regra dos 50 lances"))
        } else {
            let fen = repetition_key(p);
            let repeats = self
                .game
                .positions()
                .iter()
                .filter(|p| repetition_key(p) == fen)
                .count();
            (repeats >= 3).then_some(("1/2-1/2", "Repetição tripla"))
        };
        if let Some((result, reason)) = terminal {
            self.result = Some(result);
            self.reason = Some(reason);
        }
    }
    pub fn resign(&mut self) {
        if self.result.is_none() {
            self.result = Some(if self.human.is_white() { "0-1" } else { "1-0" });
            self.reason = Some("Desistência");
        }
    }
    pub fn position_command(&self) -> String {
        let moves = self
            .moves
            .iter()
            .map(|m| UciMove::from_standard(*m).to_string())
            .collect::<Vec<_>>()
            .join(" ");
        if moves.is_empty() {
            "position startpos".into()
        } else {
            format!("position startpos moves {moves}")
        }
    }
    pub fn pgn(&self) -> String {
        let result = self.result.unwrap_or("*");
        let rating_tag = if self.human.is_white() {
            "BlackElo"
        } else {
            "WhiteElo"
        };
        let rating = if self.mode == PlayMode::Normal && NATIVE_ELO.contains(&self.rating) {
            format!("[{rating_tag} \"{}\"]\n", self.rating)
        } else {
            String::new()
        };
        let mut pgn = format!(
            "[Event \"{}\"]\n[White \"{}\"]\n[Black \"{}\"]\n{rating}[Result \"{result}\"]\n\n",
            self.game.event, self.game.white, self.game.black
        );
        for (i, san) in self.game.moves.iter().enumerate() {
            if i % 2 == 0 {
                pgn.push_str(&format!("{}. ", i / 2 + 1));
            }
            pgn.push_str(san);
            pgn.push(' ');
        }
        pgn.push_str(result);
        pgn
    }
}
fn repetition_key(p: &Chess) -> String {
    Fen::from_position(p, EnPassantMode::Legal)
        .to_string()
        .split_whitespace()
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Makes a bounded, cancellable move request and always awaits engine teardown.
pub async fn best_move(
    factory: &dyn engineroom_backend::review::engine::EngineFactory,
    cancel: &engineroom_backend::review::engine::Cancellation,
    rating: u32,
    position: &str,
) -> Result<String, BackendError> {
    let mut port = factory.acquire(cancel).await?;
    let result = search(port.as_mut(), cancel, rating, position).await;
    port.shutdown().await;
    result
}

/// Selects a move using the match's immutable opponent objective.
pub async fn opponent_move(
    factory: &dyn engineroom_backend::review::engine::EngineFactory,
    cancel: &engineroom_backend::review::engine::Cancellation,
    opponent: Opponent,
    position: &str,
) -> Result<String, BackendError> {
    match opponent {
        Opponent::Rated(rating) => best_move(factory, cancel, rating, position).await,
        Opponent::Draw => {
            let mut port = factory.acquire(cancel).await?;
            let result = draw_search(port.as_mut(), cancel, position).await;
            port.shutdown().await;
            result
        }
    }
}

fn draw_candidate(
    ranks: Vec<Option<(engineroom_backend::review::types::PackedMove, i32)>>,
) -> Option<String> {
    let mut candidates = ranks
        .into_iter()
        .map(|rank| rank.map(|(m, cp)| (m.to_string(), cp)))
        .collect::<Option<Vec<_>>>()?;
    candidates.sort_unstable();
    if candidates.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    // min_by_key keeps the first move on ties, in lexical UCI order.
    candidates
        .into_iter()
        .min_by_key(|(_, cp)| cp.unsigned_abs())
        .map(|(m, _)| m)
}

/// Resets what a previous Play job may have left on a reused engine.
///
/// The factory may hand back the process of the last move, still limited
/// to that opponent's Elo. `configure` skips `Threads` at one thread, so
/// set it explicitly and start from an empty hash as a fresh process would.
async fn full_strength(
    port: &mut dyn engineroom_backend::review::engine::EnginePort,
    cancel: &engineroom_backend::review::engine::Cancellation,
) -> Result<(), BackendError> {
    use engineroom_backend::review::engine;
    for command in [
        "setoption name Threads value 1",
        "setoption name UCI_LimitStrength value false",
        "ucinewgame",
    ] {
        engine::send(port, command, cancel).await?;
    }
    engine::ask(port, "isready", "readyok", 10_000, cancel).await?;
    Ok(())
}

async fn draw_search(
    port: &mut dyn engineroom_backend::review::engine::EnginePort,
    cancel: &engineroom_backend::review::engine::Cancellation,
    position: &str,
) -> Result<String, BackendError> {
    use engineroom_backend::review::engine;

    let mut board = Chess::default();
    let tail = position
        .strip_prefix("position startpos")
        .ok_or_else(|| BackendError::Job("Posição de partida inválida.".into()))?;
    if !tail.is_empty() {
        let moves = tail
            .strip_prefix(" moves ")
            .ok_or_else(|| BackendError::Job("Lista de lances inválida.".into()))?;
        for text in moves.split_whitespace() {
            let m = text
                .parse::<UciMove>()
                .map_err(|e| BackendError::Job(e.to_string()))?
                .to_move(&board)
                .map_err(|e| BackendError::Job(e.to_string()))?;
            board.play_unchecked(m);
        }
    }
    let count = board.legal_moves().len();
    if count == 0 {
        return Err(BackendError::Job("A posição não tem lances legais.".into()));
    }
    engine::configure(port, Some(1), Some(32), count as u32, cancel).await?;
    full_strength(port, cancel).await?;
    engine::send(port, position, cancel).await?;
    let read = async {
        engine::send(port, "go movetime 1500", cancel).await?;
        let mut depths = std::collections::BTreeMap::new();
        loop {
            let line = port.next().await?;
            if let Some(info) = engine::parse_info(&line)
                && let (Some(depth), Some(text)) = (info.depth, info.pv.first())
                && text.uci().to_move(&board).is_ok()
                && (1..=count as u32).contains(&info.multipv)
            {
                // Depth can be sparse. Rank is bounded by the legal move count.
                let ranks = depths.entry(depth).or_insert_with(|| vec![None; count]);
                ranks[info.multipv as usize - 1] = Some((*text, info.cp));
            }
            if line.starts_with("bestmove ") {
                break;
            }
        }
        depths
            .into_values()
            .rev()
            .find_map(draw_candidate)
            .ok_or_else(|| {
                BackendError::Job("Stockfish não completou a avaliação dos candidatos.".into())
            })
    };
    tokio::select! {
        _ = cancel.cancelled() => Err(BackendError::Job("Partida interrompida.".into())),
        result = tokio::time::timeout(std::time::Duration::from_secs(15), read) => result.unwrap_or_else(|_| Err(BackendError::Job("Stockfish excedeu o tempo de resposta.".into()))),
    }
}

async fn search(
    port: &mut dyn engineroom_backend::review::engine::EnginePort,
    cancel: &engineroom_backend::review::engine::Cancellation,
    rating: u32,
    position: &str,
) -> Result<String, BackendError> {
    use engineroom_backend::review::engine;
    let options = engine::ask(port, "uci", "uciok", 10_000, cancel).await?;
    if !options
        .iter()
        .any(|line| line.starts_with("option name UCI_LimitStrength type check "))
    {
        return Err(BackendError::Job(
            "Este motor não oferece limitação de força por Elo.".into(),
        ));
    }
    let elo = options
        .iter()
        .find(|line| line.starts_with("option name UCI_Elo type spin "))
        .ok_or_else(|| BackendError::Job("Este motor não oferece UCI_Elo.".into()))?;
    let words: Vec<_> = elo.split_whitespace().collect();
    let bound = |name| {
        words
            .windows(2)
            .find(|pair| pair[0] == name)
            .and_then(|pair| pair[1].parse::<u32>().ok())
    };
    let min = bound("min").ok_or_else(|| BackendError::Job("Limite Elo inválido.".into()))?;
    let max = bound("max").ok_or_else(|| BackendError::Job("Limite Elo inválido.".into()))?;
    if !(MIN_ELO..=MAX_ELO).contains(&rating) || !(min..=max).contains(&rating) {
        return Err(BackendError::Job(format!(
            "Escolha um Elo entre {MIN_ELO} e {MAX_ELO}, dentro dos limites do motor ({min}–{max})."
        )));
    }
    for command in [
        "setoption name Threads value 1".to_string(),
        "setoption name Hash value 32".into(),
        "setoption name MultiPV value 1".into(),
        "setoption name UCI_LimitStrength value true".into(),
        format!("setoption name UCI_Elo value {}", rating),
        "ucinewgame".into(),
    ] {
        engine::send(port, &command, cancel).await?;
    }
    engine::ask(port, "isready", "readyok", 10_000, cancel).await?;
    engine::send(port, position, cancel).await?;
    let read = async {
        engine::send(port, "go movetime 1000", cancel).await?;
        loop {
            let line = port.next().await?;
            if let Some(best) = line.strip_prefix("bestmove ") {
                return best
                    .split_whitespace()
                    .next()
                    .map(str::to_owned)
                    .ok_or_else(|| BackendError::Job("Stockfish não retornou um lance.".into()));
            }
        }
    };
    tokio::select! {
        _ = cancel.cancelled() => Err(BackendError::Job("Partida interrompida.".into())),
        result = tokio::time::timeout(std::time::Duration::from_secs(15), read) => result.unwrap_or_else(|_| Err(BackendError::Job("Stockfish excedeu o tempo de resposta.".into()))),
    }
}

/// A training-aid input: either a position to evaluate or a game already
/// adjudicated as a draw, whose score is zero regardless of engine output.
#[derive(Clone, Debug)]
pub enum AidPosition {
    Fen(String),
    DecidedDraw,
}

/// Evaluates optional training aids at full strength, independently of opponent rating.
pub async fn evaluate_aids(
    factory: &dyn engineroom_backend::review::engine::EngineFactory,
    cancel: &engineroom_backend::review::engine::Cancellation,
    positions: Vec<(usize, AidPosition)>,
) -> Result<Vec<(usize, i32)>, BackendError> {
    use engineroom_backend::{db::mode::Mode, review::engine};
    let mut port = factory.acquire(cancel).await?;
    let result = async {
        engine::configure(port.as_mut(), Some(1), Some(32), 1, cancel).await?;
        full_strength(port.as_mut(), cancel).await?;
        let mut scores = Vec::new();
        for (ply, position) in positions {
            let cp = match position {
                // Repetition, fifty-move rule and insufficient material are decided
                // by the match adjudicator; a raw FEN cannot express that history.
                AidPosition::DecidedDraw => 0,
                AidPosition::Fen(fen) => {
                    let parsed: Fen = fen
                        .parse()
                        .map_err(|_| BackendError::Job("FEN inválida.".into()))?;
                    let board: Chess = parsed
                        .into_position(shakmaty::CastlingMode::Standard)
                        .map_err(|_| BackendError::Job("Posição inválida.".into()))?;
                    let cp = if board.is_checkmate() {
                        -100_000
                    } else if board.is_stalemate() || board.is_insufficient_material() {
                        0
                    } else {
                        engine::evaluate(port.as_mut(), &fen, Mode::Time, 250, 10_000, cancel)
                            .await?
                            .cp
                    };
                    if board.turn().is_white() {
                        cp
                    } else {
                        cp.saturating_neg()
                    }
                }
            };
            scores.push((ply, cp));
        }
        Ok(scores)
    }
    .await;
    port.shutdown().await;
    result
}

impl Match {
    /// Requests only the visible position or its predecessor, then the latest move pair.
    /// Each request releases the engine after one score instead of replaying history.
    pub fn next_aid_position(&self, cursor: usize) -> Option<(usize, AidPosition)> {
        let last = self.game.positions().len().checked_sub(1)?;
        let cursor = cursor.min(last);
        [
            Some(cursor),
            self.show_feedback.then(|| cursor.checked_sub(1)).flatten(),
            Some(last),
            self.show_feedback.then(|| last.checked_sub(1)).flatten(),
        ]
        .into_iter()
        .flatten()
        .find(|ply| self.evaluations.get(*ply).is_none_or(Option::is_none))
        .and_then(|ply| {
            self.game.positions().get(ply).map(|p| {
                let position = if ply == last && self.result == Some("1/2-1/2") {
                    AidPosition::DecidedDraw
                } else {
                    AidPosition::Fen(engineroom_backend::review::core::fen(p))
                };
                (ply, position)
            })
        })
    }

    pub fn training_classification(
        &self,
        ply: usize,
    ) -> Option<crate::review_data::Classification> {
        use engineroom_backend::review::scoring;
        let before = self.evaluations.get(ply.checked_sub(1)?)?.as_ref()?;
        let after = self.evaluations.get(ply)?.as_ref()?;
        let loss = if self
            .game
            .positions()
            .get(ply.checked_sub(1)?)?
            .turn()
            .is_white()
        {
            scoring::win_pct(*before) - scoring::win_pct(*after)
        } else {
            scoring::win_pct(*after) - scoring::win_pct(*before)
        };
        Some(crate::state::display_classification(scoring::classify(
            loss.max(0.0),
            false,
        )))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn draw_ranks_require_distinct_complete_moves_and_break_ties_lexically() {
        let a = Some(("e2e4".parse().unwrap(), -10));
        let b = Some(("d2d4".parse().unwrap(), 10));
        assert_eq!(super::draw_candidate(vec![a, None]), None);
        assert_eq!(super::draw_candidate(vec![a, a]), None);
        assert_eq!(super::draw_candidate(vec![a, b]).as_deref(), Some("d2d4"));
    }

    use super::*;
    use engineroom_backend::review::{
        engine::{Cancellation, EngineFactory, EnginePort, Task},
        types::Result as EngineResult,
    };
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    fn play(game: &mut Match, moves: &[&str]) {
        for text in moves {
            let m = text
                .parse::<UciMove>()
                .expect("UCI move")
                .to_move(game.position())
                .expect("legal move");
            game.push(m).expect("match accepts move");
        }
    }
    struct DrawFake {
        commands: Arc<Mutex<Vec<String>>>,
        cancel_on_go: Option<tokio::sync::watch::Sender<bool>>,
    }
    impl EngineFactory for DrawFake {
        fn acquire<'a>(
            &'a self,
            _: &'a Cancellation,
        ) -> Task<'a, EngineResult<Box<dyn EnginePort>>> {
            Box::pin(async move {
                Ok(Box::new(Port {
                    commands: self.commands.clone(),
                    lines: ["uciok", "readyok", "readyok", "readyok", "bestmove e2e4"]
                        .map(str::to_owned)
                        .into(),
                    cancel_on_go: self.cancel_on_go.clone(),
                }) as Box<dyn EnginePort>)
            })
        }
    }
    #[test]
    fn draw_failure_and_cancellation_always_await_shutdown() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        for cancelled in [false, true] {
            let (tx, closed) = tokio::sync::watch::channel(false);
            let commands = Arc::new(Mutex::new(Vec::new()));
            let factory = DrawFake {
                commands: commands.clone(),
                cancel_on_go: cancelled.then_some(tx),
            };
            let result = rt.block_on(opponent_move(
                &factory,
                &Cancellation {
                    closed,
                    revision: None,
                },
                Opponent::Draw,
                "position startpos",
            ));
            assert!(
                result.is_err(),
                "missing candidates or cancellation must fail"
            );
            assert_eq!(
                commands
                    .lock()
                    .expect("commands")
                    .last()
                    .map(String::as_str),
                Some("shutdown")
            );
        }
    }

    #[test]
    fn draw_search_chooses_nearest_zero_from_last_complete_depth() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let (_tx, closed) = tokio::sync::watch::channel(false);
        let cancel = Cancellation {
            closed,
            revision: None,
        };
        let commands = Arc::new(Mutex::new(Vec::new()));
        let moves = Chess::default().legal_moves();
        let mut lines: VecDeque<String> = ["uciok", "readyok", "readyok", "readyok"]
            .map(str::to_owned)
            .into();
        for (i, m) in moves.iter().enumerate() {
            let cp = if i == 3 { -2 } else { 100 + i as i32 };
            lines.push_back(format!(
                "info depth 1 multipv {} score cp {cp} pv {}",
                i + 1,
                UciMove::from_standard(*m)
            ));
        }
        lines.push_back(format!(
            "info depth 2 multipv 1 score cp 0 pv {}",
            UciMove::from_standard(moves[0])
        ));
        lines.push_back("bestmove e2e4".into());
        let mut port = Port {
            commands: commands.clone(),
            lines,
            cancel_on_go: None,
        };
        let chosen = rt
            .block_on(draw_search(&mut port, &cancel, "position startpos"))
            .expect("draw search");
        assert_eq!(chosen, UciMove::from_standard(moves[3]).to_string());
        let commands = commands.lock().expect("commands");
        assert!(commands.contains(&"setoption name MultiPV value 20".into()));
        assert!(!commands.iter().any(|c| c.contains("UCI_Elo")));
    }

    fn draw_header() -> VecDeque<String> {
        ["uciok", "readyok", "readyok", "readyok"]
            .map(str::to_owned)
            .into()
    }

    fn board_after(position: &str) -> Chess {
        let mut board = Chess::default();
        if let Some(moves) = position.strip_prefix("position startpos moves ") {
            for text in moves.split_whitespace() {
                let m = text
                    .parse::<UciMove>()
                    .expect("UCI move")
                    .to_move(&board)
                    .expect("legal history move");
                board.play_unchecked(m);
            }
        }
        board
    }

    fn run_draw_search(lines: VecDeque<String>, position: &str) -> Result<String, BackendError> {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let (_tx, closed) = tokio::sync::watch::channel(false);
        let mut port = Port {
            commands: Arc::new(Mutex::new(Vec::new())),
            lines,
            cancel_on_go: None,
        };
        rt.block_on(draw_search(
            &mut port,
            &Cancellation {
                closed,
                revision: None,
            },
            position,
        ))
    }

    fn complete_depth(board: &Chess, depth: u32, score: impl Fn(usize) -> String) -> Vec<String> {
        board
            .legal_moves()
            .iter()
            .enumerate()
            .map(|(i, m)| {
                format!(
                    "info depth {depth} multipv {} score {} pv {}",
                    i + 1,
                    score(i),
                    UciMove::from_standard(*m)
                )
            })
            .collect()
    }

    #[test]
    fn draw_search_distinguishes_mate_scores_from_centipawns() {
        let board = Chess::default();
        let moves: Vec<_> = board.legal_moves().iter().copied().collect();
        let mut lines = draw_header();
        lines.extend(complete_depth(&board, 1, |i| match i {
            0 => "mate 2".into(),
            1 => "mate -5".into(),
            2 => "cp -2".into(),
            _ => "cp 100".into(),
        }));
        lines.push_back("bestmove e2e4".into());
        assert_eq!(
            run_draw_search(lines, "position startpos").expect("nearest zero"),
            UciMove::from_standard(moves[2]).to_string()
        );

        // With only mates, the most distant mate has the smallest magnitude.
        for score in ["mate -8", "mate 8"] {
            let mut lines = draw_header();
            lines.extend(complete_depth(&board, 1, |i| {
                if i == 0 {
                    score.into()
                } else {
                    "mate 1".into()
                }
            }));
            lines.push_back("bestmove e2e4".into());
            assert_eq!(
                run_draw_search(lines, "position startpos").expect("mate comparison"),
                UciMove::from_standard(moves[0]).to_string(),
                "score {score}"
            );
        }
    }

    #[test]
    fn draw_search_rejects_incomplete_duplicate_illegal_and_out_of_range_roots() {
        let board = Chess::default();
        let legal: Vec<_> = board.legal_moves().iter().copied().collect();
        let valid = complete_depth(&board, 1, |_| "cp 20".into());
        let root = |i: usize| UciMove::from_standard(legal[i]).to_string();
        let cases: Vec<Vec<String>> = vec![
            valid[..valid.len() - 1].to_vec(),
            valid
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    if i == 1 {
                        line.replace(&root(1), &root(0))
                    } else {
                        line.clone()
                    }
                })
                .collect(),
            valid
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    if i == 2 {
                        line.replace(&root(2), "e2e5")
                    } else {
                        line.clone()
                    }
                })
                .collect(),
            valid
                .iter()
                .enumerate()
                .map(|(i, line)| {
                    if i == 3 {
                        line.replace("multipv 4", "multipv 21")
                    } else {
                        line.clone()
                    }
                })
                .collect(),
        ];
        for (index, case) in cases.into_iter().enumerate() {
            let mut lines = draw_header();
            lines.extend(case);
            lines.push_back("bestmove e2e4".into());
            assert!(
                run_draw_search(lines, "position startpos").is_err(),
                "case {index} must not count as a complete candidate set"
            );
        }
    }

    #[test]
    fn draw_search_breaks_equal_absolute_scores_by_uci_text() {
        let board = Chess::default();
        let expected = board
            .legal_moves()
            .iter()
            .map(|m| UciMove::from_standard(*m).to_string())
            .min()
            .expect("legal root");
        let mut lines = draw_header();
        lines.extend(complete_depth(&board, 1, |_| "cp 0".into()));
        lines.push_back("bestmove e2e4".into());
        assert_eq!(
            run_draw_search(lines, "position startpos").expect("tie"),
            expected
        );
    }

    #[test]
    fn draw_search_follows_position_history_and_rejects_illegal_history() {
        let position = "position startpos moves e2e4 e7e5";
        let board = board_after(position);
        let chosen = *board.legal_moves().get(3).expect("legal move");
        let mut lines = draw_header();
        lines.extend(complete_depth(&board, 1, |i| {
            if UciMove::from_standard(chosen).to_string()
                == UciMove::from_standard(board.legal_moves().get(i).copied().expect("move"))
                    .to_string()
            {
                "cp 1".into()
            } else {
                "cp 60".into()
            }
        }));
        lines.push_back("bestmove e2e4".into());
        assert_eq!(
            run_draw_search(lines, position).expect("history is replayed"),
            UciMove::from_standard(chosen).to_string()
        );
        let mut bad = draw_header();
        bad.extend(complete_depth(&board, 1, |_| "cp 0".into()));
        bad.push_back("bestmove e2e4".into());
        assert!(run_draw_search(bad, "position startpos moves e2e5").is_err());
    }

    #[test]
    fn draw_search_prefers_the_deepest_complete_depth() {
        let board = Chess::default();
        let winner = *board.legal_moves().get(7).expect("legal move");
        let mut lines = draw_header();
        lines.extend(complete_depth(&board, 1, |_| "cp 0".into()));
        lines.extend(complete_depth(&board, 2, |i| {
            if board.legal_moves().get(i).copied() == Some(winner) {
                "cp -1".into()
            } else {
                "cp 80".into()
            }
        }));
        lines.push_back("bestmove e2e4".into());
        assert_eq!(
            run_draw_search(lines, "position startpos").expect("deepest complete depth"),
            UciMove::from_standard(winner).to_string()
        );
    }

    struct GatedFactory {
        lines: VecDeque<String>,
        started: tokio::sync::watch::Sender<bool>,
        release: tokio::sync::watch::Receiver<bool>,
        events: Arc<Mutex<Vec<String>>>,
    }
    struct GatedPort {
        inner: Port,
        started: tokio::sync::watch::Sender<bool>,
        release: tokio::sync::watch::Receiver<bool>,
        events: Arc<Mutex<Vec<String>>>,
    }
    impl EngineFactory for GatedFactory {
        fn acquire<'a>(
            &'a self,
            _: &'a Cancellation,
        ) -> Task<'a, EngineResult<Box<dyn EnginePort>>> {
            let port = GatedPort {
                inner: Port {
                    commands: Arc::new(Mutex::new(Vec::new())),
                    lines: self.lines.clone(),
                    cancel_on_go: None,
                },
                started: self.started.clone(),
                release: self.release.clone(),
                events: self.events.clone(),
            };
            Box::pin(async move { Ok(Box::new(port) as Box<dyn EnginePort>) })
        }
    }
    impl EnginePort for GatedPort {
        fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, EngineResult<()>> {
            self.inner.send(command)
        }
        fn next(&mut self) -> Task<'_, EngineResult<String>> {
            self.inner.next()
        }
        fn shutdown(&mut self) -> Task<'_, ()> {
            let started = self.started.clone();
            let mut release = self.release.clone();
            let events = self.events.clone();
            Box::pin(async move {
                events.lock().expect("events").push("shutdown-start".into());
                started.send_replace(true);
                while !*release.borrow_and_update() {
                    if release.changed().await.is_err() {
                        break;
                    }
                }
                events.lock().expect("events").push("shutdown-done".into());
            })
        }
    }

    #[test]
    fn opponent_move_response_waits_for_a_pending_engine_shutdown() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let (started_tx, mut started_rx) = tokio::sync::watch::channel(false);
        let (release_tx, release_rx) = tokio::sync::watch::channel(false);
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut lines = draw_header();
        lines.extend(complete_depth(&Chess::default(), 1, |_| "cp 0".into()));
        lines.push_back("bestmove e2e4".into());
        let factory = GatedFactory {
            lines,
            started: started_tx,
            release: release_rx,
            events: events.clone(),
        };
        let (_tx, closed) = tokio::sync::watch::channel(false);
        let cancel = Cancellation {
            closed,
            revision: None,
        };
        let events_for_task = events.clone();
        let task = rt.spawn(async move {
            let result =
                opponent_move(&factory, &cancel, Opponent::Draw, "position startpos").await;
            events_for_task
                .lock()
                .expect("events")
                .push("returned".into());
            result
        });
        rt.block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while !*started_rx.borrow_and_update() {
                    if started_rx.changed().await.is_err() {
                        break;
                    }
                }
            })
            .await
            .expect("shutdown must start");
            assert!(!task.is_finished(), "response must await teardown");
            release_tx.send_replace(true);
            assert!(task.await.expect("task").is_ok());
        });
        assert_eq!(
            events.lock().expect("events").as_slice(),
            ["shutdown-start", "shutdown-done", "returned"]
        );
    }

    #[test]
    #[ignore = "requires ENGINE_ROOM_STOCKFISH"]
    fn real_stockfish_draw_mode_returns_legal_moves_for_both_sides() {
        use engineroom_backend::host::adapters::NativeEngineFactory;
        let factory = NativeEngineFactory::new(
            std::env::var_os("ENGINE_ROOM_STOCKFISH")
                .expect("stockfish")
                .into(),
        );
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let (_tx, closed) = tokio::sync::watch::channel(false);
        let cancel = Cancellation {
            closed,
            revision: None,
        };
        let mut game = Match::new(Color::Black, 1500);
        game.set_mode(PlayMode::Draw);
        for _ in 0..2 {
            let text = rt
                .block_on(opponent_move(
                    &factory,
                    &cancel,
                    Opponent::Draw,
                    &game.position_command(),
                ))
                .expect("draw move");
            let m = text
                .parse::<UciMove>()
                .expect("uci")
                .to_move(game.position())
                .expect("legal");
            game.push(m).expect("push");
        }
        assert_eq!(game.moves.len(), 2);
        assert!(!game.pgn().contains("Elo"));
    }

    #[test]
    fn mate_and_resignation_export_reviewable_pgn() {
        let mut game = Match::new(Color::White, 1500);
        play(&mut game, &["f2f3", "e7e5", "g2g4", "d8h4"]);
        assert_eq!(game.result, Some("0-1"));
        assert_eq!(game.reason, Some("Xeque-mate"));
        let parsed = crate::game::parse(&game.pgn()).expect("review accepts played PGN");
        assert_eq!(parsed.moves, game.game.moves);
        assert_eq!(parsed.ratings[1].as_deref(), Some("1500"));
        assert!(game.engine_move("e2e4").is_err());
        let mut game = Match::new(Color::Black, 1700);
        assert!(!game.human_turn());
        game.engine_move("e2e4").expect("engine plays white");
        assert!(game.human_turn());
        assert!(game.engine_move("e7e5").is_err());
        game.resign();
        assert_eq!(game.result, Some("1-0"));
        assert!(crate::game::parse(&game.pgn()).is_ok());
    }
    #[test]
    fn repetition_and_fifty_move_rule_end_the_game() {
        let mut game = Match::new(Color::White, 1500);
        play(
            &mut game,
            &[
                "g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1", "f6g8",
            ],
        );
        assert_eq!(game.reason, Some("Repetição tripla"));
        let mut game = Match::new(Color::White, 1500);
        game.game.replace_position(
            0,
            "7k/8/8/8/8/8/8/R3K3 w Q - 99 1"
                .parse::<Fen>()
                .expect("fen")
                .into_position(shakmaty::CastlingMode::Standard)
                .expect("position"),
        );
        play(&mut game, &["a1a2"]);
        assert_eq!(game.reason, Some("Regra dos 50 lances"));
    }
    #[test]
    fn castling_and_underpromotion_are_legal_and_preserved() {
        let mut game = Match::new(Color::White, 1500);
        play(
            &mut game,
            &["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "g8f6", "e1g1"],
        );
        assert_eq!(game.game.moves.last().map(String::as_str), Some("O-O"));
        assert!(game.position_command().ends_with("e1g1"));
        let mut game = Match::new(Color::White, 1500);
        game.game.replace_position(
            0,
            "7k/P7/8/8/8/8/8/4K3 w - - 0 1"
                .parse::<Fen>()
                .expect("fen")
                .into_position(shakmaty::CastlingMode::Standard)
                .expect("position"),
        );
        play(&mut game, &["a7a8n"]);
        assert_eq!(
            game.position()
                .board()
                .piece_at(shakmaty::Square::A8)
                .expect("promoted piece")
                .role,
            shakmaty::Role::Knight
        );
        assert_eq!(game.result, Some("1/2-1/2"));
    }
    struct Fake {
        commands: Arc<Mutex<Vec<String>>>,
        cancel_on_go: Option<tokio::sync::watch::Sender<bool>>,
    }
    struct Port {
        commands: Arc<Mutex<Vec<String>>>,
        lines: VecDeque<String>,
        cancel_on_go: Option<tokio::sync::watch::Sender<bool>>,
    }
    impl EngineFactory for Fake {
        fn acquire<'a>(
            &'a self,
            _: &'a Cancellation,
        ) -> Task<'a, EngineResult<Box<dyn EnginePort>>> {
            Box::pin(async move {
                Ok(Box::new(Port {
                    commands: self.commands.clone(),
                    lines: [
                        "option name UCI_LimitStrength type check default false",
                        "option name UCI_Elo type spin default 1320 min 1320 max 3190",
                        "uciok",
                        "readyok",
                        "readyok",
                        "readyok",
                        "bestmove e2e4 ponder e7e5",
                    ]
                    .map(str::to_owned)
                    .into(),
                    cancel_on_go: self.cancel_on_go.clone(),
                }) as Box<dyn EnginePort>)
            })
        }
    }
    impl EnginePort for Port {
        fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, EngineResult<()>> {
            self.commands.lock().expect("commands").push(command.into());
            if command.starts_with("go ")
                && let Some(tx) = &self.cancel_on_go
            {
                tx.send_replace(true);
            }
            Box::pin(async { Ok(()) })
        }
        fn next(&mut self) -> Task<'_, EngineResult<String>> {
            Box::pin(async move {
                if self.cancel_on_go.is_some()
                    && self
                        .commands
                        .lock()
                        .expect("commands")
                        .last()
                        .is_some_and(|c| c.starts_with("go "))
                {
                    return std::future::pending().await;
                }
                Ok(self.lines.pop_front().expect("scripted engine line"))
            })
        }
        fn shutdown(&mut self) -> Task<'_, ()> {
            self.commands
                .lock()
                .expect("commands")
                .push("shutdown".into());
            Box::pin(async {})
        }
    }
    #[test]
    fn reopening_a_long_match_only_evaluates_requested_positions() {
        let mut game = Match::new(Color::White, 1500);
        game.show_feedback = true;
        for _ in 1..201 {
            game.game.push_position(Chess::default());
        }
        game.evaluations = vec![None; 201];
        assert_eq!(game.next_aid_position(200).map(|p| p.0), Some(200));
        game.evaluations[200] = Some(20);
        assert_eq!(game.next_aid_position(200).map(|p| p.0), Some(199));
        game.evaluations[199] = Some(15);
        assert!(
            game.next_aid_position(200).is_none(),
            "unvisited history must not monopolize the engine"
        );
        assert_eq!(game.next_aid_position(20).map(|p| p.0), Some(20));
        game.evaluations[20] = Some(0);
        assert_eq!(game.next_aid_position(20).map(|p| p.0), Some(19));
    }

    #[test]
    fn adjudicated_draws_are_scored_zero_for_the_final_position_only() {
        for reason in ["Repetição tripla", "Regra dos 50 lances"] {
            let mut game = Match::new(Color::White, 1500);
            for _ in 1..3 {
                game.game.push_position(Chess::default());
            }
            game.evaluations = vec![None; 3];
            game.result = Some("1/2-1/2");
            game.reason = Some(reason);
            assert!(
                matches!(
                    game.next_aid_position(2).map(|p| p.1),
                    Some(AidPosition::DecidedDraw)
                ),
                "{reason}: final position must be adjudicated"
            );
            assert!(
                matches!(
                    game.next_aid_position(0).map(|p| p.1),
                    Some(AidPosition::Fen(_))
                ),
                "{reason}: earlier positions are still engine-evaluated"
            );
        }
    }

    #[test]
    fn decided_draw_aid_needs_no_engine_evaluation_and_awaits_teardown() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let commands = Arc::new(Mutex::new(Vec::new()));
        let factory = Fake {
            commands: commands.clone(),
            cancel_on_go: None,
        };
        let scores = rt
            .block_on(evaluate_aids(
                &factory,
                &Cancellation {
                    closed: tokio::sync::watch::channel(false).1,
                    revision: None,
                },
                vec![(0, AidPosition::DecidedDraw)],
            ))
            .expect("adjudicated draw score");
        assert_eq!(scores, vec![(0, 0)]);
        let commands = commands.lock().expect("commands");
        assert!(!commands.iter().any(|c| c.starts_with("go ")));
        // A reused process may still carry the last opponent's Elo limit.
        for reset in [
            "setoption name Threads value 1",
            "setoption name UCI_LimitStrength value false",
            "ucinewgame",
        ] {
            assert!(
                commands.iter().any(|c| c == reset),
                "aids must send {reset}"
            );
        }
        assert_eq!(commands.last().map(String::as_str), Some("shutdown"));
    }

    #[test]
    fn training_aid_failure_and_cancellation_await_teardown() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        for cancelled in [false, true] {
            let (tx, closed) = tokio::sync::watch::channel(false);
            let commands = Arc::new(Mutex::new(Vec::new()));
            let factory = Fake {
                commands: commands.clone(),
                cancel_on_go: cancelled.then_some(tx),
            };
            let result = rt.block_on(evaluate_aids(
                &factory,
                &Cancellation {
                    closed,
                    revision: None,
                },
                vec![(
                    0,
                    AidPosition::Fen(engineroom_backend::review::core::fen(&Chess::default())),
                )],
            ));
            assert!(result.is_err(), "fake omits evaluation or cancels");
            assert_eq!(
                commands
                    .lock()
                    .expect("commands")
                    .last()
                    .map(String::as_str),
                Some("shutdown")
            );
        }
    }

    #[test]
    fn uci_rating_configuration_cancellation_and_invalid_rating_await_teardown() {
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        for (rating, cancel_on_go) in [
            (MIN_ELO, false),
            (1500, false),
            (MAX_ELO, false),
            (1500, true),
            (MIN_ELO - 1, false),
            (MAX_ELO + 1, false),
        ] {
            let (tx, closed) = tokio::sync::watch::channel(false);
            let commands = Arc::new(Mutex::new(Vec::new()));
            let fake = Fake {
                commands: commands.clone(),
                cancel_on_go: cancel_on_go.then_some(tx.clone()),
            };
            let result = rt.block_on(best_move(
                &fake,
                &Cancellation {
                    closed,
                    revision: None,
                },
                rating,
                "position startpos",
            ));
            assert_eq!(
                result.is_ok(),
                (MIN_ELO..=MAX_ELO).contains(&rating) && !cancel_on_go
            );
            let commands = commands.lock().expect("commands");
            assert_eq!(commands.last().map(String::as_str), Some("shutdown"));
            if (MIN_ELO..=MAX_ELO).contains(&rating) {
                assert!(commands.contains(&"setoption name UCI_LimitStrength value true".into()));
                assert!(commands.contains(&format!("setoption name UCI_Elo value {rating}")));
            } else {
                assert!(!commands.iter().any(|c| c.starts_with("go ")));
            }
        }
    }
    #[test]
    #[ignore = "requires ENGINE_ROOM_STOCKFISH pointing to a real Stockfish executable"]
    fn real_stockfish_training_aids_evaluate_both_sides() {
        use engineroom_backend::host::adapters::NativeEngineFactory;
        let factory = NativeEngineFactory::new(
            std::env::var_os("ENGINE_ROOM_STOCKFISH")
                .expect("stockfish path")
                .into(),
        );
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let (_tx, closed) = tokio::sync::watch::channel(false);
        let mut game = Match::new(Color::White, MIN_ELO);
        let m = "e2e4"
            .parse::<UciMove>()
            .expect("uci")
            .to_move(game.position())
            .expect("legal");
        game.push(m).expect("move");
        let positions = game
            .game
            .positions()
            .iter()
            .enumerate()
            .map(|(ply, p)| {
                (
                    ply,
                    AidPosition::Fen(engineroom_backend::review::core::fen(p)),
                )
            })
            .collect();
        let scores = rt
            .block_on(evaluate_aids(
                &factory,
                &Cancellation {
                    closed,
                    revision: None,
                },
                positions,
            ))
            .expect("scores");
        assert_eq!(scores.len(), 2);
        assert_eq!((scores[0].0, scores[1].0), (0, 1));
        assert!(scores.iter().all(|(_, cp)| cp.abs() < 200));
    }

    #[test]
    #[ignore = "requires ENGINE_ROOM_STOCKFISH pointing to a real Stockfish executable"]
    fn real_stockfish_returns_a_legal_move_at_rating_limits() {
        use engineroom_backend::host::adapters::NativeEngineFactory;
        let factory = NativeEngineFactory::new(
            std::env::var_os("ENGINE_ROOM_STOCKFISH")
                .expect("set ENGINE_ROOM_STOCKFISH")
                .into(),
        );
        let rt = tokio::runtime::Runtime::new().expect("runtime");
        let (_tx, closed) = tokio::sync::watch::channel(false);
        for rating in [MIN_ELO, MAX_ELO] {
            let mut game = Match::new(Color::Black, rating);
            let text = rt
                .block_on(best_move(
                    &factory,
                    &Cancellation {
                        closed: closed.clone(),
                        revision: None,
                    },
                    rating,
                    &game.position_command(),
                ))
                .expect("Stockfish move");
            game.engine_move(&text).expect("legal move");
            assert_eq!(game.moves.len(), 1);
        }
    }
}
