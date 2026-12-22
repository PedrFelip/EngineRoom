//! Turns a finished review into a new annotated PGN and writes it atomically.
//!
//! The [`ExportPolicy`] decides the annotations: the standard policy marks
//! mistakes and blunders in Rust, and the [`luau`] policies (Coach,
//! Worksheet or a user script) decide them in a sandboxed Luau VM.
//!
//! Generation and persistence belong to the backend; hosts only pick the
//! destination (for example, with a native save dialog) and submit
//! [`Command::ExportPgn`](crate::runtime::Command::ExportPgn).

use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::{self, Write as _},
    ops::ControlFlow,
    path::Path,
};

pub mod luau;

use crate::review::{
    core,
    types::{Classification, FocusSide, PlayedMove, PositionAnalysis, ReviewResult},
};
use pgn_reader::{RawTag, Reader, Visitor};
use shakmaty::{Chess, Position, san::SanPlus};

struct Tags;

impl Visitor for Tags {
    type Tags = BTreeMap<String, String>;
    type Movetext = ();
    type Output = Self::Tags;

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        ControlFlow::Continue(BTreeMap::new())
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        tags.insert(
            String::from_utf8_lossy(name).into_owned(),
            value.decode_utf8_lossy().into_owned(),
        );
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, ()> {
        ControlFlow::Break(tags)
    }

    fn end_game(&mut self, (): ()) -> Self::Output {
        BTreeMap::new()
    }
}

/// Structured failure of a PGN export, kept typed until presentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The source PGN could not be parsed.
    InvalidPgn(String),
    /// The review does not belong to the exported game.
    ReviewMismatch,
    /// Writing the destination failed.
    Io {
        kind: io::ErrorKind,
        message: String,
    },
    /// A Luau policy or its output exceeded a configured bound.
    Limit(String),
    /// A Luau policy failed to compile, run, or returned an unsupported shape.
    Script(String),
    /// A Luau policy returned annotations that are not legal for the game.
    Validation(String),
}

impl ExportError {
    /// Maps an mlua error to a stable, actionable failure.
    pub(crate) fn from_lua(error: mlua::Error) -> Self {
        match error {
            mlua::Error::MemoryError(_) => {
                Self::Limit("o script excedeu o limite de memória".into())
            }
            other => Self::Script(other.to_string()),
        }
    }
}

/// Which annotations an export (or preview) writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Annotations {
    /// Rust-coded marks for mistakes and blunders with the engine's
    /// alternative.
    #[default]
    Standard,
    /// A sandboxed Luau policy decides every annotation.
    Luau(LuauPolicy),
}

/// A Luau annotation policy. Engine-line disclosure is part of the policy,
/// so a host can never hand Worksheet the engine's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LuauPolicy {
    /// Bundled: flags blunders and shows the engine's best line.
    Coach,
    /// Bundled: asks for the best move before each challenged move and never
    /// receives engine lines.
    Worksheet,
    /// A user-provided script; engine lines only when `engine_lines` is set.
    Custom { source: String, engine_lines: bool },
}

/// Everything that shapes an annotated export besides the game itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportPolicy {
    pub annotations: Annotations,
    /// Player the user is learning from, exposed to Luau policies.
    pub focus_side: FocusSide,
}

