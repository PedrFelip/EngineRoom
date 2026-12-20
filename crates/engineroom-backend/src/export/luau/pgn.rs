//! Legal, canonical PGN serialization with script-provided annotations.
//!
//! Tags (including `FEN`, `SetUp` and `Result`) are copied from the original
//! game. SAN for the mainline and for variations is always regenerated in
//! Rust from UCI against the real position, so script output cannot inject an
//! illegal move.

use super::annotations::Annotation;
use crate::export::ExportError;
use crate::review::types::ReviewResult;
use shakmaty::{CastlingMode, Chess, Color, Position, fen::Fen, san, uci::UciMove};
use std::collections::HashMap;

/// A single preserved PGN tag pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tag {
    pub(crate) name: String,
    pub(crate) value: String,
}

/// The tag block of the reviewed game.
#[derive(Debug, Clone)]
pub(crate) struct Source {
    pub(crate) tags: Vec<Tag>,
}

/// Reads the leading tag pairs of an imported PGN in order with one canonical result.
pub(crate) fn parse_source(pgn: &str, result: &str) -> Source {
    let mut tags = Vec::new();
    let mut result_index = None;
    for line in pgn.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with('[') {
            break;
        }
        let Some(end) = line.rfind(']') else {
            continue;
        };
        let body = &line[1..end];
        let Some(space) = body.find(char::is_whitespace) else {
            continue;
        };
        let name = &body[..space];
        let rest = body[space..].trim();
        let value = rest
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .map_or_else(|| rest.to_owned(), unescape);
        if name == "Result" {
            result_index.get_or_insert(tags.len());
            continue;
        }
        if !name.is_empty() {
            tags.push(Tag {
                name: name.to_owned(),
                value,
            });
        }
    }
    tags.insert(
        result_index.unwrap_or(tags.len()),
        Tag {
            name: "Result".into(),
            value: match result {
                "1-0" | "0-1" | "1/2-1/2" => result,
                _ => "*",
            }
            .into(),
        },
    );
    Source { tags }
}

fn unescape(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => result.push('\\'),
                Some('"') => result.push('"'),
                Some(other) => {
                    result.push('\\');
                    result.push(other);
                }
                None => result.push('\\'),
            }
        } else {
            result.push(c);
        }
    }
    result
}

fn escape(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => result.push_str("\\\\"),
            '"' => result.push_str("\\\""),
            '\n' | '\r' => result.push(' '),
            _ => result.push(c),
        }
    }
    result
}

/// Serializes the reviewed mainline with validated annotations applied.
pub(crate) fn serialize(
    source: &Source,
    result: &ReviewResult,
    annotations: &[Annotation],
) -> Result<String, ExportError> {
    if result.moves.len() + 1 != result.positions.len() {
        return Err(ExportError::Validation(
            "a revisão não contém avaliações completas".into(),
        ));
    }
    let positions = replay(source, result)?;
    let by_ply: HashMap<usize, &Annotation> = annotations
        .iter()
        .map(|annotation| (annotation.ply, annotation))
        .collect();

    let mut writer = Writer::default();
    for (index, played) in result.moves.iter().enumerate() {
        let ply = index + 1;
        let annotation = by_ply.get(&ply).copied();
        let before = &positions[index];
        if let Some(comment) = annotation.and_then(|a| a.comment_before.as_deref()) {
            writer.comment(comment);
        }
        let prefix = move_prefix(before, index == 0);
        if !prefix.is_empty() {
            writer.token(&prefix);
        }
        writer.token(&played.played.san);
        if let Some(annotation) = annotation {
            if let Some(nag) = annotation.nag {
                writer.token(nag.as_pgn());
            }
            if let Some(comment) = annotation.comment_after.as_deref() {
                writer.comment(comment);
            }
            write_variation(&mut writer, before, &annotation.variation);
        }
    }
    writer.token(&result_value(source));

    let mut pgn = String::new();
    for tag in &source.tags {
        pgn.push_str(&format!("[{} \"{}\"]\n", tag.name, escape(&tag.value)));
    }
    pgn.push('\n');
    pgn.push_str(&writer.finish());
    Ok(pgn)
}

