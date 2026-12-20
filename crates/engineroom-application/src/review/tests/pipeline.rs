use super::*;

#[tokio::test]
async fn unrestricted_refinement_discovers_new_root_and_keeps_triage_separate() {
    for refined_depth in [5, 20] {
        let pgn = "[FEN \"7k/8/8/8/8/8/8/R6K w - - 0 1\"]\n1. Ra2";
        let game = core::extract(pgn).unwrap();
        let mut before = core::terminal_raw(&game.fens[0], 700);
        before.depth = 10;
        before.lines[0].depth = Some(10);
        before.lines[0].pv = vec!["a1a2".parse().unwrap()];
        before.pv = before.lines[0].pv.clone();
        let mut refined = before.clone();
        refined.cp = 800;
        refined.depth = refined_depth;
        refined.lines[0].depth = Some(refined_depth);
        refined.lines[0].cp = 800;
        refined.lines[0].pv = vec!["a1a8".parse().unwrap()];
        refined.pv = refined.lines[0].pv.clone();
        let after = core::terminal_raw(&game.fens[1], 0);
        let f = factory(FakeState {
            scores: [
                (game.fens[0].clone(), before),
                (game.fens[1].clone(), after),
            ]
            .into(),
            refined_scores: [(game.fens[0].clone(), refined)].into(),
            ..Default::default()
        });
        let repo = Arc::new(MemoryRepo::default());
        let mut pipeline = Pipeline::new(f.clone(), repo.clone());
        let (_tx, cancel) = cancel();
        let review = pipeline
            .review(&config(pgn, AnalysisKind::Fast), None, &cancel, &mut |_| {})
            .await
            .unwrap();
        let evidence = review.moves[0].decision_evidence.unwrap();
        assert_eq!(evidence.before_ply, 0);
        assert!(evidence.best_move_available);
        assert_eq!(evidence.played_move_value_ply, 1);
        assert_eq!(
            review.moves[0].best_uci,
            review.positions[0].pv.first().map(ToString::to_string)
        );
        if refined_depth < 10 {
            assert_eq!(review.moves[0].best_uci.as_deref(), Some("a1a2"));
            assert_eq!(review.positions[0].depth, 10);
            assert!(review.positions[0].triage_lines.is_none());
            assert!(review.positions[0].search.is_none());
        } else {
            assert_eq!(review.moves[0].best_uci.as_deref(), Some("a1a8"));
            assert_eq!(review.positions[0].lines[0].pv[0], "a1a8");
            assert_eq!(
                review.positions[0].triage_lines.as_ref().unwrap()[0].pv[0],
                "a1a2"
            );
            assert_eq!(
                review.positions[0].triage_lines.as_ref().unwrap()[0].depth,
                Some(10)
            );
            assert_eq!(
                review.positions[0].search.as_ref().unwrap().movetime_ms,
                2000
            );
        }
        assert!(
            f.state
                .lock()
                .unwrap()
                .sent
                .iter()
                .all(|s| !s.contains("searchmoves"))
        );
        let lookups = repo.lookups.lock().unwrap();
        assert_eq!(lookups.len(), 2); // Triage + selected critical pair, no other budgets.
        assert_eq!(lookups[0].1, 180);
        assert_eq!(lookups[1].1, 2000);
        assert!(
            repo.writes
                .lock()
                .unwrap()
                .iter()
                .any(|(budget, count)| *budget == 2000 && *count == 2)
        );
    }
}

