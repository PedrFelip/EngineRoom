//! Deterministic inputs for headless scenes and tests, using production review records.
use crate::review_data::{Candidate, Classification as DisplayClassification};
use crate::{game, review_data, state::State};
use engineroom_backend::review::{
    core,
    types::{Classification, RawLine, RawPosition, ReviewResult},
};
use shakmaty::{CastlingMode, Chess, Move, Position, san::SanPlus};

#[cfg(test)]
pub fn result() -> ReviewResult {
    result_for(game::DEMO_PGN)
}

/// Production review record for any legal PGN, with the fixture's deterministic scores.
pub fn result_for(pgn: &str) -> ReviewResult {
    let game = core::extract(pgn).expect("fixture PGN is legal");
    let raw = game
        .positions
        .iter()
        .enumerate()
        .map(|(ply, board)| {
            let lines = candidates(board, ply)
                .into_iter()
                .enumerate()
                .map(|(i, c)| RawLine {
                    unstable: false,
                    multipv: i as u32 + 1,
                    cp: c.cp,
                    pv: c
                        .moves
                        .iter()
                        .map(|m| engineroom_backend::review::types::PackedMove::played(*m, false))
                        .collect(),
                    san: Some(c.san.join(" ")),
                    depth: Some(c.depth as u32),
                })
                .collect::<Vec<_>>();
            RawPosition {
                fen: game.fens[ply].clone(),
                cp: cp(ply),
                depth: 22,
                pv: lines.first().map_or_else(Vec::new, |l| l.pv.clone()),
                lines,
            }
        })
        .collect::<Vec<_>>();
    let mut result = core::build(&game, &raw).expect("fixture evaluations match game");
    for m in &mut result.moves {
        use review_data::Classification as C;
        m.classification = match classification(m.played.ply) {
            C::Book => Classification::Livro,
            C::Best => Classification::Melhor,
            C::Excellent => Classification::Excelente,
            C::Good => Classification::Bom,
            C::Inaccuracy => Classification::Imprecisao,
            C::Mistake => Classification::Erro,
            C::Blunder => Classification::Blunder,
        };
    }
    result
}
/// A legal game of `plies` half-moves, chosen deterministically so every run
/// and machine measures the same moves.
#[cfg(test)]
pub fn long_pgn(plies: usize) -> String {
    let mut position = Chess::default();
    let mut moves = String::with_capacity(plies * 8);
    let mut played = 0;
    while played < plies {
        let mut legal: Vec<Move> = position.legal_moves().into_iter().collect();
        if legal.is_empty() {
            break;
        }
        legal.sort_by_key(|m| m.to_uci(CastlingMode::Standard).to_string());
        // Quiet moves that leave the opponent a reply keep the game going for
        // any length: no material leaves the board, so it never ends by itself.
        let first = (played * 7 + 3) % legal.len();
        let keeps_going = |m: &Move| {
            let mut next = position.clone();
            next.play_unchecked(*m);
            !next.legal_moves().is_empty()
        };
        let Some(choice) = (0..legal.len())
            .map(|offset| legal[(first + offset) % legal.len()])
            .find(|m| !m.is_capture() && keeps_going(m))
            .or_else(|| {
                (0..legal.len())
                    .map(|offset| legal[(first + offset) % legal.len()])
                    .find(|m| keeps_going(m))
            })
        else {
            break;
        };
        if played % 2 == 0 {
            moves.push_str(&format!("{}. ", played / 2 + 1));
        }
        moves.push_str(&SanPlus::from_move_and_play_unchecked(&mut position, choice).to_string());
        moves.push(' ');
        played += 1;
    }
    format!(
        "[Event \"Partida longa\"]\n[White \"Brancas longas\"]\n[Black \"Pretas longas\"]\n[Result \"*\"]\n\n{moves}*"
    )
}

