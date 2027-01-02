//! Play intents and engine effects for games against Stockfish.
//!
//! Each `PlaySession` in `Play::sessions` is the single source of its match:
//! these intents resolve the selected one by key and mutate it in place.
//! State transitions live on `PlaySession`; this module only adds the
//! bridge effects (requests and cancellations) and page coordination.
use super::{Page, State};
use crate::{
    features::{board::BoardIntent, navigation::Cause},
    play::{Match, PlaySession, Side},
    session_style::SessionKey,
};
use engineroom_backend::runtime::BackendHandle;
use shakmaty::Color;
impl State {
    pub fn start_play(&mut self) {
        use std::hash::BuildHasher;
        if self.play.setup == crate::play::PlaySetup::SpecialModes {
            return;
        }
        // A new match always parks the aids of the previous one, even when a
        // restored or scripted flow starts it from another page.
        self.park_play();
        let plan = self.begin_transition(Page::Play, Cause::SelectSession);
        let draw = self.play.setup == crate::play::PlaySetup::Draw;
        let human = match if draw {
            self.play.draw_side
        } else {
            self.play.side
        } {
            Side::White => Color::White,
            Side::Black => Color::Black,
            Side::Random => {
                if std::collections::hash_map::RandomState::new().hash_one(self.play.request) & 1
                    == 0
                {
                    Color::White
                } else {
                    Color::Black
                }
            }
        };
        self.play.next_key += 1;
        let key = self.play.next_key;
        let mut game = Match::new(human, self.play.rating);
        if draw {
            game.set_mode(crate::play::PlayMode::Draw);
        }
        game.show_eval = if draw {
            self.play.draw_show_eval
        } else {
            self.play.show_eval
        };
        game.show_feedback = if draw {
            self.play.draw_show_feedback
        } else {
            self.play.show_feedback
        };
        self.play.sessions.push(PlaySession::new(key, game));
        self.sessions.order_mut().push(SessionKey::Play(key));
        self.play.active = Some(key);
        self.review_sidebar.set_open(true);
        self.finish_transition(plan);
        self.sync_play();
    }
    pub fn play_can_move(&self) -> bool {
        self.play.current().is_some_and(PlaySession::can_move)
    }
    pub(super) fn push_play_move(&mut self, m: shakmaty::Move) {
        if !self.play_can_move() {
            return;
        }
        if let Some(entry) = self.play.current_mut() {
            entry.push_move(m);
        }
        self.sync_play();
    }
    pub(super) fn stop_play_search(&mut self) {
        // The request id is never saved: taking it does not mark the match.
        if let Some(request) = self
            .play
            .update_current(|entry| (entry.request.take(), false))
            .flatten()
            && let Some(bridge) = &self.bridge
        {
            let _ = bridge.send(crate::bridge::Command::CancelPlay(request));
        }
    }
    // Request identity belongs to the match, never to the visible page.
    #[cfg(test)]
    pub(super) fn queue_play(
        &mut self,
        key: u64,
    ) -> Option<(u64, crate::play::Opponent, Vec<shakmaty::Move>)> {
        let index = self.play.session_index(key)?;
        self.queue_play_at(index)
    }
    fn queue_play_at(
        &mut self,
        index: usize,
    ) -> Option<(u64, crate::play::Opponent, Vec<shakmaty::Move>)> {
        if !self.play.sessions.get(index)?.awaits_engine() {
            return None;
        }
        let request = self.play.next_request();
        self.play.sessions.update(index, |entry| {
            entry.request = Some(request);
            (
                Some((request, entry.game.opponent(), entry.game.moves.clone())),
                false,
            )
        })
    }
    pub(super) fn sync_play(&mut self) {
        if let Some(bridge) = &self.bridge {
            self.submit_play(&bridge.handle());
        }
    }
    fn submit_play(&mut self, backend: &BackendHandle) {
        if self
            .play
            .sessions
            .iter()
            .any(|entry| entry.game.result.is_none() && !entry.game.human_turn())
        {
            self.cancel_play_aids();
        }
        for index in 0..self.play.sessions.len() {
            if let Some((request, opponent, moves)) = self.queue_play_at(index)
                && let Err(error) = backend.send(crate::bridge::Command::PlayMove {
                    request,
                    opponent,
                    moves,
                })
            {
                // All matches must be queued before scheduling aids below.
                self.play.sessions.update(index, |entry| {
                    entry.apply_engine_reply(Err(error.to_string()));
                    ((), false)
                });
            }
        }
        self.submit_play_aid(backend);
    }
    pub(super) fn receive_play_move(&mut self, request: u64, result: Result<String, String>) {
        let visible = self.page == Page::Play;
        let active = self.play.active;
        let Some(index) = self.play.request_index(request) else {
            return;
        };
        self.play.sessions.update(index, |entry| {
            // A failed reply only clears the request and sets an error,
            // neither of which is saved.
            let before = (entry.game.moves.len(), entry.cursor);
            entry.apply_engine_reply(result);
            if visible && active == Some(entry.key) {
                entry
                    .board
                    .apply(BoardIntent::Select(None), PlaySession::BOARD);
            }
            ((), before != (entry.game.moves.len(), entry.cursor))
        });
        self.sync_play_aids();
    }
    fn cancel_play_aids(&mut self) {
        for index in 0..self.play.sessions.len() {
            let Some(request) = self.play.sessions[index].game.aid_request else {
                continue;
            };
            self.play.sessions.update(index, |entry| {
                entry.game.aid_request = None;
                ((), false)
            });
            if let Some(bridge) = &self.bridge {
                let _ = bridge.send(crate::bridge::Command::CancelPlay(request));
            }
        }
    }
    pub(super) fn sync_play_aids(&mut self) {
        if let Some(bridge) = &self.bridge {
            self.submit_play_aid(&bridge.handle());
        }
    }
    fn submit_play_aid(&mut self, backend: &BackendHandle) {
        if self.page != Page::Play
            || self.play.active.is_none()
            || self
                .play
                .sessions
                .iter()
                .any(|entry| entry.request.is_some())
        {
            return;
        }
        let Some(entry) = self.play.current() else {
            return;
        };
        let game = &entry.game;
        if !(game.show_eval || game.show_feedback)
            || game.aid_request.is_some()
            || game.aid_error.is_some()
        {
            return;
        }
        let Some(position) = game.next_aid_position(entry.cursor) else {
            return;
        };
        let request = self.play.next_request();
        if let Some(index) = self
            .play
            .active
            .and_then(|key| self.play.session_index(key))
        {
            self.play.sessions.update(index, |entry| {
                entry.game.aid_request = Some(request);
                ((), false)
            });
        }
        if let Err(error) = backend.send(crate::bridge::Command::PlayAid {
            request,
            positions: vec![position],
        }) {
            self.receive_play_aid(request, Err(error.to_string()));
        }
    }
    pub(super) fn receive_play_aid(
        &mut self,
        request: u64,
        result: Result<Vec<(usize, i32)>, String>,
    ) {
        let Some(index) = self.play.aid_request_index(request) else {
            return;
        };
        self.play.sessions.update(index, |entry| {
            entry.apply_aid(result);
            ((), false)
        });
        self.sync_play_aids();
    }
    pub fn retry_play_aids(&mut self) {
        self.play.update_current(|entry| {
            entry.game.aid_error = None;
            ((), false)
        });
        self.sync_play_aids();
    }
    pub fn retry_play(&mut self) {
        self.play.update_current(|entry| {
            entry.error = None;
            ((), false)
        });
        self.sync_play();
    }
    /// Asks before resigning; the match goes on until the answer.
    pub fn ask_resign(&mut self) {
        self.play.confirm_resign = self
            .play
            .active
            .filter(|_| self.play.game().is_some_and(|game| game.result.is_none()));
    }
    pub fn cancel_resign(&mut self) {
        self.play.confirm_resign = None;
    }
    /// Whether the visible match is asking to confirm its resignation. A match
    /// that ends meanwhile has nothing left to ask.
    pub fn resign_pending(&self) -> bool {
        self.page == Page::Play
            && self.play.confirm_resign.is_some()
            && self.play.confirm_resign == self.play.active
            && self.play.game().is_some_and(|game| game.result.is_none())
    }
    pub fn resign_play(&mut self) {
        self.play.confirm_resign = None;
        self.stop_play_search();
        if let Some(entry) = self.play.current_mut() {
            entry.resign();
        }
    }
    /// Deselects the visible match; it keeps running in the background.
    pub fn reset_play(&mut self) {
        self.park_play();
        self.play.active = None;
        self.play.idle = Default::default();
    }
    /// Stops training aids, which only run for the visible match. Engine
    /// replies keep running: they belong to their match, not to the page.
    pub(super) fn park_play(&mut self) {
        self.cancel_play_aids();
    }
    pub fn play_go_to(&mut self, ply: usize) {
        if let Some(entry) = self.play.current_mut() {
            entry.go_to(ply);
        }
        self.sync_play_aids();
    }
    pub fn analyze_play(&mut self) {
        let Some(game) = self.play.game() else {
            return;
        };
        if game.result.is_none() || game.moves.is_empty() {
            return;
        }
        let pgn = game.pgn();
        self.import.pgn.replace_text(pgn);
        self.prepare();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn closed_backend_clears_pending_moves_and_aids_without_retrying() {
        use crate::bridge::{
            BackendError,
            tests::{MemoryRepo, NoEngine, bridge},
        };
        use std::sync::Arc;
        let (owner, _wake) = bridge(Arc::new(NoEngine), Arc::new(MemoryRepo::default()));
        let handle = owner.handle();
        drop(owner);
        let mut state = State::default();
        state.play.side = Side::Black;
        state.start_play();
        state.play.side = Side::White;
        state.play.show_eval = true;
        state.start_play();
        state.submit_play(&handle);
        let closed = BackendError::Closed.to_string();
        let background = &state.play.sessions[0];
        assert_eq!(background.request, None);
        assert_eq!(background.error.as_deref(), Some(closed.as_str()));
        let active = state.play.current().unwrap();
        assert_eq!(active.game.aid_request, None);
        assert_eq!(active.game.aid_error.as_deref(), Some(closed.as_str()));
        let last = state.play.request;
        state.submit_play(&handle);
        assert_eq!(state.play.request, last);
    }

    #[test]
    fn human_moves_cannot_change_review_or_play_out_of_turn() {
        let mut state = State::default();
        state.play.side = Side::Black;
        state.start_play();
        assert!(state.flipped());
        state.click_square(52); // e2 belongs to the engine
        assert!(state.selected_square().is_none());
        let key = state.play.active.expect("match key");
        let (request, _, _) = state.queue_play(key).expect("engine turn");
        state.receive_play_move(request + 1, Ok("e2e4".into()));
        assert!(state.play.game().expect("match").moves.is_empty());
        state.receive_play_move(request, Ok("e2e4".into()));
        assert!(state.play_can_move());
        state.click_square(12); // e7
        state.click_square(28); // e5
        assert_eq!(state.play.game().expect("match").moves.len(), 2);
        assert!(state.game().moves.is_empty());
        let (old, _, _) = state.queue_play(key).expect("engine turn");
        state.resign_play();
        state.receive_play_move(old, Ok("g1f3".into()));
        assert_eq!(state.play.game().expect("match").moves.len(), 2);
        state.analyze_play();
        assert_eq!(state.page, Page::Configure);
        assert_eq!(state.game().moves, ["e4", "e5"]);
    }
    #[test]
    fn navigation_preserves_search_and_applies_the_background_move() {
        let mut state = State::default();
        state.start_play();
        state.click_square(52);
        state.click_square(36);
        let key = state.play.active.expect("match");
        let (request, _, _) = state.queue_play(key).expect("engine turn");
        state.navigate(Page::Home);
        assert!(state.play.thinking());
        state.receive_play_move(request, Ok("e7e5".into()));
        assert_eq!(state.page, Page::Home);
        state.activate_play(key);
        assert_eq!(state.play.game().expect("match").game.moves, ["e4", "e5"]);
        assert!(state.play_can_move());
    }
}

#[cfg(test)]
mod workspace_tests {
    use super::*;
    #[test]
    fn fifteen_games_preserve_moves_colors_cursors_and_ignore_superseded_searches() {
        let mut s = State::default();
        for index in 0..15 {
            s.open_play_setup();
            s.play.side = if index % 2 == 0 {
                Side::White
            } else {
                Side::Black
            };
            s.play.rating = 1400 + index * 50;
            s.start_play();
            if s.play_can_move() {
                s.click_square(52);
                s.click_square(36);
            } else {
                let key = s.play.active.expect("match");
                let (request, _, _) = s.queue_play(key).expect("engine turn");
                s.receive_play_move(request, Ok("e2e4".into()));
            }
            s.first();
        }
        assert_eq!(s.play.sessions.len(), 15);
        for key in 1..=15 {
            s.activate_play(key);
            assert_eq!(s.play.cursor(), 0);
            assert_eq!(s.play.game().expect("game").game.moves, ["e4"]);
            assert_eq!(s.flipped(), key % 2 == 0);
            assert!(
                !s.play_can_move(),
                "historical positions cannot change the match"
            );
            s.last();
            assert_eq!(s.play.cursor(), 1);
        }
        s.activate_play(1);
        let (stale, _, _) = s.queue_play(1).expect("engine turn");
        s.activate_play(2);
        s.receive_play_move(stale, Ok("e7e5".into()));
        assert_eq!(s.play.game().expect("game").moves.len(), 1);
        assert_eq!(
            s.play
                .sessions
                .iter()
                .find(|e| e.key == 1)
                .expect("first")
                .game
                .moves
                .len(),
            2
        );
        s.close_play(1);
        assert_eq!(s.play.sessions.len(), 14);
        assert_eq!(s.play.active, Some(2));
        s.close_play(2);
        assert_eq!(s.play.sessions.len(), 13);
        assert!(s.play.game().is_some());
    }
    #[test]
    fn review_and_play_switch_without_overwriting_either_game() {
        let mut s = State::fixture();
        let review = s.workspace.active.expect("fixture review");
        s.open_play_setup();
        s.start_play();
        let key = s.play.active.expect("play session");
        s.click_square(52);
        s.click_square(36);
        s.board_mut().flipped = true;
        s.activate_review(review);
        assert_eq!(s.game().moves.len(), 16);
        s.activate_play(key);
        assert!(s.flipped());
        assert_eq!(s.displayed_game().moves, ["e4"]);
        s.resign_play();
        s.analyze_play();
        assert_eq!(s.page, Page::Configure);
        s.start_review();
        assert_eq!(s.workspace.reviews.len(), 2);
        assert_eq!(s.play.sessions.len(), 1);
        s.activate_play(key);
        assert!(s.play.game().expect("game").result.is_some());
    }
}

#[cfg(test)]
mod ownership_tests {
    use super::*;

