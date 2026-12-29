//! Typed, bounded conversion of the Luau result into Rust annotations.
//!
//! Scripts only propose data. Every field is validated here, and variation
//! moves are re-derived as SAN from UCI against the real position by the PGN
//! serializer, so a script can never inject an illegal move or arbitrary text.

use crate::export::ExportError;
use mlua::{Table, Value};

/// Maximum half-moves accepted in one script variation.
pub(crate) const MAX_VARIATION_PLIES: usize = 4;
/// Maximum number of annotated plies accepted from one script.
pub(crate) const MAX_ANNOTATIONS: usize = 96;
/// Maximum characters in one script-provided comment.
pub(crate) const MAX_COMMENT_CHARS: usize = 240;

/// Standard PGN annotation glyphs accepted from scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nag {
    Good,
    Excellent,
    Blunder,
    Mistake,
    Interesting,
    Dubious,
}

impl Nag {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "!" | "good" => Some(Self::Good),
            "!!" | "excellent" => Some(Self::Excellent),
            "??" | "blunder" => Some(Self::Blunder),
            "?" | "mistake" => Some(Self::Mistake),
            "!?" | "interesting" => Some(Self::Interesting),
            "?!" | "dubious" => Some(Self::Dubious),
            _ => None,
        }
    }

    /// Canonical glyph shown by previews.
    #[must_use]
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Good => "!",
            Self::Excellent => "!!",
            Self::Blunder => "??",
            Self::Mistake => "?",
            Self::Interesting => "!?",
            Self::Dubious => "?!",
        }
    }

    /// Canonical numeric NAG token written to the PGN movetext.
    pub(crate) fn as_pgn(self) -> &'static str {
        match self {
            Self::Good => "$1",
            Self::Mistake => "$2",
            Self::Excellent => "$3",
            Self::Blunder => "$4",
            Self::Interesting => "$5",
            Self::Dubious => "$6",
        }
    }
}

/// One validated annotation attached to a mainline half-move.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Annotation {
    /// One-based half-move index in the reviewed mainline.
    pub(crate) ply: usize,
    pub(crate) nag: Option<Nag>,
    pub(crate) comment_before: Option<String>,
    pub(crate) comment_after: Option<String>,
    /// Alternative half-moves in UCI notation; SAN is regenerated in Rust.
    pub(crate) variation: Vec<String>,
}

/// Reads `annotations` from a returned Luau table and validates every entry.
pub(crate) fn parse(returned: Value, move_count: usize) -> Result<Vec<Annotation>, ExportError> {
    let Value::Table(result) = returned else {
        return Err(ExportError::Validation(
            "o script deve retornar uma tabela".into(),
        ));
    };
    let Value::Table(entries) = result
        .get::<Value>("annotations")
        .map_err(ExportError::from_lua)?
    else {
        return Err(ExportError::Validation(
            "o campo 'annotations' deve ser uma lista".into(),
        ));
    };
    if entries.raw_len() > MAX_ANNOTATIONS {
        return Err(ExportError::Limit(format!(
            "o script produziu mais de {MAX_ANNOTATIONS} anotações"
        )));
    }
    let mut seen = Vec::new();
    let mut annotations = Vec::new();
    for (index, value) in entries.sequence_values::<Value>().enumerate() {
        let value = value.map_err(ExportError::from_lua)?;
        let annotation = parse_entry(value, move_count, index)?;
        if seen.contains(&annotation.ply) {
            return Err(ExportError::Validation(format!(
                "lance {} anotado mais de uma vez",
                annotation.ply
            )));
        }
        seen.push(annotation.ply);
        annotations.push(annotation);
    }
    check_sequence(&entries, annotations.len())?;
    Ok(annotations)
}

// Luau's length operator can return any boundary of a sparse table.
// Sequence iteration stops at the first hole, so reject leftover keys.
fn check_sequence(table: &Table, length: usize) -> Result<(), ExportError> {
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair.map_err(ExportError::from_lua)?;
        if !matches!(key, Value::Integer(i) if i > 0 && i as usize <= length) {
            return Err(ExportError::Validation(
                "esperada uma lista contínua a partir do índice 1".into(),
            ));
        }
    }
    Ok(())
}

