use super::*;
use crate::review::{
    engine::{Cancellation, EngineFactory, EnginePort, Task},
    types::Result as EngineResult,
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime")
}

#[test]
fn draw_ranks_require_distinct_complete_moves_and_break_ties_lexically() {
    let a = Some(("e2e4".parse().unwrap(), -10));
    let b = Some(("d2d4".parse().unwrap(), 10));
    assert_eq!(draw_candidate(vec![a, None]), None);
    assert_eq!(draw_candidate(vec![a, a]), None);
    assert_eq!(draw_candidate(vec![a, b]).as_deref(), Some("d2d4"));
}

struct DrawFake {
    commands: Arc<Mutex<Vec<String>>>,
    cancel_on_go: Option<tokio::sync::watch::Sender<bool>>,
}
impl EngineFactory for DrawFake {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, EngineResult<Box<dyn EnginePort>>> {
        Box::pin(async move {
            Ok(Box::new(Port {
                commands: self.commands.clone(),
                lines: ["uciok", "readyok", "readyok", "readyok", "bestmove e2e4"]
                    .map(str::to_owned)
                    .into(),
                cancel_on_go: self.cancel_on_go.clone(),
            }) as Box<dyn EnginePort>)
        })
    }
}
#[test]
fn draw_failure_and_cancellation_always_await_shutdown() {
    let rt = runtime();
    for cancelled in [false, true] {
        let (tx, closed) = tokio::sync::watch::channel(false);
        let commands = Arc::new(Mutex::new(Vec::new()));
        let factory = DrawFake {
            commands: commands.clone(),
            cancel_on_go: cancelled.then_some(tx),
        };
        let result = rt.block_on(opponent_move(
            &factory,
            &Cancellation {
                closed,
                revision: None,
            },
            Opponent::Draw,
            &[],
        ));
        assert!(
            result.is_err(),
            "missing candidates or cancellation must fail"
        );
        assert_eq!(
            commands
                .lock()
                .expect("commands")
                .last()
                .map(String::as_str),
            Some("shutdown")
        );
    }
}

#[test]
fn draw_search_chooses_nearest_zero_from_last_complete_depth() {
    let rt = runtime();
    let (_tx, closed) = tokio::sync::watch::channel(false);
    let cancel = Cancellation {
        closed,
        revision: None,
    };
    let commands = Arc::new(Mutex::new(Vec::new()));
    let moves = Chess::default().legal_moves();
    let mut lines: VecDeque<String> = ["uciok", "readyok", "readyok", "readyok"]
        .map(str::to_owned)
        .into();
    for (i, m) in moves.iter().enumerate() {
        let cp = if i == 3 { -2 } else { 100 + i as i32 };
        lines.push_back(format!(
            "info depth 1 multipv {} score cp {cp} pv {}",
            i + 1,
            UciMove::from_standard(*m)
        ));
    }
    lines.push_back(format!(
        "info depth 2 multipv 1 score cp 0 pv {}",
        UciMove::from_standard(moves[0])
    ));
    lines.push_back("bestmove e2e4".into());
    let mut port = Port {
        commands: commands.clone(),
        lines,
        cancel_on_go: None,
    };
    let chosen = rt
        .block_on(draw_search(
            &mut port,
            &cancel,
            &PlayPosition::new(&[]).unwrap(),
        ))
        .expect("draw search");
    assert_eq!(chosen, UciMove::from_standard(moves[3]).to_string());
    let commands = commands.lock().expect("commands");
    assert!(commands.contains(&"setoption name MultiPV value 20".into()));
    assert!(!commands.iter().any(|c| c.contains("UCI_Elo")));
}

fn draw_header() -> VecDeque<String> {
    ["uciok", "readyok", "readyok", "readyok"]
        .map(str::to_owned)
        .into()
}

fn run_draw_search(lines: VecDeque<String>, position: &[Move]) -> Result<String> {
    let rt = runtime();
    let (_tx, closed) = tokio::sync::watch::channel(false);
    let mut port = Port {
        commands: Arc::new(Mutex::new(Vec::new())),
        lines,
        cancel_on_go: None,
    };
    rt.block_on(draw_search(
        &mut port,
        &Cancellation {
            closed,
            revision: None,
        },
        &PlayPosition::new(position)?,
    ))
}