    fn play_moves(s: &mut State, moves: &[&str]) {
        for text in moves {
            let m = text
                .parse::<shakmaty::uci::UciMove>()
                .expect("UCI")
                .to_move(s.position())
                .expect("legal move");
            s.play_exploration_move(m);
            if !s.play_can_move() {
                let key = s.play.active.expect("match");
                if let Some((request, _, _)) = s.queue_play(key) {
                    s.receive_play_move(request, Ok("a7a6".into()));
                }
            }
        }
    }

    #[test]
    fn switching_matches_only_changes_the_selected_key() {
        let mut s = crate::fixtures::play_scene(3);
        let keys: Vec<u64> = s.play.sessions.iter().map(|entry| entry.key).collect();
        let moves: Vec<_> = s
            .play
            .sessions
            .iter()
            .map(|entry| entry.game.moves.as_ptr())
            .collect();
        s.activate_play(keys[0]);
        s.play_go_to(2);
        s.board_mut().flipped = true;
        s.activate_play(keys[1]);
        assert_eq!(
            s.play.cursor(),
            8,
            "the incoming match keeps its own cursor"
        );
        assert!(!s.flipped());
        for (entry, ptr) in s.play.sessions.iter().zip(&moves) {
            assert!(
                std::ptr::eq(entry.game.moves.as_ptr(), *ptr),
                "switching must not copy or replace any match"
            );
        }
        let first = s.play.session(keys[0]).expect("first match");
        assert_eq!(first.cursor, 2);
        assert!(first.board.flipped);
        s.activate_play(keys[0]);
        assert_eq!(s.play.cursor(), 2);
        assert!(s.flipped());
    }