#[tokio::test]
async fn uci_tracks_last_depth_instability_and_requires_principal_line() {
    for (lines, unstable) in [
        (
            vec![
                "info depth 10 multipv 1 score cp 0 pv e2e4",
                "info depth 11 multipv 1 score cp 100 pv e2e4",
            ],
            true,
        ),
        (
            vec![
                "info depth 10 multipv 1 score cp 0 pv e2e4",
                "info depth 11 multipv 1 score cp 0 pv d2d4",
            ],
            true,
        ),
        (
            vec![
                "info depth 10 multipv 1 score cp 100 pv e2e4",
                "info depth 11 multipv 1 score cp 0 pv e2e4",
                "info depth 12 multipv 1 score cp 1 pv e2e4",
            ],
            false,
        ),
    ] {
        let mut port = FakePort {
            state: Arc::new(Mutex::new(FakeState {
                stall: true,
                ..Default::default()
            })),
            queue: lines
                .into_iter()
                .chain(["bestmove e2e4"])
                .map(str::to_owned)
                .collect(),
            fen: String::new(),
            permit: None,
        };
        let (_tx, cancel) = cancel();
        let raw = evaluate(
            &mut port,
            &core::fen(&shakmaty::Chess::default()),
            Mode::Time,
            100,
            1000,
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(raw.lines[0].unstable, unstable);
    }
    let mut port = FakePort {
        state: Arc::new(Mutex::new(FakeState {
            stall: true,
            ..Default::default()
        })),
        queue: [
            "info depth 10 multipv 2 score cp 0 pv d2d4",
            "bestmove d2d4",
        ]
        .map(str::to_owned)
        .into(),
        fen: String::new(),
        permit: None,
    };
    let (_tx, cancel) = cancel();
    assert_eq!(
        evaluate(
            &mut port,
            &core::fen(&shakmaty::Chess::default()),
            Mode::Time,
            100,
            1000,
            &cancel
        )
        .await
        .unwrap_err()
        .code,
        ReviewErrorCode::MissingEvaluation
    );
}

#[tokio::test]
async fn quiet_critical_move_refines_only_pair_and_flushes_before_failure() {
    let pgn = "1. a3 a6 2. h3 h6 3. f3 f6 4. g3 g6 5. Kf2 Kf7";
    for failure in [None, Some(13)] {
        let f = factory(FakeState {
            fail_at: failure,
            ..Default::default()
        });
        let repo = Arc::new(MemoryRepo::default());
        let mut pipeline = Pipeline::new(f.clone(), repo.clone());
        let (_tx, cancel) = cancel();
        let mut events = Vec::new();
        let review = pipeline
            .review(&config(pgn, AnalysisKind::Fast), None, &cancel, &mut |e| {
                events.push(e)
            })
            .await;
        if failure.is_none() {
            assert_eq!(review.unwrap().positions.len(), 11);
            let budgets: Vec<_> = events
                .iter()
                .filter_map(|e| {
                    if let Event::Progress { progress: p } = e {
                        if p.stage == "refinement" {
                            p.remaining_budget_ms
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(budgets, vec![4000, 2000, 0]);
            assert_eq!(f.state.lock().unwrap().searches, 13);
            assert!(
                f.state
                    .lock()
                    .unwrap()
                    .sent
                    .iter()
                    .all(|c| c != "go movetime 1800")
            );
        } else {
            let error = review.unwrap_err();
            assert_eq!(error.code, ReviewErrorCode::EngineExited);
            assert_eq!(error.operation, "fake");
            assert_eq!(error.message, "engine failed");
            let writes = repo.writes.lock().unwrap();
            assert_eq!(writes.iter().map(|(_, count)| count).sum::<usize>(), 12);
            assert!(writes.iter().all(|(value, _)| [180, 2000].contains(value)));
        }
        assert_eq!(f.state.lock().unwrap().stopped, 1);
    }
}
#[tokio::test]
async fn cache_failures_preserve_root_cause_and_discard_engine() {
    for read in [true, false] {
        let f = factory(FakeState::default());
        let repo = Arc::new(MemoryRepo {
            fail_read: read,
            fail_put: !read,
            ..Default::default()
        });
        let mut pipeline = Pipeline::new(f.clone(), repo);
        let (_tx, cancel) = cancel();
        let e = pipeline
            .review(
                &config("1. e4 e5", AnalysisKind::Manual),
                None,
                &cancel,
                &mut |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(e.code, ReviewErrorCode::Cache);
        assert_eq!(e.operation, if read { "lookup" } else { "put" });
        assert_eq!(
            e.message,
            if read {
                "cache read failed"
            } else {
                "cache write failed"
            }
        );
        assert_eq!(f.state.lock().unwrap().stopped, usize::from(!read));
    }
}
#[tokio::test]
async fn interruption_discards_stalled_search_before_next_owner_can_acquire() {
    let f = factory(FakeState {
        stall: true,
        ..Default::default()
    });
    let mut pipeline = Pipeline::new(f.clone(), Arc::new(MemoryRepo::default()));
    let fen = core::extract("1. e4").unwrap().fens[0].clone();
    let (close, cancel) = cancel();
    let started = f.state.clone();
    let cancel_task = tokio::spawn(async move {
        while started.lock().unwrap().searches == 0 {
            tokio::task::yield_now().await;
        }
        close.send_replace(true);
    });
    let e = pipeline
        .live(&request(&fen), &settings(), &cancel, &mut |_| {})
        .await
        .unwrap_err();
    cancel_task.await.unwrap();
    assert_eq!(e.code, ReviewErrorCode::Cancelled);
    assert_eq!(f.state.lock().unwrap().stopped, 1);
    assert_eq!(f.permit.available_permits(), 1);
    f.state.lock().unwrap().stall = false;
    let (_tx, fresh) = self::cancel();
    pipeline
        .live(&request(&fen), &settings(), &fresh, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(f.acquired.load(Ordering::SeqCst), 2);
    pipeline.discard().await;
}
#[tokio::test]
async fn cancelled_waiter_does_not_spawn_or_stop_another_owners_process() {
    let f = factory(FakeState::default());
    let (_tx, root) = cancel();
    let mut first = f.acquire(&root).await.unwrap();
    let (tx, second) = cancel();
    let pending = f.acquire(&second);
    tokio::pin!(pending);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), &mut pending)
            .await
            .is_err()
    );
    tx.send_replace(true);
    assert_eq!(
        pending.await.err().unwrap().code,
        ReviewErrorCode::Cancelled
    );
    assert_eq!(f.acquired.load(Ordering::SeqCst), 1);
    assert_eq!(f.state.lock().unwrap().stopped, 0);
    first.shutdown().await;
    assert_eq!(f.permit.available_permits(), 1);
}
#[tokio::test]
async fn live_retry_playback_and_source_classification() {
    let f = factory(FakeState {
        empty_once: true,
        ..Default::default()
    });
    let mut pipeline = Pipeline::new(f.clone(), Arc::new(MemoryRepo::default()));
    let (_tx, cancel) = cancel();
    let game = core::extract("1. e4").unwrap();
    let mut settings = settings();
    settings.fast_pass = true;
    settings.move_feedback_enabled = true;
    let mut request = request(&game.fens[1]);
    request.source_fen = Some(game.fens[0].clone());
    request.variation_node_id = Some("node".into());
    let mut events = Vec::new();
    pipeline
        .live(&request, &settings, &cancel, &mut |e| events.push(e))
        .await
        .unwrap();
    assert_eq!(f.state.lock().unwrap().searches, 2);
    assert_eq!(
        f.state
            .lock()
            .unwrap()
            .sent
            .iter()
            .filter(|c| *c == "go movetime 500")
            .count(),
        2
    );
    assert!(events.iter().any(|e|matches!(e,Event::LiveCompleted {analysis:a,..} if a.search.as_ref().unwrap().purpose=="playback")));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Classification { .. }))
    );
    settings.fast_pass = false;
    events.clear();
    pipeline
        .live(&request, &settings, &cancel, &mut |e| events.push(e))
        .await
        .unwrap();
    assert!(
        events
            .iter()
            .any(|e| matches!(e,Event::Classification {node_id,..} if node_id=="node"))
    );
    let classification = events
        .iter()
        .position(|event| matches!(event, Event::Classification { .. }))
        .unwrap();
    let completed = events
        .iter()
        .position(|event| matches!(event, Event::LiveCompleted { .. }))
        .unwrap();
    assert!(
        classification < completed,
        "completion must follow feedback classification"
    );
    pipeline.discard().await;
}
#[tokio::test]
async fn uci_timeout_mate_scores_and_latest_multipv() {
    assert_eq!(
        parse_info("info depth 10 score mate 0 pv").unwrap().cp,
        -100000
    );
    assert_eq!(
        parse_info("info depth 10 score mate -3 pv").unwrap().cp,
        -99997
    );
    assert!(parse_info("info string score cp 99").is_none());
    assert!(parse_info("info depth 12 score cp 90 lowerbound pv e2e4").is_none());
    assert!(parse_info("info depth 12 score cp 90 upperbound pv e2e4").is_none());
    let f = factory(FakeState {
        stall: true,
        ..Default::default()
    });
    let (_tx, cancel) = cancel();
    let mut p = f.acquire(&cancel).await.unwrap();
    let e = evaluate(
        p.as_mut(),
        &core::fen(&shakmaty::Chess::default()),
        Mode::Time,
        1,
        10,
        &cancel,
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ReviewErrorCode::EngineTimeout);
    p.shutdown().await;
}

#[test]
fn uci_rejects_invalid_scores_and_zero_multipv() {
    for line in [
        "info score mate -2147483648",
        "info score mate 100001",
        "info score mate -100001",
        "info score unknown 42",
        "info multipv 0 score cp 42",
    ] {
        assert!(parse_info(line).is_none(), "invalid UCI line: {line}");
    }
}

#[tokio::test]
async fn cancellation_interrupts_a_blocked_cache_lookup() {
    struct BlockedRepo(tokio::sync::Notify);
    impl Repository for BlockedRepo {
        fn lookup<'a>(
            &'a self,
            _: &'a [String],
            _: Mode,
            _: u32,
            _: u32,
        ) -> Task<'a, Result<Vec<Option<RawPosition>>>> {
            Box::pin(async move {
                self.0.notify_one();
                std::future::pending().await
            })
        }
        fn put<'a>(
            &'a self,
            _: &'a [RawPosition],
            _: Mode,
            _: u32,
            _: u32,
        ) -> Task<'a, Result<()>> {
            Box::pin(async { Ok(()) })
        }
        fn save<'a>(&'a self, _: &'a ReviewConfig, _: &'a ReviewResult) -> Task<'a, Result<()>> {
            Box::pin(async { Ok(()) })
        }
    }
    let f = factory(FakeState::default());
    let repo = Arc::new(BlockedRepo(tokio::sync::Notify::new()));
    let mut pipeline = Pipeline::new(f.clone(), repo.clone());
    let (closed, cancel) = cancel();
    let cancel_task = tokio::spawn(async move {
        repo.0.notified().await;
        closed.send_replace(true);
    });
    let fen = core::fen(&shakmaty::Chess::default());
    let error = tokio::time::timeout(
        Duration::from_secs(1),
        pipeline.live(&request(&fen), &settings(), &cancel, &mut |_| {}),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(error.code, ReviewErrorCode::Cancelled);
    cancel_task.await.unwrap();
    assert_eq!(f.acquired.load(Ordering::SeqCst), 0);
}

