//! Builds the bounded, read-only snapshot handed to Luau scripts.
//!
//! No callbacks are exposed: scripts receive plain data and cannot run engine
//! analysis, access files, or call back into the host. Engine candidates are
//! included only when the caller explicitly allows disclosure; Worksheet and
//! untrusted custom scripts never receive them.

use super::{annotations::MAX_VARIATION_PLIES, pgn::Source};
use crate::export::ExportError;
use crate::review::types::{Classification, FocusSide, PackedMove, ReviewResult};
use mlua::{Lua, Table, Value};
use shakmaty::{CastlingMode, Position, fen::Fen, san, uci::UciMove};

/// Controls disclosure of engine candidates to a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InputOptions {
    pub(crate) disclose_engine_lines: bool,
    pub(crate) focus_side: FocusSide,
}

/// One engine candidate half-move, with SAN generated in Rust.
#[derive(Debug, Clone)]
struct LineStep {
    uci: String,
    san: String,
}

/// Builds the complete `input` table for one export job.
pub(crate) fn build(
    lua: &Lua,
    source: &Source,
    result: &ReviewResult,
    options: InputOptions,
) -> Result<Table, ExportError> {
    let input = lua.create_table().map_err(ExportError::from_lua)?;

    let game = lua.create_table().map_err(ExportError::from_lua)?;
    let tags = lua.create_table().map_err(ExportError::from_lua)?;
    for (index, tag) in source.tags.iter().enumerate() {
        let entry = lua.create_table().map_err(ExportError::from_lua)?;
        entry
            .set("name", tag.name.as_str())
            .and_then(|()| entry.set("value", tag.value.as_str()))
            .map_err(ExportError::from_lua)?;
        tags.set(index + 1, entry).map_err(ExportError::from_lua)?;
    }
    let meta = |name: &str| {
        source
            .tags
            .iter()
            .find(|tag| tag.name == name)
            .map_or("", |tag| tag.value.as_str())
    };
    game.set("white", meta("White"))
        .and_then(|()| game.set("black", meta("Black")))
        .and_then(|()| game.set("event", meta("Event")))
        .and_then(|()| game.set("result", result_value(source)))
        .and_then(|()| game.set("fen", meta("FEN")))
        .and_then(|()| game.set("tags", tags))
        .map_err(ExportError::from_lua)?;
    input.set("game", game).map_err(ExportError::from_lua)?;

    let settings = lua.create_table().map_err(ExportError::from_lua)?;
    settings
        .set("maxVariationPlies", MAX_VARIATION_PLIES as u64)
        .and_then(|()| settings.set("focusSide", options.focus_side.uci_letter()))
        .and_then(|()| settings.set("engineLinesAllowed", options.disclose_engine_lines))
        .map_err(ExportError::from_lua)?;
    input
        .set("options", settings)
        .map_err(ExportError::from_lua)?;

    let moves = lua.create_table().map_err(ExportError::from_lua)?;
    let by_ply: std::collections::HashMap<usize, &crate::review::types::PositionAnalysis> =
        result.positions.iter().map(|p| (p.ply, p)).collect();
    for (index, played) in result.moves.iter().enumerate() {
        let entry = lua.create_table().map_err(ExportError::from_lua)?;
        // The analysis of the position before this move, matched by ply and
        // FEN so a reordered or partial review never leaks another line.
        let analysis = by_ply
            .get(&index)
            .copied()
            .filter(|a| a.fen == played.played.fen_before);
        let position = analysis.and_then(|a| position_from_fen(&a.fen));
        let number = position
            .as_ref()
            .map_or((index + 2) / 2, |p| p.fullmoves().get() as usize);
        let top_line = analysis.map_or_else(Vec::new, |a| {
            top_line(
                a.pv.as_slice(),
                a.lines.first().map(|l| l.pv.as_slice()),
                position.as_ref(),
            )
        });
        let disclosed = options.disclose_engine_lines;

        entry
            .set("ply", (index + 1) as u64)
            .and_then(|()| entry.set("moveNumber", number as u64))
            .and_then(|()| entry.set("color", played.played.color.as_str()))
            .and_then(|()| entry.set("san", played.played.san.as_str()))
            .and_then(|()| entry.set("uci", played.played.uci.to_string()))
            .and_then(|()| entry.set("classification", classification(played.classification)))
            .and_then(|()| entry.set("cpLoss", played.cp_loss))
            .and_then(|()| entry.set("winPctBefore", played.win_pct_before))
            .and_then(|()| entry.set("winPctAfter", played.win_pct_after))
            .map_err(ExportError::from_lua)?;

        // The engine candidate table is absent entirely when disclosure is
        // off. A restricted script can neither read nor guess its content.
        if disclosed && !top_line.is_empty() {
            let line = lua.create_table().map_err(ExportError::from_lua)?;
            for (step_index, step) in top_line.iter().enumerate() {
                let move_entry = lua.create_table().map_err(ExportError::from_lua)?;
                move_entry
                    .set("uci", step.uci.as_str())
                    .and_then(|()| move_entry.set("san", step.san.as_str()))
                    .map_err(ExportError::from_lua)?;
                line.set(step_index + 1, move_entry)
                    .map_err(ExportError::from_lua)?;
            }
            entry.set("topLine", line).map_err(ExportError::from_lua)?;
        }
        moves.set(index + 1, entry).map_err(ExportError::from_lua)?;
    }
    input.set("moves", moves).map_err(ExportError::from_lua)?;
    freeze(&input);
    Ok(input)
}

fn result_value(source: &Source) -> String {
    source
        .tags
        .iter()
        .find(|tag| tag.name == "Result")
        .map_or_else(|| "*".into(), |tag| tag.value.clone())
}

fn classification(class: Classification) -> &'static str {
    match class {
        Classification::Livro => "book",
        Classification::Melhor => "best",
        Classification::Excelente => "excellent",
        Classification::Bom => "good",
        Classification::Imprecisao => "inaccuracy",
        Classification::Erro => "mistake",
        Classification::Blunder => "blunder",
    }
}

fn position_from_fen(fen: &str) -> Option<shakmaty::Chess> {
    fen.parse::<Fen>()
        .ok()?
        .into_position(CastlingMode::Standard)
        .ok()
}

/// Converts up to four legal UCI moves into SAN, stopping at the first illegal move.
fn top_line(
    primary: &[PackedMove],
    fallback: Option<&[PackedMove]>,
    position: Option<&shakmaty::Chess>,
) -> Vec<LineStep> {
    let Some(position) = position else {
        return Vec::new();
    };
    let ucis = if primary.is_empty() {
        fallback.unwrap_or_default()
    } else {
        primary
    };
    let mut position = (*position).clone();
    let mut line = Vec::new();
    for uci in ucis.iter().take(MAX_VARIATION_PLIES) {
        let candidate: UciMove = uci.uci();
        let Ok(move_) = candidate.to_move(&position) else {
            break;
        };
        let san = san::SanPlus::from_move(position.clone(), move_).to_string();
        position.play_unchecked(move_);
        line.push(LineStep {
            uci: uci.to_string(),
            san,
        });
    }
    line
}

/// Marks every reachable table read-only, including nested input rows.
fn freeze(table: &Table) {
    table.set_readonly(true);
    for pair in table.clone().pairs::<Value, Value>().flatten() {
        if let Value::Table(nested) = pair.1 {
            freeze(&nested);
        }
    }
}