    #[test]
    fn background_engine_reply_lands_in_its_match_without_touching_the_visible_one() {
        let mut s = State::default();
        s.play.side = Side::Black;
        s.start_play();
        let background = s.play.active.expect("first match");
        let (request, _, _) = s.queue_play(background).expect("engine turn");
        s.open_play_setup();
        s.play.side = Side::White;
        s.start_play();
        let visible = s.play.active.expect("second match");
        play_moves(&mut s, &["e2e4"]);
        assert!(
            !s.play.thinking(),
            "only the selected match drives thinking"
        );
        let before = s.play.game().expect("visible").moves.clone();
        s.receive_play_move(request, Ok("d2d4".into()));
        assert_eq!(s.play.active, Some(visible));
        assert_eq!(s.play.game().expect("visible").moves, before);
        let parked = s.play.session(background).expect("background match");
        assert_eq!(parked.game.game.moves, ["d4"]);
        assert_eq!(parked.cursor, 1, "a following cursor tracks the reply");
        assert!(parked.request.is_none());
    }

    #[test]
    fn thinking_follows_the_selected_match_request() {
        let mut s = State::default();
        s.play.side = Side::Black;
        s.start_play();
        let key = s.play.active.expect("match");
        assert!(!s.play.thinking());
        let (request, _, _) = s.queue_play(key).expect("engine turn");
        assert!(s.play.thinking());
        s.navigate(Page::Home);
        s.activate_play(key);
        assert!(s.play.thinking(), "reactivation must not drop the request");
        s.receive_play_move(request, Ok("e2e4".into()));
        assert!(!s.play.thinking());
        assert!(s.play_can_move());
    }