/// Replays the reviewed mainline from the PGN's start position (including a
/// `FEN` tag) with shakmaty's legality rules. Shared by serialization and the
/// preview DTO so both derive SAN and boards from the identical position list.
pub(crate) fn replay(source: &Source, result: &ReviewResult) -> Result<Vec<Chess>, ExportError> {
    let start = match source.tags.iter().find(|tag| tag.name == "FEN") {
        Some(tag) => tag
            .value
            .parse::<Fen>()
            .ok()
            .and_then(|fen| fen.into_position(CastlingMode::Standard).ok())
            .ok_or_else(|| ExportError::Validation("tag FEN inválido".into()))?,
        None => Chess::default(),
    };
    let mut positions = Vec::with_capacity(result.moves.len() + 1);
    positions.push(start);
    for played in &result.moves {
        let move_ = played
            .played
            .san
            .parse::<san::San>()
            .ok()
            .and_then(|san| {
                san.to_move(positions.last().expect("start position exists"))
                    .ok()
            })
            .ok_or_else(|| {
                ExportError::Validation(format!(
                    "lance inválido no lance {}: {}",
                    played.played.ply, played.played.san
                ))
            })?;
        let mut next = positions.last().expect("start position exists").clone();
        next.play_unchecked(move_);
        positions.push(next);
    }
    Ok(positions)
}

fn result_value(source: &Source) -> String {
    source
        .tags
        .iter()
        .find(|tag| tag.name == "Result")
        .map_or_else(|| "*".into(), |tag| tag.value.clone())
}

fn move_prefix(position: &Chess, first: bool) -> String {
    let number = position.fullmoves().get();
    if position.turn() == Color::White {
        format!("{number}.")
    } else if first {
        format!("{number}...")
    } else {
        String::new()
    }
}

/// Writes the legal prefix of a script-provided variation.
///
/// An unparseable or illegal UCI move ends the line, mirroring the documented
/// contract. A line with no legal moves is omitted rather than emitted as an
/// empty RAV.
fn write_variation(writer: &mut Writer, before: &Chess, ucis: &[String]) {
    let mut position = before.clone();
    let mut legal = Vec::new();
    for uci in ucis {
        let Ok(parsed) = uci.parse::<UciMove>() else {
            break;
        };
        let Ok(move_) = parsed.to_move(&position) else {
            break;
        };
        let san = san::SanPlus::from_move(position.clone(), move_).to_string();
        let prefix = move_prefix(&position, legal.is_empty());
        legal.push((prefix, san));
        position.play_unchecked(move_);
    }
    if legal.is_empty() {
        return;
    }
    writer.glue(" (");
    for (index, (prefix, san)) in legal.iter().enumerate() {
        if !prefix.is_empty() {
            if index == 0 {
                writer.glue(prefix);
            } else {
                writer.token(prefix);
            }
        }
        writer.token(san);
    }
    writer.glue(")");
}

/// Word-wrapped movetext builder; wrapping never splits a token.
#[derive(Debug, Default)]
struct Writer {
    line: String,
    output: String,
    keep_together: u8,
}

impl Writer {
    fn token(&mut self, text: &str) {
        // A prompt/comment stays on the same line as the move it precedes.
        if self.keep_together == 0 && !self.line.is_empty() && self.line.len() + 1 + text.len() > 79
        {
            self.break_line();
        }
        if !self.line.is_empty() {
            self.line.push(' ');
        }
        self.line.push_str(text);
        self.keep_together = self.keep_together.saturating_sub(1);
    }

    /// Appends punctuation directly after the previous token.
    fn glue(&mut self, text: &str) {
        self.line.push_str(text);
    }

    fn comment(&mut self, text: &str) {
        self.token(&format!("{{{text}}}"));
        self.keep_together = 2;
    }

    fn break_line(&mut self) {
        if !self.line.is_empty() {
            self.output.push_str(&self.line);
            self.output.push('\n');
            self.line.clear();
        }
    }

    fn finish(mut self) -> String {
        self.break_line();
        self.output
    }
}