/// Gives White deterministic mistakes too, so training works from the
/// default board-bottom player as well as from an explicit opposite choice.
/// Only training fixtures use it; the shared review fixture stays unchanged.
pub fn with_white_mistakes(result: &mut ReviewResult) {
    for m in &mut result.moves {
        if m.played.color == "w" && m.played.ply == 13 {
            m.classification = Classification::Erro;
            m.win_pct_loss = 16.0;
        }
        if m.played.color == "w" && m.played.ply == 11 {
            m.win_pct_loss = 18.0;
        }
    }
}

impl State {
    /// The review fixture with challenges for both players.
    pub fn training_fixture() -> Self {
        let mut state = Self::fixture();
        if let Some(result) = state.data_mut().result_mut() {
            with_white_mistakes(result);
        }
        state
    }
    pub fn fixture() -> Self {
        Self::fixture_with(game::DEMO_PGN)
    }
    /// A registered review of `pgn` with a complete deterministic result.
    pub fn fixture_with(pgn: &str) -> Self {
        let mut state = Self::default();
        state.data_mut().game = game::parse(pgn).expect("fixture PGN");
        state.data_mut().set_result(Some(result_for(pgn)));
        state.register_review(engineroom_backend::review::types::ReviewConfig {
            pgn: pgn.into(),
            meta: core::extract(pgn).unwrap().meta,
            engine: engineroom_backend::review::types::EngineTier {
                id: "fixture".into(),
                depth: 12,
                label: String::new(),
                hint: String::new(),
            },
            mode: engineroom_backend::db::mode::Mode::Depth,
            analysis_kind: engineroom_backend::review::types::AnalysisKind::Manual,
            movetime_ms: None,
            lines: 3,
            initial_result: state.real_result().clone(),
        });
        state
    }
    pub fn load_fixture(&mut self) {
        self.import.pgn.replace_text(game::DEMO_PGN);
        self.import.error = None;
    }
}

pub fn classification(ply: usize) -> DisplayClassification {
    const PATTERN: [DisplayClassification; 16] = [
        DisplayClassification::Book,
        DisplayClassification::Book,
        DisplayClassification::Best,
        DisplayClassification::Good,
        DisplayClassification::Excellent,
        DisplayClassification::Inaccuracy,
        DisplayClassification::Best,
        DisplayClassification::Mistake,
        DisplayClassification::Good,
        DisplayClassification::Best,
        DisplayClassification::Blunder,
        DisplayClassification::Good,
        DisplayClassification::Best,
        DisplayClassification::Inaccuracy,
        DisplayClassification::Excellent,
        DisplayClassification::Mistake,
    ];
    PATTERN[ply.saturating_sub(1) % PATTERN.len()]
}
pub fn cp(ply: usize) -> i32 {
    const SCORES: [i32; 17] = [
        18, 24, 12, 38, 20, 64, 48, 82, 164, 126, 102, -142, -88, -64, 34, 76, 152,
    ];
    SCORES[ply % SCORES.len()]
}
pub fn candidates(position: &Chess, ply: usize) -> Vec<Candidate> {
    let mut legal: Vec<Move> = position.legal_moves().into_iter().collect();
    legal.sort_by_key(|m| m.to_uci(CastlingMode::Standard).to_string());
    legal
        .into_iter()
        .take(5)
        .enumerate()
        .map(|(index, first)| {
            let mut p = position.clone();
            let mut moves = Vec::new();
            let mut san = Vec::new();
            let mut next = Some(first);
            for step in 0..5 {
                let Some(m) = next else {
                    break;
                };
                san.push(SanPlus::from_move_and_play_unchecked(&mut p, m).to_string());
                moves.push(m);
                let choices = p.legal_moves();
                next = choices
                    .get((ply + index + step) % choices.len().max(1))
                    .copied();
            }
            Candidate {
                moves,
                san,
                cp: cp(ply) - index as i32 * 36,
                win_pct: engineroom_backend::review::scoring::win_pct(cp(ply) - index as i32 * 36),
                depth: 22 - index * 2,
            }
        })
        .collect()
}

pub fn workspace_scene() -> State {
    let mut state = State::fixture();
    let first = state.workspace.reviews[0].key;
    state.page = crate::state::Page::Review;
    state.navigate(crate::state::Page::Home);
    state.import.pgn.replace_text(
        game::DEMO_PGN
            .replace("Jogador de brancas", "Alex")
            .replace("Jogador de pretas", "Marina"),
    );
    state.prepare();
    state.start_review();
    state.clear_review_error();
    state.data_mut().real_progress = Some((5, 17));
    state.activate_review(first);
    state
}