    #[test]
    fn idle_board_writes_never_reach_a_match() {
        let mut s = State::default();
        s.start_play();
        let key = s.play.active.expect("match");
        s.open_play_setup();
        assert!(s.play.game().is_none());
        s.board_mut().flipped = true;
        s.board_mut().compact_panel = true;
        let entry = s.play.session(key).expect("parked match");
        assert!(!entry.board.flipped);
        assert!(!entry.board.compact_panel);
        s.activate_play(key);
        assert!(!s.flipped());
        assert!(!s.compact_panel(), "activation resets the compact list");
    }

    #[test]
    fn checkpoint_captures_the_selected_match_in_place() {
        use crate::session_store::SavedSession;

        let mut s = crate::fixtures::play_scene(2);
        s.take_workspace_changes();
        s.play_go_to(3);
        s.flip_board();
        let delta = s.take_workspace_changes();
        let [(SessionKey::Play(key), Some(SavedSession::Play(saved)))] = delta.sessions.as_slice()
        else {
            panic!("expected just the selected game");
        };
        assert_eq!(Some(*key), s.play.active);
        assert_eq!(saved.cursor(), 3);
    }

    #[test]
    fn closing_the_visible_match_cancels_its_requests_and_selects_another() {
        let mut s = crate::fixtures::play_scene(2);
        let keys: Vec<u64> = s.play.sessions.iter().map(|entry| entry.key).collect();
        s.activate_play(keys[1]);
        s.close_play(keys[1]);
        assert_eq!(s.play.active, Some(keys[0]));
        assert_eq!(s.page, Page::Play);
        s.navigate(Page::Home);
        s.close_play(keys[0]);
        assert_eq!(s.play.active, None);
        assert_eq!(s.page, Page::Home);
        assert!(s.play.sessions.is_empty());
    }
}
