//! Opponent searches and training aids for games from the standard initial position.
use crate::{
    db::mode::Mode,
    review::{
        engine::{self, Cancellation, EngineFactory, EnginePort},
        types::{PackedMove, Result, ReviewError, ReviewErrorCode},
    },
};
use shakmaty::{Chess, Move, Position, fen::Fen, uci::UciMove};
use std::fmt::Write;

pub const MIN_ELO: u32 = 1320;
pub const MAX_ELO: u32 = 3190;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opponent {
    Rated(u32),
    Draw,
}

/// A training-aid input: either a position to evaluate or a game already
/// adjudicated as a draw, whose score is zero regardless of engine output.
#[derive(Clone, Debug)]
pub enum AidPosition {
    Fen(String),
    DecidedDraw,
}

fn position_command(moves: &[Move]) -> String {
    let mut command = String::with_capacity(24 + moves.len() * 6);
    command.push_str("position startpos");
    if !moves.is_empty() {
        command.push_str(" moves");
        for m in moves {
            write!(command, " {}", UciMove::from_standard(*m)).expect("writing to String");
        }
    }
    command
}

struct PlayPosition {
    board: Chess,
    count: usize,
    command: String,
}

impl PlayPosition {
    fn new(moves: &[Move]) -> Result<Self> {
        let mut board = Chess::default();
        for m in moves {
            if !board.is_legal(*m) {
                return Err(ReviewError::new(
                    ReviewErrorCode::InvalidPayload,
                    "play.input",
                    "Lista de lances inválida.",
                ));
            }
            board.play_unchecked(*m);
        }
        let count = board.legal_moves().len();
        if count == 0 {
            return Err(ReviewError::new(
                ReviewErrorCode::InvalidPayload,
                "play.input",
                "A posição não tem lances legais.",
            ));
        }
        Ok(Self {
            board,
            count,
            command: position_command(moves),
        })
    }
}

/// Plays from the standard initial position. Keep the full history so the
/// engine can recognize repetitions. The lease is released before returning.
pub async fn opponent_move(
    factory: &dyn EngineFactory,
    cancel: &Cancellation,
    opponent: Opponent,
    moves: &[Move],
) -> Result<String> {
    cancel.check()?;
    let position = PlayPosition::new(moves)?;
    let mut port = factory.acquire(cancel).await?;
    let result = match opponent {
        Opponent::Rated(rating) => {
            rated_search(port.as_mut(), cancel, rating, &position.command).await
        }
        Opponent::Draw => draw_search(port.as_mut(), cancel, &position).await,
    };
    port.shutdown().await;
    result
}

async fn read_move(
    cancel: &Cancellation,
    read: impl Future<Output = Result<String>>,
) -> Result<String> {
    tokio::select! {
        _ = cancel.cancelled() => Err(ReviewError::cancelled()),
        result = tokio::time::timeout(std::time::Duration::from_secs(15), read) => {
            result.map_err(|_| ReviewError::new(
                ReviewErrorCode::EngineTimeout,
                "play.search",
                "Stockfish excedeu o tempo de resposta.",
            ))?
        }
    }
}

fn draw_candidate(ranks: Vec<Option<(PackedMove, i32)>>) -> Option<String> {
    let mut candidates = ranks
        .into_iter()
        .map(|rank| rank.map(|(m, cp)| (m.to_string(), cp)))
        .collect::<Option<Vec<_>>>()?;
    candidates.sort_unstable();
    if candidates.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    // min_by_key keeps the first move on ties, in lexical UCI order.
    candidates
        .into_iter()
        .min_by_key(|(_, cp)| cp.unsigned_abs())
        .map(|(m, _)| m)
}

// A parked engine may still carry the previous opponent's Elo and hash.
async fn full_strength(port: &mut dyn EnginePort, cancel: &Cancellation) -> Result<()> {
    for command in [
        "setoption name Threads value 1",
        "setoption name UCI_LimitStrength value false",
        "ucinewgame",
    ] {
        engine::send(port, command, cancel).await?;
    }
    engine::ask(port, "isready", "readyok", 10_000, cancel).await?;
    Ok(())
}

async fn draw_search(
    port: &mut dyn EnginePort,
    cancel: &Cancellation,
    position: &PlayPosition,
) -> Result<String> {
    let count = position.count;
    engine::configure(port, Some(1), Some(32), count as u32, cancel).await?;
    full_strength(port, cancel).await?;
    engine::send(port, &position.command, cancel).await?;
    let read = async {
        engine::send(port, "go movetime 1500", cancel).await?;
        let mut depths = std::collections::BTreeMap::new();
        loop {
            let line = port.next().await?;
            if let Some(info) = engine::parse_info(&line)
                && let (Some(depth), Some(text)) = (info.depth, info.pv.first())
                && text.uci().to_move(&position.board).is_ok()
                && (1..=count as u32).contains(&info.multipv)
            {
                // Depth can be sparse. Rank is bounded by the legal move count.
                let ranks = depths.entry(depth).or_insert_with(|| vec![None; count]);
                ranks[info.multipv as usize - 1] = Some((*text, info.cp));
            }
            if line.starts_with("bestmove ") {
                break;
            }
        }
        depths
            .into_values()
            .rev()
            .find_map(draw_candidate)
            .ok_or_else(|| {
                ReviewError::new(
                    ReviewErrorCode::EngineProtocol,
                    "play.search",
                    "Stockfish não completou a avaliação dos candidatos.",
                )
            })
    };
    read_move(cancel, read).await
}

