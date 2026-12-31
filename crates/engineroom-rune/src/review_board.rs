//! Review board intents: move navigation, variations, playback and
//! square input. Board reads resolve by page (Play match or review).
use super::*;
use engineroom_backend::review::types::FocusSide;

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
        self.review.return_ply = None;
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
        if self.page == Page::Puzzles
            && let Some(p) = &self.puzzles.round.current
        {
            return &p.position;
        }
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
    #[cfg(test)]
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
        self.open_line(&line.moves);
        self.review.playing = true;
        self.review.next_step = self.review.clock + 0.65;
    }
    /// Opens `moves` as a variation of the visible position, at its origin.
    /// A line that is already there is reused instead of repeated.
    fn open_line(&mut self, moves: &[shakmaty::Move]) -> usize {
        let position = self.position().clone();
        let data = self.data_mut();
        let lines = &data.variations;
        let origin = data.active_variation.map(|i| (i, lines[i].cursor));
        let root_ply = data
            .active_variation
            .map_or(data.ply, |i| lines[i].root_ply);
        let start = origin.map_or(0, |(_, cursor)| cursor);
        let existing = (0..lines.len()).find(|&i| {
            let v = &lines[i];
            v.root_ply == root_ply
                && v.branch_from == origin
                && v.len() >= start + moves.len()
                && moves
                    .iter()
                    .enumerate()
                    .all(|(j, m)| lines.node(i, start + j + 1).played == Some(*m))
        });
        let i = existing.unwrap_or_else(|| {
            let i = match origin {
                Some((parent, cursor)) => data.variations.branch(parent, cursor),
                None => data.variations.root(root_ply, position),
            };
            for m in moves {
                data.variations.append(i, *m);
            }
            i
        });
        data.variations[i].cursor = start;
        data.active_variation = Some(i);
        data.board.selected_square = None;
        i
    }
    /// Shows the line that should have been played instead of the visible
    /// mainline move, with its first move already on the board.
    pub fn show_better_move(&mut self) {
        if self.training_active() || self.active_variation().is_some() {
            return;
        }
        let ply = self.ply();
        let Some((best, _)) = self.better_move(ply) else {
            return;
        };
        let before = &self.game().positions()[ply - 1];
        let first = |pv: &[engineroom_backend::review::types::PackedMove]| {
            pv.first().and_then(|m| m.uci().to_move(before).ok()) == Some(best)
        };
        let mut moves = Vec::new();
        if let Some(analysis) = self
            .real_result()
            .as_ref()
            .and_then(|result| result.positions.get(ply - 1))
            && let Some(pv) = std::iter::once(&analysis.pv)
                .chain(analysis.lines.iter().map(|line| &line.pv))
                .find(|pv| first(pv))
        {
            let mut board = before.clone();
            for m in pv {
                let Ok(m) = m.uci().to_move(&board) else {
                    break;
                };
                board.play_unchecked(m);
                moves.push(m);
            }
        }
        if moves.is_empty() {
            moves.push(best);
        }
        self.go_to(ply - 1);
        let i = self.open_line(&moves);
        let data = self.data_mut();
        data.variations[i].cursor = 1;
        if data.variations.node(i, 1).class.is_none() {
            data.variations.set_class(
                i,
                1,
                Some(engineroom_backend::review::types::Classification::Melhor),
            );
        }
        self.review.return_ply = Some(ply);
    }
    /// Leaves the variation for the mainline move it came from.
    pub fn return_to_game(&mut self) {
        let root = self.ply();
        let ply = self.review.return_ply.filter(|&ply| ply == root + 1);
        self.clear_square_selection();
        self.go_to(ply.unwrap_or(root));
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
    /// Whether the piece on `index` can be picked up now.
    fn can_drag_square(&self, index: usize) -> bool {
        let ready = if self.page == Page::Puzzles {
            self.puzzles
                .round
                .current
                .as_ref()
                .is_some_and(|puzzle| !puzzle.line.is_empty())
        } else if self.training_active() {
            self.training.can_attempt()
                && !self.training.animation_running()
                && self.promotion_pending().is_none()
        } else {
            (self.page != Page::Play || self.play_can_move()) && self.promotion_pending().is_none()
        };
        let position = self.board_position();
        let source = Square::new((index ^ 56) as u32);
        ready && position.board().color_at(source) == Some(position.turn())
    }
    /// Moves the held piece to `point`, picking it up from `from` first.
    pub(crate) fn drag_square(&mut self, from: usize, point: [f32; 2]) {
        if let Some(drag) = &mut self.board_drag {
            drag.point = point;
        } else if self.can_drag_square(from) {
            if self.page == Page::Puzzles {
                self.puzzles.round.motion.clear();
            } else {
                self.review.playing = false;
            }
            self.board_drag = Some(BoardDrag {
                from,
                point,
                position: self.board_position().clone(),
                flipped: self.flipped(),
            });
        }
    }
    /// The held piece, while the board is still the one it was taken from.
    pub(crate) fn dragged_piece(&self) -> Option<&BoardDrag> {
        self.board_drag.as_ref().filter(|drag| {
            drag.flipped == self.flipped()
                && drag.position == *self.board_position()
                && self.can_drag_square(drag.from)
        })
    }
    /// Releases the held piece. Only a legal destination plays; anywhere else
    /// the piece goes home and the selection stays as it was.
    pub(crate) fn drop_square(&mut self) -> bool {
        let drop = self.dragged_piece().and_then(|drag| {
            let to = drag.over()?;
            let source = Square::new((drag.from ^ 56) as u32);
            drag.position
                .legal_moves()
                .into_iter()
                .any(|m| m.from() == Some(source) && review_data::squares(m).1 == to)
                .then_some((drag.from, to))
        });
        self.board_drag = None;
        let Some((from, to)) = drop else {
            return false;
        };
        // A second press would deselect the piece being dragged, unless a
        // puzzle still offers a promotion: there it takes that offer back.
        if self.selected_square() != Some(from)
            || (self.page == Page::Puzzles && self.puzzles.round.promotion.is_some())
        {
            self.click_square(from);
        }
        self.click_square(to);
        true
    }
    pub fn click_square(&mut self, index: usize) {
        if self.page == Page::Puzzles {
            return self.puzzles.click(index, None);
        }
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
    /// Whether the chosen player has a mistake to visit.
    pub fn has_critical(&self) -> bool {
        (1..=self.game().moves.len()).any(|ply| self.critical_matches(ply))
    }
    /// [`Self::next_critical`] that starts over after the last mistake.
    pub fn cycle_critical(&mut self) {
        if let Some(ply) = self.next_matching(|s, ply| s.critical_matches(ply)) {
            self.go_to(ply);
        }
    }
    /// Shows the next move of `class` played by `side`, starting over at the end.
    pub fn show_class(&mut self, class: review_data::Classification, side: FocusSide) {
        let found = self.next_matching(|s, ply| {
            s.classification(ply) == Some(class) && s.move_side(ply) == side
        });
        if let Some(ply) = found {
            self.go_to(ply);
            self.set_review_tab(ReviewTab::Moves);
        }
    }
    fn next_matching(&self, matches: impl Fn(&Self, usize) -> bool) -> Option<usize> {
        let (ply, len) = (self.ply(), self.game().moves.len());
        ((ply + 1)..=len).chain(1..=ply).find(|&p| matches(self, p))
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