fn parse_entry(value: Value, move_count: usize, index: usize) -> Result<Annotation, ExportError> {
    let where_ = format!("anotação {}", index + 1);
    let Value::Table(table) = value else {
        return Err(ExportError::Validation(format!(
            "{where_}: esperada uma tabela"
        )));
    };
    let ply = match table.get::<Value>("ply").map_err(ExportError::from_lua)? {
        Value::Integer(value) => usize::try_from(value).ok(),
        Value::Number(value) if value.fract() == 0.0 && value >= 0.0 => Some(value as usize),
        _ => None,
    }
    .filter(|ply| *ply >= 1 && *ply <= move_count)
    .ok_or_else(|| {
        ExportError::Validation(format!("{where_}: 'ply' deve estar entre 1 e {move_count}"))
    })?;

    let nag = match table.get::<Value>("nag").map_err(ExportError::from_lua)? {
        Value::Nil => None,
        Value::String(text) => match Nag::parse(&text.to_string_lossy()) {
            Some(nag) => Some(nag),
            None => {
                return Err(ExportError::Validation(format!(
                    "{where_}: NAG desconhecido"
                )));
            }
        },
        _ => {
            return Err(ExportError::Validation(format!(
                "{where_}: 'nag' deve ser texto"
            )));
        }
    };

    let variation = parse_variation(&table, &where_)?;
    Ok(Annotation {
        ply,
        nag,
        comment_before: parse_comment(&table, "commentBefore", &where_)?,
        comment_after: parse_comment(&table, "commentAfter", &where_)?,
        variation,
    })
}

fn parse_comment(table: &Table, key: &str, where_: &str) -> Result<Option<String>, ExportError> {
    let value = table.get::<Value>(key).map_err(ExportError::from_lua)?;
    let Value::String(text) = value else {
        if matches!(value, Value::Nil) {
            return Ok(None);
        }
        return Err(ExportError::Validation(format!(
            "{where_}: '{key}' deve ser texto"
        )));
    };
    let text = text.to_string_lossy();
    // PGN comments end at the first `}`; control characters would corrupt the
    // movetext, so strip both before checking the bounded length.
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if matches!(c, '{' | '}') { ' ' } else { c })
        .collect();
    let clean = clean.trim().to_owned();
    if clean.is_empty() {
        return Ok(None);
    }
    if clean.chars().count() > MAX_COMMENT_CHARS {
        return Err(ExportError::Limit(format!(
            "{where_}: comentário acima de {MAX_COMMENT_CHARS} caracteres"
        )));
    }
    Ok(Some(clean))
}

fn parse_variation(table: &Table, where_: &str) -> Result<Vec<String>, ExportError> {
    let value = table
        .get::<Value>("variation")
        .map_err(ExportError::from_lua)?;
    let Value::Table(moves) = value else {
        if matches!(value, Value::Nil) {
            return Ok(Vec::new());
        }
        return Err(ExportError::Validation(format!(
            "{where_}: 'variation' deve ser uma lista de lances UCI"
        )));
    };
    if moves.raw_len() > MAX_VARIATION_PLIES {
        return Err(ExportError::Limit(format!(
            "{where_}: variação acima de {MAX_VARIATION_PLIES} meios-lances"
        )));
    }
    let mut variation = Vec::new();
    for move_value in moves.sequence_values::<Value>() {
        let Value::String(text) = move_value.map_err(ExportError::from_lua)? else {
            return Err(ExportError::Validation(format!(
                "{where_}: lance da variação deve ser texto UCI"
            )));
        };
        let uci = text.to_string_lossy();
        if uci.is_empty() || uci.len() > 8 {
            return Err(ExportError::Validation(format!(
                "{where_}: lance UCI inválido"
            )));
        }
        variation.push(uci);
    }
    check_sequence(&moves, variation.len())?;
    Ok(variation)
}
