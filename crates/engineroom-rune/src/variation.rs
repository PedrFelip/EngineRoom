//! Append-only review arena. IDs stay private, never cross reviews and are never recycled.
use engineroom_backend::review::types::Classification;
use shakmaty::{Chess, Move, Position, san::SanPlus};
use std::{
    ops::{Deref, DerefMut},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NodeId(u32);

#[derive(Clone)]
pub struct Node {
    parent: Option<NodeId>,
    pub position: Chess,
    pub played: Option<Move>,
    pub san: String,
    pub class: Option<Classification>,
}

#[derive(Clone)]
pub struct Variation {
    pub root_ply: usize,
    pub branch_from: Option<(usize, usize)>,
    pub cursor: usize,
    // The split position followed by only this line's new nodes.
    suffix: Vec<NodeId>,
}

impl Variation {
    fn start(&self) -> usize {
        self.branch_from.map_or(0, |(_, split)| split)
    }
    pub fn len(&self) -> usize {
        self.start() + self.suffix.len() - 1
    }
}

#[derive(Clone, Default)]
pub struct Variations {
    revision: u64,
    nodes: Arc<Vec<Node>>,
    lines: Arc<Vec<Variation>>,
}
impl Deref for Variations {
    type Target = [Variation];
    fn deref(&self) -> &Self::Target {
        &self.lines
    }
}
impl DerefMut for Variations {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.changed();
        Arc::make_mut(&mut self.lines).as_mut_slice()
    }
}

