//! Assemble evaluated positions into a complete review.
use super::{Game, invalid, opening, phases};
use crate::review::{scoring::*, types::*};

pub fn position_analysis(raw: &RawPosition, ply: usize, phase: Phase) -> PositionAnalysis {
    owned_analysis(raw.clone(), ply, phase)
}

pub(crate) fn owned_analysis(raw: RawPosition, ply: usize, phase: Phase) -> PositionAnalysis {
    let chance = win_pct(raw.cp);
    assemble(raw, ply, phase, chance)
}

fn assemble(raw: RawPosition, ply: usize, phase: Phase, chance: f64) -> PositionAnalysis {
    let white = raw.fen.split_whitespace().nth(1) != Some("b");
    let white_chance = if white { chance } else { 100.0 - chance };
    PositionAnalysis {
        ply,
        fen: raw.fen,
        phase,
        depth: raw.depth,
        cp: raw.cp,
        win_pct: white_chance,
        pv: raw.pv,
        search: None,
        triage_lines: None,
        evidence: None,
        lines: raw
            .lines
            .into_iter()
            .map(|l| PvLine {
                depth: l.depth,
                multipv: l.multipv,
                san: l.san,
                cp: if white { l.cp } else { l.cp.saturating_neg() },
                win_pct: if l.cp == raw.cp {
                    white_chance
                } else {
                    white_win_pct(l.cp, white)
                },
                pv: l.pv,
            })
            .collect(),
    }
}
/// Clone-then-build convenience wrapper for callers that still hold their
/// batch; hot paths should move the batch through [`build_owned`] instead.
pub fn build(game: &Game, raw: &[RawPosition]) -> Result<ReviewResult> {
    build_owned(game, raw.to_vec())
}

pub fn build_owned(game: &Game, raw: Vec<RawPosition>) -> Result<ReviewResult> {
    if raw.len() != game.moves.len() + 1 {
        return Err(invalid("Avaliações incompletas."));
    }
    let phases = phases(raw.iter().map(|r| &r.fen));
    // Keep side-to-move probabilities separate to avoid rounding via a
    // double complement when scoring Black's moves.
    let chances: Vec<_> = raw.iter().map(|r| win_pct(r.cp)).collect();
    let positions: Vec<_> = raw
        .into_iter()
        .enumerate()
        .map(|(i, r)| assemble(r, i, phases[i], chances[i]))
        .collect();
    let book = opening(&game.moves);
    let moves: Vec<_> = game
        .moves
        .iter()
        .map(|m| {
            let before = &positions[m.ply - 1];
            let after = &positions[m.ply];
            let win_pct_before = chances[m.ply - 1];
            let win_pct_after = 100.0 - chances[m.ply];
            let win_pct_loss = (win_pct_before - win_pct_after).max(0.0);
            let is_book = book.as_ref().is_some_and(|(n, _)| m.ply <= *n);
            let best_uci = before
                .pv
                .first()
                .filter(|uci| uci.uci().to_move(&game.positions[m.ply - 1]).is_ok())
                .map(ToString::to_string);
            let best_move_available = best_uci.is_some();
            MoveAnalysis {
                played: m.clone(),
                classification: classify(win_pct_loss, is_book),
                win_pct_before,
                win_pct_after,
                win_pct_loss,
                cp_loss: (before.cp as f64 + after.cp as f64).max(0.0),
                best_uci,
                decision_evidence: Some(DecisionEvidence {
                    before_ply: m.ply - 1,
                    best_move_available,
                    played_move_value_ply: m.ply,
                }),
                critical_verification: None,
                is_book,
                eco: if is_book {
                    book.as_ref().map(|(_, e)| e.clone())
                } else {
                    None
                },
            }
        })
        .collect();
    let values: Vec<_> = positions.iter().map(|p| p.win_pct).collect();
    let colors = moves.iter().map(|m| m.played.color.as_str());
    Ok(ReviewResult {
        accuracy_model: ACCURACY_MODEL.into(),
        accuracy: accuracy_iter(colors, &values),
        accuracy_by_phase: phase_accuracy(&moves, &phases, &values),
        positions,
        moves,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::core::{extract, terminal_raw};

    #[test]
    fn assembly_moves_pvs_and_preserves_side_to_move_rounding() {
        let game = extract("1. e4 e5 2. Nf3 *").unwrap();
        let scores = [0, -917, 73, 1001];
        let mut raw: Vec<_> = game
            .fens
            .iter()
            .zip(scores)
            .map(|(fen, cp)| terminal_raw(fen, cp))
            .collect();
        raw[1].lines[0].pv.push(game.moves[1].uci);
        let allocation = raw[1].lines[0].pv.as_ptr();
        let result = build_owned(&game, raw).unwrap();
        assert_eq!(result.positions[1].lines[0].pv.as_ptr(), allocation);
        for (m, pair) in result.moves.iter().zip(scores.windows(2)) {
            assert_eq!(m.win_pct_before.to_bits(), win_pct(pair[0]).to_bits());
            assert_eq!(
                m.win_pct_after.to_bits(),
                (100.0 - win_pct(pair[1])).to_bits()
            );
        }
    }
}