#[test]
fn malformed_pv_tokens_never_splice_disconnected_moves() {
    for bad in ["0000", "N@d5", "e9e5", "info", "quit"] {
        let line = parse_info(&format!("info depth 12 score cp 31 pv e2e4 {bad} e7e5")).unwrap();
        assert_eq!(line.pv, ["e2e4"], "token {bad}");
        let missing = parse_info(&format!("info depth 12 score cp 31 pv {bad} e2e4")).unwrap();
        assert!(missing.pv.is_empty(), "token {bad}");
    }
}

#[tokio::test]
async fn restricted_comparison_searches_the_given_roots_once_and_bypasses_the_cache() {
    let f = factory(FakeState::default());
    let repo = Arc::new(MemoryRepo::default());
    let mut pipeline = Pipeline::new(f.clone(), repo.clone());
    let (_tx, cancel) = cancel();
    let game = core::extract("1. e4").unwrap();
    let mut request = request(&game.fens[0]);
    request.search_moves = vec!["e2e4".into(), "d2d4".into(), "e2e3".into()];
    let mut events = Vec::new();
    pipeline
        .live(&request, &settings(), &cancel, &mut |e| events.push(e))
        .await
        .unwrap();
    let state = f.state.lock().unwrap();
    assert_eq!(state.searches, 1);
    assert!(
        state
            .sent
            .iter()
            .any(|c| c.starts_with("go movetime ") && c.ends_with(" searchmoves e2e4 d2d4 e2e3")),
        "{:?}",
        state.sent
    );
    assert!(
        state
            .sent
            .iter()
            .any(|c| c == "setoption name MultiPV value 3")
    );
    drop(state);
    assert!(repo.writes.lock().unwrap().is_empty());
    assert!(events.iter().any(|e| matches!(
        e,
        Event::LiveCompleted { analysis, .. }
            if analysis.search.as_ref().is_some_and(|s| s.purpose == "comparison" && s.multipv == 3)
    )));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Classification { .. }))
    );
}

#[tokio::test]
async fn restricted_comparison_rejects_malformed_moves() {
    let f = factory(FakeState::default());
    let mut pipeline = Pipeline::new(f.clone(), Arc::new(MemoryRepo::default()));
    let (_tx, cancel) = cancel();
    let game = core::extract("1. e4").unwrap();
    let mut request = request(&game.fens[0]);
    for moves in [vec!["e2e4; quit".into()], vec!["e2e4".into(); 6]] {
        request.search_moves = moves;
        assert!(
            pipeline
                .live(&request, &settings(), &cancel, &mut |_| {})
                .await
                .is_err()
        );
    }
    assert!(f.state.lock().unwrap().sent.is_empty());
}