impl Variations {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    // Distinct descendants of a cloned arena must never share a revision
    // after editing, even if the two branches have the same length.
    fn changed(&mut self) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.revision = NEXT.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub fn clear(&mut self) {
        *self = Self::default();
        // A cleared arena must not reuse the empty-arena revision (0):
        // that would alias a previously checkpointed empty signature.
        self.changed();
    }
    fn insert(
        &mut self,
        parent: Option<NodeId>,
        position: Chess,
        played: Option<Move>,
        san: String,
    ) -> NodeId {
        let id = NodeId(u32::try_from(self.nodes.len()).expect("review exceeds u32 nodes"));
        self.changed();
        Arc::make_mut(&mut self.nodes).push(Node {
            parent,
            position,
            played,
            san,
            class: None,
        });
        id
    }
    pub fn root(&mut self, root_ply: usize, position: Chess) -> usize {
        let id = self.insert(None, position, None, String::new());
        Arc::make_mut(&mut self.lines).push(Variation {
            root_ply,
            branch_from: None,
            cursor: 0,
            suffix: vec![id],
        });
        self.len() - 1
    }
    fn id(&self, mut line: usize, ply: usize) -> NodeId {
        loop {
            let v = &self[line];
            if let Some(offset) = ply.checked_sub(v.start()) {
                return v.suffix[offset];
            }
            line = v.branch_from.expect("prefix belongs to parent").0;
        }
    }
    /// Where a line's position lives in the arena; never reused or moved.
    pub(crate) fn node_index(&self, line: usize, ply: usize) -> usize {
        self.id(line, ply).0 as usize
    }
    pub(crate) fn position(&self, node: usize) -> Option<&Chess> {
        self.nodes.get(node).map(|node| &node.position)
    }
    pub fn node(&self, line: usize, ply: usize) -> &Node {
        &self.nodes[self.id(line, ply).0 as usize]
    }
    /// Walk a full prefix backwards in linear time even across nested splits.
    pub fn ancestors(&self, line: usize, ply: usize) -> impl Iterator<Item = &Node> {
        std::iter::successors(Some(self.node(line, ply)), |node| {
            node.parent.map(|id| &self.nodes[id.0 as usize])
        })
    }
    pub fn current(&self, line: usize) -> &Node {
        self.node(line, self[line].cursor)
    }
    pub fn set_class(&mut self, line: usize, ply: usize, class: Option<Classification>) {
        let id = self.id(line, ply);
        self.changed();
        Arc::make_mut(&mut self.nodes)[id.0 as usize].class = class;
    }
    pub fn branch(&mut self, parent: usize, split: usize) -> usize {
        let v = Variation {
            root_ply: self[parent].root_ply,
            branch_from: Some((parent, split)),
            cursor: split,
            suffix: vec![self.id(parent, split)],
        };
        self.changed();
        Arc::make_mut(&mut self.lines).push(v);
        self.len() - 1
    }
    pub fn append(&mut self, line: usize, m: Move) {
        let mut position = self.current(line).position.clone();
        let san = SanPlus::from_move_and_play_unchecked(&mut position, m).to_string();
        let parent = self.id(line, self[line].cursor);
        let id = self.insert(Some(parent), position, Some(m), san);
        let v = &mut self[line];
        debug_assert_eq!(v.cursor, v.len());
        v.suffix.push(id);
        v.cursor += 1;
    }
    #[cfg(test)]
    pub fn san(&self, line: usize) -> Vec<String> {
        (1..=self[line].len())
            .map(|ply| self.node(line, ply).san.clone())
            .collect()
    }
}
pub fn board(position: &Chess) -> [char; 64] {
    std::array::from_fn(|index| {
        position
            .board()
            .piece_at(shakmaty::Square::new((index ^ 56) as u32))
            .map_or('.', |p| p.char())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use engineroom_backend::review::core;

    #[test]
    fn nested_splits_share_nodes_and_snapshots_isolate_edits() {
        let mut arena = Variations::default();
        let root = arena.root(0, Chess::default());
        for token in ["e2e4", "e7e5", "g1f3"] {
            let m = token
                .parse::<shakmaty::uci::UciMove>()
                .unwrap()
                .to_move(&arena.current(root).position)
                .unwrap();
            arena.append(root, m);
        }
        let child = arena.branch(root, 2);
        let grandchild = arena.branch(child, 1);
        assert_eq!(arena.nodes.len(), 4);
        assert_eq!(arena.id(grandchild, 1), arena.id(root, 1));
        let snapshot = arena.clone();
        assert!(Arc::ptr_eq(&arena.nodes, &snapshot.nodes));
        assert!(Arc::ptr_eq(&arena.lines, &snapshot.lines));
        arena.set_class(root, 1, Some(Classification::Bom));
        assert_eq!(arena.current(grandchild).class, Some(Classification::Bom));
        assert!(snapshot.current(grandchild).class.is_none());
        arena.clear();
        assert_eq!(snapshot.san(child), ["e4", "e5"]);
    }

    #[test]
    fn clear_gets_a_fresh_revision() {
        let mut arena = Variations::default();
        let root = arena.root(0, Chess::default());
        let m = "e2e4"
            .parse::<shakmaty::uci::UciMove>()
            .unwrap()
            .to_move(&arena.current(root).position)
            .unwrap();
        arena.append(root, m);
        let edited = arena.revision();
        arena.clear();
        assert!(arena.is_empty());
        assert_ne!(arena.revision(), 0);
        assert_ne!(arena.revision(), edited);
        let first_clear = arena.revision();
        let root = arena.root(0, Chess::default());
        let m = "d2d4"
            .parse::<shakmaty::uci::UciMove>()
            .unwrap()
            .to_move(&arena.current(root).position)
            .unwrap();
        arena.append(root, m);
        arena.clear();
        assert_ne!(arena.revision(), 0);
        assert_ne!(arena.revision(), edited);
        assert_ne!(arena.revision(), first_clear);
    }

    #[test]
    fn every_split_matches_independent_replay_and_keeps_the_original_line() {
        let game = core::extract(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/perf/data/immortal.pgn"
        )))
        .unwrap();
        let mut arena = Variations::default();
        let root = arena.root(0, game.positions[0].clone());
        for (ply, played) in game.moves.iter().enumerate() {
            let m = played.uci.uci().to_move(&game.positions[ply]).unwrap();
            arena.append(root, m);
        }
        let mut parent = root;
        for split in (0..game.moves.len()).rev() {
            let branch = arena.branch(parent, split);
            let position = &game.positions[split];
            let legal = position.legal_moves();
            let alternate = legal
                .iter()
                .copied()
                .find(|m| Some(*m) != arena.node(root, split + 1).played)
                .unwrap_or(legal[0]);
            let expected = position.clone().play(alternate).unwrap();
            arena.append(branch, alternate);
            assert_eq!(
                core::fen(&arena.current(branch).position),
                core::fen(&expected),
                "split {split}"
            );
            assert_eq!(arena[branch].len(), split + 1);
            for (ply, fen) in game.fens[..=split].iter().enumerate() {
                assert_eq!(&core::fen(&arena.node(branch, ply).position), fen);
                assert_eq!(arena.id(root, ply), arena.id(branch, ply));
            }
            parent = branch;
        }
        assert_eq!(arena.nodes.len(), 1 + 2 * game.moves.len());
        assert_eq!(
            core::fen(&arena.current(root).position),
            *game.fens.last().unwrap()
        );
    }
}
