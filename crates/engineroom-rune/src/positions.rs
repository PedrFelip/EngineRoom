//! Position identity inside one review: indices instead of FEN strings.
//!
//! Every position a review can show lives in one of two append-only arrays,
//! the mainline and the variation arena. [`PosId`] numbers them in one range
//! (mainline plies first, then arena nodes), so per-position data is a flat
//! array. FEN exists only at the borders: engine requests, sessions and PGN.
use crate::state::ReviewData;
use engineroom_backend::review::types::{LiveSettings, PositionAnalysis};
use shakmaty::{Chess, Position};

/// Index of a position in one review. Meaningless in any other review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PosId(u32);

impl PosId {
    fn new(index: usize) -> Self {
        Self(u32::try_from(index).expect("review exceeds u32 positions"))
    }
    fn index(self) -> usize {
        self.0 as usize
    }
}

/// Everything that identifies a live search. Comparing it on every bridge
/// poll allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LiveKey {
    pub position: PosId,
    /// Line and cursor receiving the move's classification.
    pub variation: Option<(usize, usize)>,
    pub enabled: bool,
    pub settings: LiveSettings,
}

/// Live results by [`PosId`]. Few positions are ever searched live, so an
/// empty slot costs one pointer.
#[derive(Clone, Default)]
pub(crate) struct LiveResults(Vec<Option<Box<PositionAnalysis>>>);

impl LiveResults {
    pub fn clear(&mut self) {
        self.0.clear();
    }
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }
    fn get(&self, id: PosId) -> Option<&PositionAnalysis> {
        self.0.get(id.index())?.as_deref()
    }
    fn insert(&mut self, id: PosId, analysis: PositionAnalysis) {
        if self.0.len() <= id.index() {
            self.0.resize(id.index() + 1, None);
        }
        self.0[id.index()] = Some(Box::new(analysis));
    }
}

/// Same board and same clocks: exactly the positions that share a FEN.
fn same_position(a: &Chess, b: &Chess) -> bool {
    a.fullmoves() == b.fullmoves() && a.halfmoves() == b.halfmoves() && a == b
}

impl ReviewData {
    /// The visible position.
    pub(crate) fn position_id(&self) -> PosId {
        match self.active_variation {
            None => PosId::new(self.ply),
            Some(line) => self.variation_position_id(line, self.variations[line].cursor),
        }
    }

    /// A variation position. One that also occurs in the game is the game's:
    /// the move counters allow a single candidate, at the same ply.
    pub(crate) fn variation_position_id(&self, line: usize, cursor: usize) -> PosId {
        let mainline = self.game.positions();
        let ply = self.variations[line].root_ply + cursor;
        let position = &self.variations.node(line, cursor).position;
        if mainline
            .get(ply)
            .is_some_and(|played| same_position(played, position))
        {
            PosId::new(ply)
        } else {
            PosId::new(mainline.len() + self.variations.node_index(line, cursor))
        }
    }

    fn position(&self, id: PosId) -> Option<&Chess> {
        let mainline = self.game.positions();
        match id.index().checked_sub(mainline.len()) {
            None => mainline.get(id.index()),
            Some(node) => self.variations.position(node),
        }
    }

    /// The review's own analysis; only mainline positions have one.
    pub(crate) fn original_analysis(&self, id: PosId) -> Option<&PositionAnalysis> {
        self.real_result
            .as_ref()?
            .positions
            .get(id.index())
            .filter(|analysis| analysis.ply == id.index())
    }

    /// The live analysis of a position. Two lines may transpose into the same
    /// position, so a node without its own result looks for a twin's.
    pub(crate) fn live_analysis(&self, id: PosId) -> Option<&PositionAnalysis> {
        self.live_results.get(id).or_else(|| {
            let mainline = self.game.positions().len();
            if id.index() < mainline {
                return None;
            }
            let position = self.position(id)?;
            self.live_results
                .0
                .iter()
                .enumerate()
                .skip(mainline)
                .filter_map(|(index, slot)| Some((index, slot.as_deref()?)))
                .find(|(index, _)| {
                    self.position(PosId::new(*index))
                        .is_some_and(|twin| same_position(twin, position))
                })
                .map(|(_, analysis)| analysis)
        })
    }

    /// Keeps the better of the stored and the incoming live analysis.
    pub(crate) fn record_live(&mut self, id: PosId, analysis: PositionAnalysis) {
        if self
            .live_analysis(id)
            .is_none_or(|old| crate::state::prefer_live(old, &analysis))
        {
            self.live_results.insert(id, analysis);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::State;

    fn play(state: &mut State, moves: &[&str]) {
        for uci in moves {
            let m = uci
                .parse::<shakmaty::uci::UciMove>()
                .unwrap()
                .to_move(state.position())
                .unwrap();
            state.play_exploration_move(m);
        }
    }

    #[test]
    fn a_variation_reaching_a_game_position_shares_its_identity() {
        let mut state = State::fixture();
        let first = state.game().packed_move(0).unwrap().uci().to_string();
        state.data_mut().variations.root(0, Chess::default());
        state.data_mut().active_variation = Some(0);
        assert_eq!(state.data().position_id(), PosId(0));
        let m = first
            .parse::<shakmaty::uci::UciMove>()
            .unwrap()
            .to_move(state.position())
            .unwrap();
        state.data_mut().variations.append(0, m);
        assert_eq!(state.data().position_id(), PosId(1));
    }

    #[test]
    fn transposed_lines_share_live_results_but_different_clocks_do_not() {
        let analysis = State::fixture().real_result().as_ref().unwrap().positions[0].clone();
        let mut state = State::fixture();
        state.go_to(0);
        play(&mut state, &["a2a3", "a7a6", "h2h3"]);
        let first = state.data().position_id();
        state.data_mut().record_live(first, analysis);

        state.data_mut().active_variation = None;
        state.go_to(0);
        play(&mut state, &["h2h3", "a7a6", "a2a3"]);
        let second = state.data().position_id();
        assert_ne!(first, second);
        assert!(state.data().live_analysis(second).is_some());

        // The same board two moves later is another FEN, thus another search.
        play(&mut state, &["b8c6", "b1c3", "c6b8", "c3b1"]);
        assert!(
            state
                .data()
                .live_analysis(state.data().position_id())
                .is_none()
        );
    }
}