/// Three saved reviews, as the history lists them.
pub fn saved_reviews() -> crate::features::history::HistoryItems {
    use engineroom_backend::db::games::GameSummary;
    let games = [
        ("José Silva", "Ana Costa", "1-0", "auto-deep", 91.4, 78.2),
        (
            "Marina Alves",
            "José Silva",
            "1/2-1/2",
            "auto-fast",
            84.0,
            85.3,
        ),
        (
            "José Silva",
            "Rafael Nogueira de Albuquerque",
            "0-1",
            "manual",
            62.7,
            88.9,
        ),
    ];
    (1..)
        .zip(games)
        .map(|(id, (white, black, result, analysis, w, b))| GameSummary {
            id,
            white: white.into(),
            black: black.into(),
            result: result.into(),
            plies: 48,
            engine_tier: "custom".into(),
            mode: engineroom_backend::db::mode::Mode::Depth,
            analysis_kind: analysis.into(),
            depth: 20,
            multipv: 2,
            accuracy_white: w,
            accuracy_black: b,
            created_at: format!("2026-11-1{id} 14:32:08"),
        })
        .collect()
}

/// Shows `sessions` on the start page, with saved reviews and training.
pub fn start_scene(s: &mut State, sessions: State) {
    *s = sessions;
    s.navigate(crate::state::Page::Start);
    s.puzzles = crate::puzzles::Training::fixture_with_progress();
    s.history.items = saved_reviews();
    s.history.total = 3;
}

/// Populate named folders for deterministic sidebar scenes.
pub fn file_session(s: &mut State, key: u64, color: crate::session_style::SessionColor) {
    use crate::session_style::SessionKey;
    if let Some(id) = ensure_folder(s, color) {
        s.move_session(SessionKey::Review(key), Some(id));
    }
}

/// File a Stockfish game alongside reviews in the same named folders.
pub fn file_play_session(s: &mut State, key: u64, color: crate::session_style::SessionColor) {
    use crate::session_style::SessionKey;
    if let Some(id) = ensure_folder(s, color) {
        s.move_session(SessionKey::Play(key), Some(id));
    }
}

fn ensure_folder(s: &mut State, color: crate::session_style::SessionColor) -> Option<String> {
    use crate::session_style::{SessionColor, SessionFolder};
    if color == SessionColor::None {
        return None;
    }
    let id = format!("fixture-{}", color.slug());
    if !s
        .preferences
        .sessions
        .folders
        .iter()
        .any(|folder| folder.id == id)
    {
        s.preferences.sessions.folders.push(SessionFolder {
            id: id.clone(),
            name: match color {
                SessionColor::Blue => "Aberturas",
                SessionColor::Amber => "Torneios",
                SessionColor::Violet => "Estudos",
                SessionColor::Green => "Finais",
                SessionColor::Red => "Revisar",
                SessionColor::None => "Sem pasta",
            }
            .into(),
            color,
        });
    }
    Some(id)
}

/// Populates the native play workspace without creating engine or database tasks.
pub fn play_scene(count: usize) -> State {
    let mut s = State::fixture();
    for i in 0..count {
        s.open_play_setup();
        s.play.rating = 1500 + i as u32 * 50;
        s.start_play();
        for text in [
            "e2e4", "c7c6", "d2d4", "d7d5", "e4e5", "c8f5", "b1c3", "e7e6",
        ] {
            let game = s.play.game_mut().expect("fixture match");
            let m = text
                .parse::<shakmaty::uci::UciMove>()
                .expect("fixture move")
                .to_move(game.position())
                .expect("legal fixture move");
            game.push(m).expect("fixture match accepts move");
            s.play.current_mut().expect("selected match").cursor = game.moves.len();
        }
    }
    s
}

