//! Analysis lookup for the visible review position: original review
//! results merged with live searches, candidate lines and classifications.
use super::*;
use crate::positions::PosId;

/// Moves of each candidate line shown in the panel; more never fits its row.
const PREVIEW_PLIES: usize = 6;

impl State {
    pub fn classification(&self, ply: usize) -> Option<review_data::Classification> {
        if ply == 0 {
            return None;
        }

        let moves = &self.data().result().as_ref()?.moves;
        let class = moves
            .get(ply - 1)
            .filter(|m| m.played.ply == ply)
            .or_else(|| moves.iter().find(|m| m.played.ply == ply))?
            .classification;
        Some(display_classification(class))
    }
    pub(super) fn analysis_at(&self, id: PosId) -> Option<PositionAnalysisRef<'_>> {
        let data = self.data();
        pick_position(data.original_analysis(id), data.live_analysis(id))
    }
    #[cfg(test)]
    pub fn position_analysis(
        &self,
    ) -> Option<&engineroom_backend::review::types::PositionAnalysis> {
        self.analysis_at(self.data().position_id())
    }
    pub fn displayed_classification(&self) -> Option<review_data::Classification> {
        let data = self.data();
        if let Some((i, cursor)) = data.visible_variation_cursor() {
            let variation = data.variations.get(i)?;
            if cursor == 0 {
                return self.classification(variation.root_ply);
            }
            Some(display_classification(
                data.variations.node(i, cursor).class?,
            ))
        } else {
            self.classification(data.ply)
        }
    }
    pub(super) fn candidate_analysis(
        &self,
    ) -> Option<&engineroom_backend::review::types::PositionAnalysis> {
        let data = self.data();
        let id = data.position_id();
        pick_candidate(data.original_analysis(id), data.live_analysis(id))
    }
    pub(super) fn candidate_roots_from(
        &self,
        analysis: Option<&engineroom_backend::review::types::PositionAnalysis>,
        board: &Chess,
        lines: usize,
    ) -> Vec<Option<shakmaty::Move>> {
        analysis
            .into_iter()
            .flat_map(|analysis| &analysis.lines)
            .take(lines)
            .map(|line| line.pv.first()?.uci().to_move(board).ok())
            .collect()
    }
    /// Resolves only candidate roots for board overlays, without replaying their continuations.
    #[cfg(test)]
    pub fn candidate_roots(&self) -> Vec<Option<shakmaty::Move>> {
        self.candidate_roots_from(
            self.candidate_analysis(),
            self.position(),
            self.preferences.lines,
        )
    }
    pub fn candidates(&self) -> Vec<review_data::Candidate> {
        self.build_candidates(false)
    }
    /// The engine's better move for an analyzed mainline ply, when it differs
    /// from the move played.
    pub fn better_move(&self, ply: usize) -> Option<(shakmaty::Move, String)> {
        let index = ply.checked_sub(1)?;
        let data = self.data();
        let analyzed = data.result().as_ref()?.moves.get(index)?;
        if analyzed.played.ply != ply {
            return None;
        }
        let before = data.game.positions().get(index)?;
        let best = analyzed
            .best_uci
            .as_ref()?
            .parse::<shakmaty::uci::UciMove>()
            .ok()?
            .to_move(before)
            .ok()?;
        if analyzed.played.uci.uci().to_move(before).ok() == Some(best) {
            return None;
        }
        let san = shakmaty::san::SanPlus::from_move_and_play_unchecked(&mut before.clone(), best);
        Some((best, san.to_string()))
    }
    /// Every listed line shows how it continues, up to [`PREVIEW_PLIES`].
    #[cfg(test)]
    pub fn candidate_previews(&self) -> Vec<review_data::Candidate> {
        self.build_candidates(true)
    }
    pub(super) fn build_candidates(&self, preview: bool) -> Vec<review_data::Candidate> {
        self.build_candidates_from(self.candidate_analysis(), preview)
    }
    pub(super) fn build_candidates_from(
        &self,
        candidate: Option<&engineroom_backend::review::types::PositionAnalysis>,
        preview: bool,
    ) -> Vec<review_data::Candidate> {
        use shakmaty::san::SanPlus;
        candidate
            .map(|position| {
                position
                    .lines
                    .iter()
                    .take(if preview {
                        self.preferences.lines
                    } else {
                        usize::MAX
                    })
                    .map(|line| {
                        let mut board = self.position().clone();
                        let mut moves = Vec::new();
                        let mut san = Vec::new();
                        let depth = if preview {
                            line.pv.len().min(PREVIEW_PLIES)
                        } else {
                            line.pv.len()
                        };
                        for uci in line.pv.iter().take(depth) {
                            let Ok(m) = uci.uci().to_move(&board) else {
                                break;
                            };
                            san.push(
                                SanPlus::from_move_and_play_unchecked(&mut board, m).to_string(),
                            );
                            moves.push(m);
                        }
                        review_data::Candidate {
                            moves,
                            san,
                            cp: line.cp,
                            depth: line.depth.unwrap_or(position.depth) as usize,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

type PositionAnalysisRef<'a> = &'a engineroom_backend::review::types::PositionAnalysis;

fn pick_position<'a>(
    original: Option<PositionAnalysisRef<'a>>,
    live: Option<PositionAnalysisRef<'a>>,
) -> Option<PositionAnalysisRef<'a>> {
    match (original, live) {
        (Some(a), Some(b)) => Some(if prefer_incoming(a, b) { b } else { a }),
        (Some(a), None) => Some(a),
        (None, b) => b,
    }
}

fn pick_candidate<'a>(
    original: Option<PositionAnalysisRef<'a>>,
    live: Option<PositionAnalysisRef<'a>>,
) -> Option<PositionAnalysisRef<'a>> {
    match (original, live) {
        (Some(a), Some(b)) if (b.lines.len(), b.depth) > (a.lines.len(), a.depth) => Some(b),
        (Some(a), _) => Some(a),
        (None, b) => b,
    }
}

/// The visible position's analysis, resolved once in [`FrameAnalysis::new`]
/// and borrowed by every component of the frame.
/// Candidate previews still replay PVs lazily, only when the panel asks.
pub struct FrameAnalysis<'a> {
    position: Option<PositionAnalysisRef<'a>>,
    candidate: Option<PositionAnalysisRef<'a>>,
    last_move: Option<(usize, usize)>,
    classification: Option<review_data::Classification>,
}

impl<'a> FrameAnalysis<'a> {
    pub fn new(state: &'a State) -> Self {
        let in_review = state.page == Page::Review;
        let (position, candidate) = if in_review {
            let data = state.data();
            let id = data.position_id();
            let original = data.original_analysis(id);
            let live = data.live_analysis(id);
            (
                pick_position(original, live),
                pick_candidate(original, live),
            )
        } else {
            (None, None)
        };
        Self {
            position,
            candidate,
            last_move: state.last_move(),
            // Badges render only with feedback enabled; skip the lookup otherwise.
            classification: (in_review && state.preferences.feedback)
                .then(|| state.displayed_classification())
                .flatten(),
        }
    }

    pub fn position(&self) -> Option<PositionAnalysisRef<'a>> {
        self.position
    }

    #[cfg(test)]
    pub fn candidate(&self) -> Option<PositionAnalysisRef<'a>> {
        self.candidate
    }

    pub fn last_move(&self) -> Option<(usize, usize)> {
        self.last_move
    }

    pub fn classification(&self) -> Option<review_data::Classification> {
        self.classification
    }

    pub fn candidate_roots(&self, state: &State) -> Vec<Option<shakmaty::Move>> {
        state.candidate_roots_from(self.candidate, state.position(), state.preferences.lines)
    }

    pub fn candidate_previews(&self, state: &State) -> Vec<review_data::Candidate> {
        state.build_candidates_from(self.candidate, true)
    }
}