fn complete_depth(board: &Chess, depth: u32, score: impl Fn(usize) -> String) -> Vec<String> {
    board
        .legal_moves()
        .iter()
        .enumerate()
        .map(|(i, m)| {
            format!(
                "info depth {depth} multipv {} score {} pv {}",
                i + 1,
                score(i),
                UciMove::from_standard(*m)
            )
        })
        .collect()
}

#[test]
fn draw_search_distinguishes_mate_scores_from_centipawns() {
    let board = Chess::default();
    let moves: Vec<_> = board.legal_moves().iter().copied().collect();
    let mut lines = draw_header();
    lines.extend(complete_depth(&board, 1, |i| match i {
        0 => "mate 2".into(),
        1 => "mate -5".into(),
        2 => "cp -2".into(),
        _ => "cp 100".into(),
    }));
    lines.push_back("bestmove e2e4".into());
    assert_eq!(
        run_draw_search(lines, &[]).expect("nearest zero"),
        UciMove::from_standard(moves[2]).to_string()
    );

    // With only mates, the most distant mate has the smallest magnitude.
    for score in ["mate -8", "mate 8"] {
        let mut lines = draw_header();
        lines.extend(complete_depth(&board, 1, |i| {
            if i == 0 {
                score.into()
            } else {
                "mate 1".into()
            }
        }));
        lines.push_back("bestmove e2e4".into());
        assert_eq!(
            run_draw_search(lines, &[]).expect("mate comparison"),
            UciMove::from_standard(moves[0]).to_string(),
            "score {score}"
        );
    }
}

#[test]
fn draw_search_rejects_incomplete_duplicate_illegal_and_out_of_range_roots() {
    let board = Chess::default();
    let legal: Vec<_> = board.legal_moves().iter().copied().collect();
    let valid = complete_depth(&board, 1, |_| "cp 20".into());
    let root = |i: usize| UciMove::from_standard(legal[i]).to_string();
    let cases: Vec<Vec<String>> = vec![
        valid[..valid.len() - 1].to_vec(),
        valid
            .iter()
            .enumerate()
            .map(|(i, line)| {
                if i == 1 {
                    line.replace(&root(1), &root(0))
                } else {
                    line.clone()
                }
            })
            .collect(),
        valid
            .iter()
            .enumerate()
            .map(|(i, line)| {
                if i == 2 {
                    line.replace(&root(2), "e2e5")
                } else {
                    line.clone()
                }
            })
            .collect(),
        valid
            .iter()
            .enumerate()
            .map(|(i, line)| {
                if i == 3 {
                    line.replace("multipv 4", "multipv 21")
                } else {
                    line.clone()
                }
            })
            .collect(),
    ];
    for (index, case) in cases.into_iter().enumerate() {
        let mut lines = draw_header();
        lines.extend(case);
        lines.push_back("bestmove e2e4".into());
        assert!(
            run_draw_search(lines, &[]).is_err(),
            "case {index} must not count as a complete candidate set"
        );
    }
}

#[test]
fn draw_search_breaks_equal_absolute_scores_by_uci_text() {
    let board = Chess::default();
    let expected = board
        .legal_moves()
        .iter()
        .map(|m| UciMove::from_standard(*m).to_string())
        .min()
        .expect("legal root");
    let mut lines = draw_header();
    lines.extend(complete_depth(&board, 1, |_| "cp 0".into()));
    lines.push_back("bestmove e2e4".into());
    assert_eq!(run_draw_search(lines, &[]).expect("tie"), expected);
}

#[test]
fn draw_search_follows_position_history() {
    assert_eq!(position_command(&[]), "position startpos");
    let mut board = Chess::default();
    let position = &["e2e4", "e7e5"].map(|text| {
        let m = text.parse::<UciMove>().unwrap().to_move(&board).unwrap();
        board.play_unchecked(m);
        m
    });
    assert_eq!(
        position_command(position),
        "position startpos moves e2e4 e7e5"
    );
    let chosen = *board.legal_moves().get(3).expect("legal move");
    let mut lines = draw_header();
    lines.extend(complete_depth(&board, 1, |i| {
        if UciMove::from_standard(chosen).to_string()
            == UciMove::from_standard(board.legal_moves().get(i).copied().expect("move"))
                .to_string()
        {
            "cp 1".into()
        } else {
            "cp 60".into()
        }
    }));
    lines.push_back("bestmove e2e4".into());
    assert_eq!(
        run_draw_search(lines, position).expect("history is replayed"),
        UciMove::from_standard(chosen).to_string()
    );
}

