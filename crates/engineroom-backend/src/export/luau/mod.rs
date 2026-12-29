//! Annotated PGN export driven by sandboxed Luau policies.
//!
//! [`produce`] is the single entry point shared by the export queue and the
//! annotation preview: it runs one policy in a non-I/O Luau sandbox,
//! validates the returned annotations, regenerates canonical SAN from the
//! reviewed mainline and serializes the legal PGN. Export writes that string;
//! the preview returns the same validated data without touching a file.
//! The API offered to scripts is documented in `API.md` next to this module.

mod annotations;
mod input;
mod pgn;
mod runner;
#[cfg(test)]
mod tests;

pub use annotations::Nag;
pub use runner::{COACH, MAX_SCRIPT_BYTES, WORKSHEET};

use super::{ExportError, LuauPolicy};
use crate::review::types::{FocusSide, ReviewResult};
use annotations::Annotation;
use shakmaty::{Chess, san, uci::UciMove};
use std::collections::HashMap;

/// Maximum size of the final canonical PGN, enforced once here so preview
/// and export apply the exact same limit.
pub const MAX_PGN_BYTES: usize = 2 * 1024 * 1024;

/// One validated, render-ready half-move. SAN and positions come from the
/// same replay that serializes the exported PGN, so a preview and the file
/// cannot disagree about what a policy produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlyPreview {
    pub ply: usize,
    /// Canonical SAN of the played move, identical to the exported movetext.
    pub played_san: String,
    /// Position before the played move (the worksheet question position).
    pub before: Chess,
    pub after: Chess,
    pub nag: Option<Nag>,
    pub comment_before: Option<String>,
    pub comment_after: Option<String>,
    /// Legal alternative half-moves rooted at `before`, with canonical SAN
    /// regenerated from the validated UCI moves.
    pub variation: Vec<VariationStep>,
}

impl PlyPreview {
    /// Whether the policy attached anything worth showing to this ply.
    #[must_use]
    pub fn has_annotation(&self) -> bool {
        self.nag.is_some()
            || self.comment_before.is_some()
            || self.comment_after.is_some()
            || !self.variation.is_empty()
    }
}

/// One step of a validated script variation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariationStep {
    pub san: String,
    pub before: Chess,
}

/// The single validated result produced for both preview and export.
#[derive(Debug, Clone)]
pub struct Annotated {
    /// Canonical PGN that export writes; a preview never writes it.
    pub pgn: String,
    /// Display rows derived from the same annotations and replay as `pgn`.
    pub plies: Vec<PlyPreview>,
}

/// Reads a user policy from `path`: a non-empty `.luau` text file of at
/// most [`MAX_SCRIPT_BYTES`].
///
/// # Errors
/// [`ExportError::Validation`] for another extension or an empty file,
/// [`ExportError::Limit`] for an oversized file and [`ExportError::Io`] when
/// it cannot be read.
pub fn read_script(path: &std::path::Path) -> Result<String, ExportError> {
    use std::io::Read as _;
    if path
        .extension()
        .is_none_or(|ext| !ext.eq_ignore_ascii_case("luau"))
    {
        return Err(ExportError::Validation(
            "escolha um arquivo com extensão .luau".into(),
        ));
    }
    let limit = MAX_SCRIPT_BYTES as u64;
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > limit {
        return Err(ExportError::Limit(format!(
            "o script deve ter no máximo {limit} bytes"
        )));
    }
    let mut source = String::new();
    file.take(limit + 1).read_to_string(&mut source)?;
    if source.len() as u64 > limit {
        return Err(ExportError::Limit(format!(
            "o script deve ter no máximo {limit} bytes"
        )));
    }
    if source.trim().is_empty() {
        return Err(ExportError::Validation("o script .luau está vazio".into()));
    }
    Ok(source)
}

/// Script source and engine-line disclosure for one policy. Disclosure is
/// decided here, not by the host: Worksheet never receives engine lines.
fn script_of(policy: &LuauPolicy) -> (&str, bool, &'static str) {
    match policy {
        LuauPolicy::Coach => (COACH, true, "coach"),
        LuauPolicy::Worksheet => (WORKSHEET, false, "worksheet"),
        LuauPolicy::Custom {
            source,
            engine_lines,
        } => (source.as_str(), *engine_lines, "script"),
    }
}

/// Runs one Luau policy once and returns everything preview and export use.
///
/// # Errors
/// [`ExportError::InvalidPgn`] or [`ExportError::ReviewMismatch`] when the
/// review does not belong to `source`, and `Limit`/`Script`/`Validation`
/// failures from the sandboxed policy.
pub fn produce(
    source: &str,
    review: &ReviewResult,
    focus_side: FocusSide,
    luau: &LuauPolicy,
) -> Result<Annotated, ExportError> {
    let game = super::check_review(source, review)?;
    let tags = pgn::parse_source(source, &game.meta.result);
    let (script, disclose_engine_lines, label) = script_of(luau);
    let options = input::InputOptions {
        disclose_engine_lines,
        focus_side,
    };
    let annotations = runner::run(script, label, review.moves.len(), |lua| {
        input::build(lua, &tags, review, options)
    })?;
    let plies = build_plies(&tags, review, &annotations)?;
    let pgn = pgn::serialize(&tags, review, &annotations)?;
    if pgn.len() > MAX_PGN_BYTES {
        return Err(ExportError::Limit("PGN final acima de 2 MB".into()));
    }
    Ok(Annotated { pgn, plies })
}

fn build_plies(
    source: &pgn::Source,
    result: &ReviewResult,
    annotations: &[Annotation],
) -> Result<Vec<PlyPreview>, ExportError> {
    let positions = pgn::replay(source, result)?;
    let by_ply: HashMap<usize, &Annotation> = annotations
        .iter()
        .map(|annotation| (annotation.ply, annotation))
        .collect();
    let mut plies = Vec::with_capacity(result.moves.len());
    for (index, played) in result.moves.iter().enumerate() {
        let ply = index + 1;
        let before = &positions[index];
        let annotation = by_ply.get(&ply).copied();
        plies.push(PlyPreview {
            ply,
            played_san: played.played.san.clone(),
            before: before.clone(),
            after: positions[index + 1].clone(),
            nag: annotation.and_then(|entry| entry.nag),
            comment_before: annotation.and_then(|entry| entry.comment_before.clone()),
            comment_after: annotation.and_then(|entry| entry.comment_after.clone()),
            variation: build_variation(
                before,
                annotation.map_or(&[][..], |entry| entry.variation.as_slice()),
            ),
        });
    }
    Ok(plies)
}

/// Regenerates legal SAN for a validated variation, stopping at the first
/// illegal UCI move exactly like the PGN serializer.
fn build_variation(before: &Chess, ucis: &[String]) -> Vec<VariationStep> {
    use shakmaty::Position as _;
    let mut position = before.clone();
    let mut steps = Vec::new();
    for uci in ucis {
        let Ok(parsed) = uci.parse::<UciMove>() else {
            break;
        };
        let Ok(move_) = parsed.to_move(&position) else {
            break;
        };
        let san = san::SanPlus::from_move(position.clone(), move_).to_string();
        let before = position.clone();
        position.play_unchecked(move_);
        steps.push(VariationStep { san, before });
    }
    steps
}