pub(crate) fn display_classification(
    class: engineroom_backend::review::types::Classification,
) -> review_data::Classification {
    use engineroom_backend::review::types::Classification as C;
    use review_data::Classification as D;
    match class {
        C::Livro => D::Book,
        C::Melhor => D::Best,
        C::Excelente => D::Excellent,
        C::Bom => D::Good,
        C::Imprecisao => D::Inaccuracy,
        C::Erro => D::Mistake,
        C::Blunder => D::Blunder,
    }
}
pub(crate) fn prefer_live(
    old: &engineroom_backend::review::types::PositionAnalysis,
    new: &engineroom_backend::review::types::PositionAnalysis,
) -> bool {
    let old_playback = old.search.as_ref().is_some_and(|s| s.purpose == "playback");
    let new_playback = new.search.as_ref().is_some_and(|s| s.purpose == "playback");
    if old_playback != new_playback && old.lines.len() != new.lines.len() {
        return new.lines.len() > old.lines.len();
    }
    prefer_incoming(old, new)
}

pub(super) fn prefer_incoming(
    old: &engineroom_backend::review::types::PositionAnalysis,
    new: &engineroom_backend::review::types::PositionAnalysis,
) -> bool {
    if old.fen != new.fen {
        return true;
    }
    if old.depth != new.depth {
        return new.depth > old.depth;
    }
    let old_purpose = old.search.as_ref().map(|search| search.purpose.as_str());
    let new_purpose = new.search.as_ref().map(|search| search.purpose.as_str());
    if old_purpose != new_purpose {
        if new_purpose == Some("playback") {
            return false;
        }
        if old_purpose == Some("playback") {
            return true;
        }
    }
    if old.lines.len() != new.lines.len() {
        return new.lines.len() > old.lines.len();
    }
    !matches!((&old.search, &new.search), (Some(a), Some(b)) if a.multipv == b.multipv && a.movetime_ms > b.movetime_ms)
}