/// Generates the annotated PGN of `source` under `policy`.
///
/// # Errors
/// Same as [`annotated_pgn`], plus the Luau failures of [`luau::produce`].
pub fn render(
    source: &str,
    review: &ReviewResult,
    policy: &ExportPolicy,
) -> Result<String, ExportError> {
    match &policy.annotations {
        Annotations::Standard => annotated_pgn(source, review),
        Annotations::Luau(luau) => {
            luau::produce(source, review, policy.focus_side, luau).map(|annotated| annotated.pgn)
        }
    }
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPgn(message) => write!(f, "PGN inválido: {message}"),
            Self::ReviewMismatch => f.write_str("A análise não corresponde à partida."),
            Self::Io { message, .. } => f.write_str(message),
            Self::Limit(detail) => write!(f, "Limite excedido: {detail}"),
            Self::Script(detail) => write!(f, "Script Luau: {detail}"),
            Self::Validation(detail) => write!(f, "Anotações inválidas: {detail}"),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<io::Error> for ExportError {
    fn from(error: io::Error) -> Self {
        Self::Io {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

/// Parses `source` and checks that `review` belongs to its mainline.
pub(crate) fn check_review(source: &str, review: &ReviewResult) -> Result<core::Game, ExportError> {
    let game = core::extract(source).map_err(|error| ExportError::InvalidPgn(error.to_string()))?;
    if review.moves.len() != game.moves.len()
        || review
            .moves
            .iter()
            .zip(&game.moves)
            .any(|(reviewed, played)| {
                reviewed.played.ply != played.ply
                    || reviewed.played.uci != played.uci
                    || reviewed.played.fen_before != played.fen_before
            })
    {
        return Err(ExportError::ReviewMismatch);
    }
    Ok(game)
}

/// Generates the annotated PGN of `source` from its finished `review`.
///
/// # Errors
/// [`ExportError::InvalidPgn`] when `source` cannot be parsed and
/// [`ExportError::ReviewMismatch`] when the review is for another game.
pub fn annotated_pgn(source: &str, review: &ReviewResult) -> Result<String, ExportError> {
    let game = check_review(source, review)?;

    let positions: BTreeMap<_, _> = review.positions.iter().map(|p| (p.ply, p)).collect();
    let mut tags = Reader::new(source.as_bytes())
        .read_game(&mut Tags)
        .map_err(|error| ExportError::InvalidPgn(error.to_string()))?
        .unwrap_or_default();
    let result = match game.meta.result.as_str() {
        "1-0" | "0-1" | "1/2-1/2" => game.meta.result.as_str(),
        _ => "*",
    };
    tags.insert("Result".into(), result.into());
    if tags.contains_key("FEN") {
        tags.insert("SetUp".into(), "1".into());
    }
    let mut pgn = String::new();
    for name in ["Event", "Site", "Date", "Round", "White", "Black", "Result"] {
        let value = tags.remove(name).unwrap_or_else(|| "?".into());
        write_tag(&mut pgn, name, &value);
    }
    for (name, value) in tags {
        write_tag(&mut pgn, &name, &value);
    }
    pgn.push('\n');
    for ((played, before), reviewed) in game.moves.iter().zip(&game.positions).zip(&review.moves) {
        pgn.push_str(&move_number(before));
        pgn.push_str(&played.san);
        if let Some((nag, comment)) = annotation(reviewed.classification) {
            write!(pgn, " ${nag} {{{comment}}}").expect("writing to String is infallible");
            if let Some(variation) = positions
                .get(&(played.ply - 1))
                .and_then(|candidate| alternative(played, before, candidate))
            {
                write!(pgn, " ({variation})").expect("writing to String is infallible");
            }
        }
        pgn.push('\n');
    }
    pgn.push_str(result);
    pgn.push('\n');
    Ok(pgn)
}

/// Writes `pgn` to `path` through a temporary file in the same directory,
/// so a failed or interrupted export never leaves a partial file behind.
///
/// # Errors
/// [`ExportError::Io`] when the temporary file cannot be written or moved.
pub fn save_pgn(path: &Path, pgn: &str) -> Result<(), ExportError> {
    save_pgn_unless(path, pgn, || false).map(|_| ())
}

/// Like [`save_pgn`], but checks `cancelled` after the temporary file is
/// written and synced, right before it replaces `path`. Returns `false`
/// when cancelled: the temporary file is removed and `path` is untouched.
///
/// # Errors
/// [`ExportError::Io`] when the temporary file cannot be written or moved.
pub fn save_pgn_unless(
    path: &Path,
    pgn: &str,
    cancelled: impl FnOnce() -> bool,
) -> Result<bool, ExportError> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(pgn.as_bytes())?;
    file.as_file().sync_all()?;
    if cancelled() {
        return Ok(false);
    }
    file.persist(path)
        .map_err(|error| ExportError::from(error.error))?;
    Ok(true)
}

fn annotation(classification: Classification) -> Option<(u8, &'static str)> {
    match classification {
        Classification::Erro => Some((2, "Erro.")),
        Classification::Blunder => Some((4, "Erro grave.")),
        _ => None,
    }
}

fn alternative(
    played: &PlayedMove,
    before: &Chess,
    candidate: &PositionAnalysis,
) -> Option<String> {
    if candidate.fen != played.fen_before {
        return None;
    }
    let played_move = played.uci.uci().to_move(before).ok()?;
    let mut position = before.clone();
    let mut variation = String::new();
    for (index, uci) in candidate.pv.iter().take(4).enumerate() {
        let m = uci.uci().to_move(&position).ok()?;
        if index == 0 && m == played_move {
            return None;
        }
        if index != 0 {
            variation.push(' ');
        }
        variation.push_str(&move_number(&position));
        variation.push_str(&SanPlus::from_move_and_play_unchecked(&mut position, m).to_string());
    }
    (!variation.is_empty()).then_some(variation)
}

fn move_number(position: &impl Position) -> String {
    let dots = if position.turn().is_white() {
        "."
    } else {
        "..."
    };
    format!("{}{dots} ", position.fullmoves())
}

fn write_tag(pgn: &mut String, name: &str, value: &str) {
    let value = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ");
    writeln!(pgn, "[{name} \"{value}\"]").expect("writing to String is infallible");
}

#[cfg(test)]
mod tests {
    use crate::review::types::RawPosition;

    use super::*;

    #[test]
    fn exports_black_to_move_from_fen_with_a_legal_alternative() {
        let source = concat!(
            "[Event \"Training\"]\n[WhiteElo \"1800\"]\n[SetUp \"1\"]\n",
            "[FEN \"rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 7\"]\n\n",
            "7... d5 8. exd5 *"
        );
        let game = core::extract(source).unwrap();
        let positions: Vec<_> = game
            .fens
            .iter()
            .enumerate()
            .map(|(index, fen)| RawPosition {
                fen: fen.clone(),
                depth: 12,
                cp: 0,
                pv: if index == 0 {
                    vec!["e7e5".parse().unwrap(), "g1f3".parse().unwrap()]
                } else {
                    Vec::new()
                },
                lines: Vec::new(),
            })
            .collect();
        let mut review = core::build(&game, &positions).unwrap();
        review.moves[0].classification = Classification::Blunder;
        review.moves[1].classification = Classification::Bom;

        let exported = annotated_pgn(source, &review).unwrap();
        assert!(exported.contains("[WhiteElo \"1800\"]"));
        assert!(exported.contains("7... d5 $4 {Erro grave.} (7... e5 8. Nf3)"));
        assert_eq!(core::extract(&exported).unwrap().fens, game.fens);
        assert_eq!(
            annotated_pgn("1. d4 d5 *", &review),
            Err(ExportError::ReviewMismatch)
        );

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("review.pgn");
        std::fs::write(&path, "old export").unwrap();
        save_pgn(&path, &exported).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), exported);

        assert_eq!(save_pgn_unless(&path, "*\n", || true), Ok(false));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), exported);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn save_failure_is_structured_and_leaves_no_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing").join("review.pgn");
        let Err(ExportError::Io { kind, .. }) = save_pgn(&path, "*\n") else {
            panic!("expected an I/O error");
        };
        assert_eq!(kind, io::ErrorKind::NotFound);
        assert!(!path.exists());
    }
}