struct NoEngine;
impl EngineFactory for NoEngine {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, EngineResult<Box<dyn EnginePort>>> {
        panic!("unexpected engine acquisition")
    }
}

#[test]
fn invalid_history_and_checkmate_are_rejected_before_acquiring_either_opponent() {
    let mut board = Chess::default();
    let mate = ["f2f3", "e7e5", "g2g4", "d8h4"].map(|text| {
        let m = text.parse::<UciMove>().unwrap().to_move(&board).unwrap();
        board.play_unchecked(m);
        m
    });
    let cancel = Cancellation {
        closed: tokio::sync::watch::channel(false).1,
        revision: None,
    };
    let rt = runtime();
    for opponent in [Opponent::Draw, Opponent::Rated(1500)] {
        for moves in [&mate[1..], &mate[..]] {
            let error = rt
                .block_on(opponent_move(&NoEngine, &cancel, opponent, moves))
                .unwrap_err();
            assert_eq!(error.code, ReviewErrorCode::InvalidPayload);
        }
    }
}

#[test]
fn draw_search_prefers_the_deepest_complete_depth() {
    let board = Chess::default();
    let winner = *board.legal_moves().get(7).expect("legal move");
    let mut lines = draw_header();
    lines.extend(complete_depth(&board, 1, |_| "cp 0".into()));
    lines.extend(complete_depth(&board, 2, |i| {
        if board.legal_moves().get(i).copied() == Some(winner) {
            "cp -1".into()
        } else {
            "cp 80".into()
        }
    }));
    lines.push_back("bestmove e2e4".into());
    assert_eq!(
        run_draw_search(lines, &[]).expect("deepest complete depth"),
        UciMove::from_standard(winner).to_string()
    );
}

struct GatedFactory {
    lines: VecDeque<String>,
    started: tokio::sync::watch::Sender<bool>,
    release: tokio::sync::watch::Receiver<bool>,
    events: Arc<Mutex<Vec<String>>>,
}
struct GatedPort {
    inner: Port,
    started: tokio::sync::watch::Sender<bool>,
    release: tokio::sync::watch::Receiver<bool>,
    events: Arc<Mutex<Vec<String>>>,
}
impl EngineFactory for GatedFactory {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, EngineResult<Box<dyn EnginePort>>> {
        let port = GatedPort {
            inner: Port {
                commands: Arc::new(Mutex::new(Vec::new())),
                lines: self.lines.clone(),
                cancel_on_go: None,
            },
            started: self.started.clone(),
            release: self.release.clone(),
            events: self.events.clone(),
        };
        Box::pin(async move { Ok(Box::new(port) as Box<dyn EnginePort>) })
    }
}
impl EnginePort for GatedPort {
    fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, EngineResult<()>> {
        self.inner.send(command)
    }
    fn next(&mut self) -> Task<'_, EngineResult<String>> {
        self.inner.next()
    }
    fn shutdown(&mut self) -> Task<'_, ()> {
        let started = self.started.clone();
        let mut release = self.release.clone();
        let events = self.events.clone();
        Box::pin(async move {
            events.lock().expect("events").push("shutdown-start".into());
            started.send_replace(true);
            while !*release.borrow_and_update() {
                if release.changed().await.is_err() {
                    break;
                }
            }
            events.lock().expect("events").push("shutdown-done".into());
        })
    }
}

