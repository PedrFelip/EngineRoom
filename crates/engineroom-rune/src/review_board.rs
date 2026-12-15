//! Review board intents: move navigation, variations, playback and
//! square input. Board reads resolve by page (Play match or review).
use super::*;

impl State {
    pub fn go_to(&mut self, ply: usize) {
        if self.training_active() {
            return;
        }
        if self.page == Page::Play {
            self.play_go_to(ply);
            return;
        }
        let has_bridge = self.bridge.is_some();
        let sound_on = self.preferences.sound;
        let data = self.data_mut();
        data.board.promotion = None;
        let previous_ply = data.ply;
        let was_mainline = data.active_variation.is_none();
        data.ply = ply.min(data.game.moves.len());
        let new_ply = data.ply;
        let sound_move = new_ply
            .checked_sub(1)
            .and_then(|i| data.game.moves.get(i))
            .map(|m| m.to_owned());
        let sound = if was_mainline && has_bridge {
            crate::audio::forward_sound(previous_ply, new_ply, sound_move.as_deref(), sound_on)
        } else {
            None
        };
        if let Some(sound) = sound {
            let volume = self.preferences.volume;
            self.audio.play(sound, volume);
        }
        self.review.playing = false;
        let data = self.data_mut();
        data.active_variation = None;
        data.board.selected_square = None;
        data.selected_candidate = 0;
    }
    pub fn go_to_variation(&mut self, index: usize, cursor: usize) {
        if self.training_active() {
            return;
        }
        self.review.playing = false;
        let data = self.data_mut();
        let Some(variation) = data.variations.get_mut(index) else {
            return;
        };
        variation.cursor = cursor.min(variation.len());
        data.ply = variation.root_ply;
        data.active_variation = Some(index);
        data.board.selected_square = None;
        data.selected_candidate = 0;
    }
    pub fn next(&mut self) {
        if self.training_active() {
            return;
        }
        if self.page == Page::Play {
            self.play_go_to(self.play.cursor() + 1);
            return;
        }
        self.review.playing = false;
        let data = self.data_mut();
        data.board.selected_square = None;
        data.selected_candidate = 0;
        if let Some(index) = data.active_variation {
            let v = &mut data.variations[index];
            v.cursor = (v.cursor + 1).min(v.len());
        } else {
            let ply = data.ply;
            self.go_to(ply + 1);
        }
    }
    pub fn previous(&mut self) {
        if self.training_active() {
            return;
        }
        if self.page == Page::Play {
            self.play_go_to(self.play.cursor().saturating_sub(1));
            return;
        }
        self.review.playing = false;
        let data = self.data_mut();
        data.board.selected_square = None;
        data.selected_candidate = 0;
        if let Some(index) = data.active_variation {
            if let Some((parent, cursor)) = data.variations[index].branch_from
                && data.variations[index].cursor <= cursor
            {
                self.go_to_variation(parent, cursor);
                self.previous();
                return;
            }
            if data.variations[index].cursor == 0 {
                let root_ply = data.variations[index].root_ply;
                self.go_to(root_ply);
                self.previous();
                return;
            }
            let v = &mut data.variations[index];
            v.cursor = v.cursor.saturating_sub(1);
        } else {
            let ply = data.ply;
            self.go_to(ply.saturating_sub(1));
        }
    }
    pub fn first(&mut self) {
        if self.training_active() {
            return;
        }
        if self.page == Page::Play {
            self.play_go_to(0);
            return;
        }
        self.review.playing = false;
        let data = self.data_mut();
        data.selected_candidate = 0;
        data.board.selected_square = None;
        if let Some(i) = data.active_variation {
            data.variations[i].cursor = data.variations[i]
                .branch_from
                .map_or(0, |(_, cursor)| cursor);
            self.review.playing = false;
        } else {
            self.go_to(0);
        }
    }
    pub fn last(&mut self) {
        if self.training_active() {
            return;
        }
        if self.page == Page::Play {
            self.play_go_to(self.play.game().map_or(0, |g| g.moves.len()));
            return;
        }
        self.review.playing = false;
        let data = self.data_mut();
        data.selected_candidate = 0;
        data.board.selected_square = None;
        if let Some(i) = data.active_variation {
            data.variations[i].cursor = data.variations[i].len();
        } else {
            let len = data.game.moves.len();
            self.go_to(len);
        }
    }
    pub fn displayed_game(&self) -> &Game {
        if self.page == Page::Play
            && let Some(game) = self.play.game()
        {
            &game.game
        } else {
            &self.data().game
        }
    }
    pub fn position(&self) -> &Chess {
        if self.page == Page::Play
            && let Some(entry) = self.play.current()
        {
            return &entry.game.game.positions()[entry.cursor.min(entry.game.moves.len())];
        }
        let data = self.data();
        match data.active_variation {
            Some(i) => &data.variations.current(i).position,
            None => &data.game.positions()[data.ply],
        }
    }
    /// FEN of the current position from the flat mainline/variation arrays.
    pub(crate) fn current_fen(&self) -> &str {
        let data = self.data();
        match data.active_variation {
            Some(i) => &data.variations.current(i).fen,
            None => data.game.fen(data.ply),
        }
    }
    pub fn visible_variation_cursor(&self) -> Option<(usize, usize)> {
        self.data().visible_variation_cursor()
    }
    pub fn displayed_ply(&self) -> usize {
        let data = self.data();
        data.active_variation.map_or(data.ply, |i| {
            data.variations[i].root_ply + data.variations[i].cursor
        })
    }
    pub fn last_move(&self) -> Option<(usize, usize)> {
        if self.page == Page::Play {
            let entry = self.play.current()?;
            return entry
                .game
                .moves
                .get(entry.cursor.checked_sub(1)?)
                .copied()
                .map(review_data::squares);
        }
        let data = self.data();
        if let Some(i) = data.active_variation {
            let v = &data.variations[i];
            if let Some(j) = v.cursor.checked_sub(1) {
                return data
                    .variations
                    .node(i, j + 1)
                    .played
                    .map(review_data::squares);
            }
        }
        let index = data.ply.checked_sub(1)?;
        // Packed moves were decoded at parse time; no SAN re-parse per frame.
        // The SAN fallback only covers games assembled outside the parser
        // (incremental builders that push strings without recording packed).
        data.game
            .packed_move(index)
            .map(review_data::packed_squares)
            .or_else(|| {
                data.game
                    .moves
                    .get(index)
                    .and_then(|san| {
                        san.parse::<shakmaty::san::SanPlus>()
                            .ok()?
                            .san
                            .to_move(&data.game.positions()[index])
                            .ok()
                    })
                    .map(review_data::squares)
            })
    }
    pub(super) fn variation_node_id(&self) -> Option<String> {
        self.data().variation_node_id()
    }
    #[cfg(test)]
    pub(super) fn apply_variation_classification(
        &mut self,
        node_id: &str,
        classification: engineroom_backend::review::types::Classification,
    ) {
        self.data_mut()
            .apply_variation_classification(node_id, classification);
    }
    pub fn explore_candidate(&mut self) {
        if self.training_active() {
            return;
        }
        let lines = self.candidates();
        let selected = self.data().selected_candidate;
        let Some(line) = lines.get(selected) else {
            return;
        };
        if line.moves.is_empty() {
            return;
        }
        let position = self.position().clone();
        let data = self.data_mut();
        let i = match data.active_variation {
            Some(parent) => {
                let cursor = data.variations[parent].cursor;
                data.variations.branch(parent, cursor)
            }
            None => {
                let ply = data.ply;
                data.variations.root(ply, position)
            }
        };
        let start = data.variations[i].cursor;
        for m in &line.moves {
            data.variations.append(i, *m);
        }
        data.variations[i].cursor = start;
        data.active_variation = Some(i);
        data.board.selected_square = None;
        self.review.playing = true;
        self.review.next_step = self.review.clock + 0.65;
    }
    pub fn toggle_playback(&mut self) {
        if self.training_active() {
            return;
        }
        let was_not_playing = !self.review.playing;
        self.review.playing = !self.review.playing;
        self.review.next_step = self.review.clock + 0.65;
        self.workspace.update_data(|data| {
            let cursor =
                |data: &ReviewData| data.active_variation.map(|i| data.variations[i].cursor);
            let before = (
                data.board.selected_square,
                data.selected_candidate,
                cursor(data),
            );
            data.board.selected_square = None;
            data.selected_candidate = 0;
            // Restart a finished variation from its branch origin.
            if was_not_playing
                && let Some(i) = data.active_variation
                && data.variations[i].cursor == data.variations[i].len()
            {
                data.variations[i].cursor = data.variations[i]
                    .branch_from
                    .map_or(0, |(_, cursor)| cursor);
            }
            let after = (
                data.board.selected_square,
                data.selected_candidate,
                cursor(data),
            );
            ((), before != after)
        });
    }
    pub fn tick(&mut self, now: f64) -> bool {
        self.review.clock = now;
        if self.training_active() {
            return self.tick_training(now);
        }
        if !self.review.playing || now < self.review.next_step {
            return false;
        }
        // Keep playback on the current position until its live search has completed;
        // manual navigation still cancels it immediately through the session intent.
        if self.data().live_running && self.preferences.live_engine && self.live_ready() {
            return false;
        }
        let data = self.data_mut();
        let Some(i) = data.active_variation else {
            self.review.playing = false;
            return false;
        };
        let v = &mut data.variations[i];
        v.cursor = (v.cursor + 1).min(v.len());
        let done = v.cursor >= v.len();
        data.board.selected_square = None;
        data.selected_candidate = 0;
        self.review.playing = !done;
        self.review.next_step = now + 0.65;
        true
    }
    pub fn click_square(&mut self, index: usize) {
        if self.training_active() {
            self.training_click_square(index);
            return;
        }
        if self.page == Page::Play && !self.play_can_move() {
            return;
        }
        if self.promotion_pending().is_some() {
            return;
        }
        self.review.playing = false;
        let target = Square::new((index ^ 56) as u32);
        if let Some(from) = self.selected_square() {
            let source = Square::new((from ^ 56) as u32);
            let m = self
                .position()
                .legal_moves()
                .into_iter()
                .find(|m| m.from() == Some(source) && review_data::squares(*m).1 == index);
            if let Some(m) = m {
                if m.promotion().is_some() {
                    self.update_board(BoardIntent::AwaitPromotion { from, to: index });
                    return;
                }
                self.play_exploration_move(m);
                return;
            }
        }
        let selected = self
            .position()
            .board()
            .piece_at(target)
            .filter(|p| p.color == self.position().turn())
            .map(|_| index);
        self.update_board(BoardIntent::Select(selected));
    }
    pub fn promote(&mut self, role: Role) {
        if self.training_active() {
            self.training_promote(role);
            return;
        }
        if self.page == Page::Play && !self.play_can_move() {
            return;
        }
        let Some((from, target)) = self.promotion_pending() else {
            return;
        };
        self.update_board(BoardIntent::CancelPromotion);
        let source = Square::new((from ^ 56) as u32);
        if let Some(m) = self.position().legal_moves().into_iter().find(|m| {
            m.from() == Some(source)
                && review_data::squares(*m).1 == target
                && m.promotion() == Some(role)
        }) {
            self.play_exploration_move(m);
        }
    }
    pub(crate) fn play_exploration_move(&mut self, m: shakmaty::Move) {
        if self.training_active() {
            return;
        }
        if self.page == Page::Play {
            self.push_play_move(m);
            return;
        }
        let position = self.position().clone();
        let data = self.data_mut();
        let i = match data.active_variation {
            Some(i) if data.variations[i].cursor < data.variations[i].len() => {
                let cursor = data.variations[i].cursor;
                data.variations.branch(i, cursor)
            }
            Some(i) => i,
            None => {
                let ply = data.ply;
                data.variations.root(ply, position)
            }
        };
        data.active_variation = Some(i);
        data.variations.append(i, m);
        data.board.selected_square = None;
        data.selected_candidate = 0;
    }
    pub fn critical_matches(&self, ply: usize) -> bool {
        self.classification(ply)
            .is_some_and(|class| class.critical())
            && self.focus().side == self.move_side(ply)
    }
    pub fn next_critical(&mut self) {
        if self.training_active() {
            return;
        }
        let (ply, len) = {
            let data = self.data();
            (data.ply, data.game.moves.len())
        };
        if let Some(ply) = ((ply + 1)..=len).find(|&p| self.critical_matches(p)) {
            self.go_to(ply);
        }
    }
    pub fn previous_critical(&mut self) {
        if self.training_active() {
            return;
        }
        if let Some(ply) = (1..self.data().ply)
            .rev()
            .find(|&p| self.critical_matches(p))
        {
            self.go_to(ply);
        }
    }
}
