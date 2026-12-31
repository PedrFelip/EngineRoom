//! Local games against Stockfish, independent of review and variation state.
use crate::features::board::{BoardIntent, BoardView, Persisted};
use crate::game::Game;
use crate::session_style::SessionState;
pub use engineroom_backend::play::{AidPosition, MAX_ELO, MIN_ELO, Opponent};
use shakmaty::{Chess, Color, EnPassantMode, Move, Position, fen::Fen, san::SanPlus, uci::UciMove};

// Only the bundled Stockfish 19 native range is exported as Elo metadata.
const NATIVE_ELO: std::ops::RangeInclusive<u32> = MIN_ELO..=MAX_ELO;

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
    /// Whose turn it is, or that the match is over.
    pub fn status_label(&self) -> &'static str {
        if self.game.result.is_some() {
            "Partida encerrada"
        } else if self.request.is_some() {
            "Stockfish pensando"
        } else if self.game.human_turn() {
            "Sua vez"
        } else {
            "Vez do Stockfish"
        }
    }
    /// The sidebar group this match belongs to.
    pub(crate) fn session_state(&self) -> SessionState {
        if self.game.result.is_some() {
            SessionState::Ready
        } else if self.error.is_some() || (self.request.is_none() && self.game.human_turn()) {
            SessionState::YourTurn
        } else {
            SessionState::Running
        }
    }
    /// The few words beside the match's name in the sidebar.
    pub(crate) fn short_status(&self) -> String {
        match self.game.result {
            Some("1/2-1/2") => "Empate".into(),
            Some(result) if (result == "1-0") == self.game.human.is_white() => "Vitória".into(),
            Some(_) => "Derrota".into(),
            None if self.error.is_some() => "Falhou".into(),
            None => format!("lance {}", self.game.moves.len() / 2 + 1),
        }
    }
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
    /// Key of the match whose resignation awaits an answer. Never saved.
    pub confirm_resign: Option<u64>,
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
            confirm_resign: None,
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
    use super::*;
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
        assert!(game.moves.last().is_some_and(|m| m.is_castle()));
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
}