#[test]
fn opponent_move_response_waits_for_a_pending_engine_shutdown() {
    let rt = runtime();
    let (started_tx, mut started_rx) = tokio::sync::watch::channel(false);
    let (release_tx, release_rx) = tokio::sync::watch::channel(false);
    let events = Arc::new(Mutex::new(Vec::new()));
    let mut lines = draw_header();
    lines.extend(complete_depth(&Chess::default(), 1, |_| "cp 0".into()));
    lines.push_back("bestmove e2e4".into());
    let factory = GatedFactory {
        lines,
        started: started_tx,
        release: release_rx,
        events: events.clone(),
    };
    let (_tx, closed) = tokio::sync::watch::channel(false);
    let cancel = Cancellation {
        closed,
        revision: None,
    };
    let events_for_task = events.clone();
    let task = rt.spawn(async move {
        let result = opponent_move(&factory, &cancel, Opponent::Draw, &[]).await;
        events_for_task
            .lock()
            .expect("events")
            .push("returned".into());
        result
    });
    rt.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !*started_rx.borrow_and_update() {
                if started_rx.changed().await.is_err() {
                    break;
                }
            }
        })
        .await
        .expect("shutdown must start");
        assert!(!task.is_finished(), "response must await teardown");
        release_tx.send_replace(true);
        assert!(task.await.expect("task").is_ok());
    });
    assert_eq!(
        events.lock().expect("events").as_slice(),
        ["shutdown-start", "shutdown-done", "returned"]
    );
}

struct Fake {
    commands: Arc<Mutex<Vec<String>>>,
    cancel_on_go: Option<tokio::sync::watch::Sender<bool>>,
}
struct Port {
    commands: Arc<Mutex<Vec<String>>>,
    lines: VecDeque<String>,
    cancel_on_go: Option<tokio::sync::watch::Sender<bool>>,
}
impl EngineFactory for Fake {
    fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, EngineResult<Box<dyn EnginePort>>> {
        Box::pin(async move {
            Ok(Box::new(Port {
                commands: self.commands.clone(),
                lines: [
                    "option name UCI_LimitStrength type check default false",
                    "option name UCI_Elo type spin default 1320 min 1320 max 3190",
                    "uciok",
                    "readyok",
                    "readyok",
                    "readyok",
                    "bestmove e2e4 ponder e7e5",
                ]
                .map(str::to_owned)
                .into(),
                cancel_on_go: self.cancel_on_go.clone(),
            }) as Box<dyn EnginePort>)
        })
    }
}
impl EnginePort for Port {
    fn send<'a>(&'a mut self, command: &'a str) -> Task<'a, EngineResult<()>> {
        self.commands.lock().expect("commands").push(command.into());
        if command.starts_with("go ")
            && let Some(tx) = &self.cancel_on_go
        {
            tx.send_replace(true);
        }
        Box::pin(async { Ok(()) })
    }
    fn next(&mut self) -> Task<'_, EngineResult<String>> {
        Box::pin(async move {
            if self.cancel_on_go.is_some()
                && self
                    .commands
                    .lock()
                    .expect("commands")
                    .last()
                    .is_some_and(|c| c.starts_with("go "))
            {
                return std::future::pending().await;
            }
            Ok(self.lines.pop_front().expect("scripted engine line"))
        })
    }
    fn shutdown(&mut self) -> Task<'_, ()> {
        self.commands
            .lock()
            .expect("commands")
            .push("shutdown".into());
        Box::pin(async {})
    }
}
#[test]
fn empty_and_decided_aids_skip_engine_acquisition() {
    let rt = runtime();
    let cancel = Cancellation {
        closed: tokio::sync::watch::channel(false).1,
        revision: None,
    };
    assert!(
        rt.block_on(evaluate_aids(&NoEngine, &cancel, vec![]))
            .unwrap()
            .is_empty()
    );
    let scores = rt
        .block_on(evaluate_aids(
            &NoEngine,
            &cancel,
            vec![(7, AidPosition::DecidedDraw)],
        ))
        .unwrap();
    assert_eq!(scores, vec![(7, 0)]);
}

#[test]
fn terminal_aids_score_for_white_and_invalid_fens_fail_without_searching() {
    let rt = runtime();
    let cancel = Cancellation {
        closed: tokio::sync::watch::channel(false).1,
        revision: None,
    };
    let positions = [
        "7k/6Q1/5K2/8/8/8/8/8 b - - 0 1",
        "7K/6q1/5k2/8/8/8/8/8 w - - 0 1",
        "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1",
        "7k/8/8/8/8/8/8/K7 w - - 0 1",
    ]
    .into_iter()
    .enumerate()
    .map(|(ply, fen)| (ply, AidPosition::Fen(fen.into())))
    .collect();
    let scores = rt
        .block_on(evaluate_aids(&NoEngine, &cancel, positions))
        .unwrap();
    assert_eq!(scores, [(0, 100_000), (1, -100_000), (2, 0), (3, 0)]);
    for fen in ["invalid", "8/8/8/8/8/8/8/8 w - - 0 1"] {
        let error = rt
            .block_on(evaluate_aids(
                &NoEngine,
                &cancel,
                vec![
                    (
                        4,
                        AidPosition::Fen(crate::review::core::fen(&Chess::default())),
                    ),
                    (0, AidPosition::Fen(fen.into())),
                ],
            ))
            .unwrap_err();
        assert_eq!(error.code, ReviewErrorCode::InvalidPayload);
    }
}