/// Deterministic training scene at `phase`, settled with no running motion.
pub fn training_scene(phase: crate::features::training::Phase) -> State {
    use crate::features::training::Phase as P;
    use shakmaty::{EnPassantMode, fen::Fen, uci::UciMove};
    let mut state = State::training_fixture();
    state.page = crate::state::Page::Review;
    state.start_training();
    let Some(challenge) = state.training.challenge().cloned() else {
        return state;
    };
    let parsed: Chess = challenge
        .pre_fen
        .trim()
        .parse::<Fen>()
        .ok()
        .and_then(|fen| fen.into_position(CastlingMode::Standard).ok())
        .expect("fixture challenge FEN");
    let m = challenge
        .best_uci
        .parse::<UciMove>()
        .expect("fixture best UCI")
        .to_move(&parsed)
        .expect("fixture best move is legal");
    let san = SanPlus::from_move_and_play_unchecked(&mut parsed.clone(), m).to_string();
    let mut after = parsed;
    after.play_unchecked(m);
    let fen = Fen::from_position(&after, EnPassantMode::Legal).to_string();
    match phase {
        P::Evaluating => {
            state.training.phase = P::Evaluating;
            state.training.request_fen = Some(fen);
            state.training.attempt_uci = Some(challenge.best_uci.clone());
            state.training.attempt_san = Some(san);
            state.workspace.update_live(|data| data.live_running = true);
        }
        P::Feedback => {
            let feedback = engineroom_backend::review::training::grade_attempt(
                &challenge,
                &challenge.best_uci,
                engineroom_backend::review::training::MoveScores {
                    attempt: challenge.best_cp,
                    best: challenge.best_cp,
                    played: None,
                },
            );
            state.training.phase = P::Feedback;
            state.training.attempt_uci = Some(challenge.best_uci.clone());
            state.training.attempt_san = Some(san);
            state.training.feedback = Some(feedback);
        }
        P::Revealed => state.training_reveal(),
        P::Concealed | P::Inactive | P::Gate | P::Summary => {}
    }
    // Static snapshots capture the settled board; entry and reveal motion
    // are exercised through scripted interaction checks instead.
    state.finish_training_animation();
    state
}

/// Deterministic annotation preview with the backend producer applied.
pub fn preview_scene(
    policy: crate::features::export::PolicyChoice,
    status: crate::features::export::PreviewStatus,
) -> State {
    use crate::features::export::{CustomScript, PolicyChoice, Preview, PreviewStatus};
    use engineroom_backend::export::{LuauPolicy, luau};
    let mut state = State::fixture();
    state.page = crate::state::Page::Review;
    state.set_review_tab(crate::state::ReviewTab::Summary);
    let key = state.workspace.active.expect("fixture review");
    let custom = "return { annotations = {} }";
    {
        let choice = state.export.choice_mut(key);
        choice.policy = policy;
        if policy == PolicyChoice::Custom {
            choice.custom = Some(CustomScript {
                name: "vazio.luau".into(),
                source: custom.into(),
            });
        }
    }
    let mut preview = Preview {
        key,
        policy,
        request_id: 1,
        status: PreviewStatus::Loading,
        data: None,
        error: None,
        cursor: 0,
    };
    match status {
        PreviewStatus::Ready => {
            let luau_policy = match policy {
                PolicyChoice::Worksheet => LuauPolicy::Worksheet,
                PolicyChoice::Custom => LuauPolicy::Custom {
                    source: custom.into(),
                    engine_lines: false,
                },
                PolicyChoice::Coach | PolicyChoice::Standard => LuauPolicy::Coach,
            };
            let data = luau::produce(
                game::DEMO_PGN,
                &result_for(game::DEMO_PGN),
                state.focus().side,
                &luau_policy,
            )
            .expect("fixture preview is legal");
            state.export.preview = Some(preview);
            state.export.preview_finished(1, Ok(Box::new(data)));
            return state;
        }
        PreviewStatus::Error => {
            preview.status = PreviewStatus::Error;
            preview.error = Some("Script Luau: erro de compilação".into());
        }
        PreviewStatus::Loading => {}
    }
    state.export.preview = Some(preview);
    state
}