async fn rated_search(
    port: &mut dyn EnginePort,
    cancel: &Cancellation,
    rating: u32,
    position: &str,
) -> Result<String> {
    let options = engine::ask(port, "uci", "uciok", 10_000, cancel).await?;
    if !options
        .iter()
        .any(|line| line.starts_with("option name UCI_LimitStrength type check "))
    {
        return Err(ReviewError::new(
            ReviewErrorCode::EngineProtocol,
            "play.search",
            "Este motor não oferece limitação de força por Elo.",
        ));
    }
    let elo = options
        .iter()
        .find(|line| line.starts_with("option name UCI_Elo type spin "))
        .ok_or_else(|| {
            ReviewError::new(
                ReviewErrorCode::EngineProtocol,
                "play.search",
                "Este motor não oferece UCI_Elo.",
            )
        })?;
    let bound = |name| {
        let mut words = elo.split_whitespace();
        words.find(|word| *word == name);
        words
            .next()
            .and_then(|value| value.parse::<u32>().ok())
            .ok_or_else(|| {
                ReviewError::new(
                    ReviewErrorCode::EngineProtocol,
                    "play.search",
                    "Limite Elo inválido.",
                )
            })
    };
    let min = bound("min")?;
    let max = bound("max")?;
    if !(MIN_ELO..=MAX_ELO).contains(&rating) || !(min..=max).contains(&rating) {
        return Err(ReviewError::new(
            ReviewErrorCode::InvalidPayload,
            "play.input",
            format!(
                "Escolha um Elo entre {MIN_ELO} e {MAX_ELO}, dentro dos limites do motor ({min}–{max})."
            ),
        ));
    }
    for command in [
        "setoption name Threads value 1",
        "setoption name Hash value 32",
        "setoption name MultiPV value 1",
        "setoption name UCI_LimitStrength value true",
        &format!("setoption name UCI_Elo value {rating}"),
        "ucinewgame",
    ] {
        engine::send(port, command, cancel).await?;
    }
    engine::ask(port, "isready", "readyok", 10_000, cancel).await?;
    engine::send(port, position, cancel).await?;
    let read = async {
        engine::send(port, "go movetime 1000", cancel).await?;
        loop {
            let line = port.next().await?;
            if let Some(best) = line.strip_prefix("bestmove ") {
                return best
                    .split_whitespace()
                    .next()
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        ReviewError::new(
                            ReviewErrorCode::EngineProtocol,
                            "play.search",
                            "Stockfish não retornou um lance.",
                        )
                    });
            }
        }
    };
    read_move(cancel, read).await
}

fn aid_board(fen: &str) -> Result<Chess> {
    let invalid = || {
        ReviewError::new(
            ReviewErrorCode::InvalidPayload,
            "play.input",
            "FEN inválida.",
        )
    };
    if fen.trim() != fen || fen.chars().any(char::is_control) {
        return Err(invalid());
    }
    fen.parse::<Fen>()
        .map_err(|_| invalid())?
        .into_position(shakmaty::CastlingMode::Standard)
        .map_err(|_| {
            ReviewError::new(
                ReviewErrorCode::InvalidPayload,
                "play.input",
                "Posição inválida.",
            )
        })
}

/// Evaluates optional training aids at full strength, independently of opponent rating.
pub async fn evaluate_aids(
    factory: &dyn EngineFactory,
    cancel: &Cancellation,
    positions: Vec<(usize, AidPosition)>,
) -> Result<Vec<(usize, i32)>> {
    cancel.check()?;
    // Validate the entire batch before reserving a process. Keep the original
    // indices because plies may be sparse, repeated or out of order.
    let mut scores = Vec::with_capacity(positions.len());
    let mut pending = Vec::new();
    for (ply, position) in positions {
        cancel.check()?;
        let cp = match position {
            AidPosition::DecidedDraw => 0,
            AidPosition::Fen(fen) => {
                let board = aid_board(&fen)?;
                if board.is_checkmate() {
                    if board.turn().is_white() {
                        -100_000
                    } else {
                        100_000
                    }
                } else {
                    if !board.is_stalemate() && !board.is_insufficient_material() {
                        pending.push((scores.len(), fen, board.turn()));
                    }
                    0
                }
            }
        };
        scores.push((ply, cp));
    }
    if pending.is_empty() {
        return Ok(scores);
    }
    let mut port = factory.acquire(cancel).await?;
    let result = async {
        engine::configure(port.as_mut(), Some(1), Some(32), 1, cancel).await?;
        full_strength(port.as_mut(), cancel).await?;
        for (index, fen, turn) in pending {
            let cp = engine::evaluate(port.as_mut(), &fen, Mode::Time, 250, 10_000, cancel)
                .await?
                .cp;
            scores[index].1 = if turn.is_white() {
                cp
            } else {
                cp.saturating_neg()
            };
        }
        Ok(scores)
    }
    .await;
    port.shutdown().await;
    result
}
#[cfg(test)]
mod tests;