#[test]
fn rated_search_sends_the_complete_history_before_go() {
    let mut board = Chess::default();
    let moves = ["g1f3", "g8f6", "f3g1", "f6g8"].map(|text| {
        let m = text.parse::<UciMove>().unwrap().to_move(&board).unwrap();
        board.play_unchecked(m);
        m
    });
    let factory = Fake {
        commands: Arc::default(),
        cancel_on_go: None,
    };
    let cancel = Cancellation {
        closed: tokio::sync::watch::channel(false).1,
        revision: None,
    };
    let best = runtime()
        .block_on(opponent_move(
            &factory,
            &cancel,
            Opponent::Rated(1500),
            &moves,
        ))
        .unwrap();
    assert_eq!(best, "e2e4");
    let commands = factory.commands.lock().unwrap();
    assert!(commands.windows(2).any(|pair| pair
        == [
            "position startpos moves g1f3 g8f6 f3g1 f6g8",
            "go movetime 1000"
        ]));
}

#[test]
fn training_aid_failure_and_cancellation_await_teardown() {
    let rt = runtime();
    for cancelled in [false, true] {
        let (tx, closed) = tokio::sync::watch::channel(false);
        let commands = Arc::new(Mutex::new(Vec::new()));
        let factory = Fake {
            commands: commands.clone(),
            cancel_on_go: cancelled.then_some(tx),
        };
        let result = rt.block_on(evaluate_aids(
            &factory,
            &Cancellation {
                closed,
                revision: None,
            },
            vec![(
                0,
                AidPosition::Fen(crate::review::core::fen(&Chess::default())),
            )],
        ));
        assert!(result.is_err(), "fake omits evaluation or cancels");
        for reset in [
            "setoption name Threads value 1",
            "setoption name UCI_LimitStrength value false",
            "ucinewgame",
        ] {
            assert!(
                commands.lock().unwrap().iter().any(|cmd| cmd == reset),
                "missing {reset}"
            );
        }
        assert_eq!(
            commands
                .lock()
                .expect("commands")
                .last()
                .map(String::as_str),
            Some("shutdown")
        );
    }
}

#[test]
fn uci_rating_configuration_cancellation_and_invalid_rating_await_teardown() {
    let rt = runtime();
    for (rating, cancel_on_go) in [
        (MIN_ELO, false),
        (1500, false),
        (MAX_ELO, false),
        (1500, true),
        (MIN_ELO - 1, false),
        (MAX_ELO + 1, false),
    ] {
        let (tx, closed) = tokio::sync::watch::channel(false);
        let commands = Arc::new(Mutex::new(Vec::new()));
        let fake = Fake {
            commands: commands.clone(),
            cancel_on_go: cancel_on_go.then_some(tx.clone()),
        };
        let result = rt.block_on(opponent_move(
            &fake,
            &Cancellation {
                closed,
                revision: None,
            },
            Opponent::Rated(rating),
            &[],
        ));
        if cancel_on_go {
            assert_eq!(result.unwrap_err().code, ReviewErrorCode::Cancelled);
        } else if !(MIN_ELO..=MAX_ELO).contains(&rating) {
            assert_eq!(result.unwrap_err().code, ReviewErrorCode::InvalidPayload);
        } else {
            assert_eq!(result.unwrap(), "e2e4");
        }
        let commands = commands.lock().expect("commands");
        assert_eq!(commands.last().map(String::as_str), Some("shutdown"));
        if (MIN_ELO..=MAX_ELO).contains(&rating) {
            assert!(commands.contains(&"setoption name UCI_LimitStrength value true".into()));
            assert!(commands.contains(&format!("setoption name UCI_Elo value {rating}")));
        } else {
            assert!(!commands.iter().any(|c| c.starts_with("go ")));
        }
    }
}
