//! Regressions found by earlier Council reviews of the review state.
use super::review_analysis::prefer_incoming;
use super::*;
#[test]
fn classification_arriving_at_branch_origin_updates_its_visible_ancestor() {
    let mut state = State::fixture();
    for square in [52, 36, 12, 28] {
        state.click_square(square);
    }
    state.previous();
    for square in [10, 26] {
        state.click_square(square);
    }
    state.first();
    let id = state.variation_node_id().unwrap();
    state.apply_variation_classification(
        &id,
        engineroom_backend::review::types::Classification::Bom,
    );
    assert_eq!(
        state.displayed_classification(),
        Some(review_data::Classification::Good)
    );
    assert_eq!(
        state.variations().node(0, 1).class,
        Some(engineroom_backend::review::types::Classification::Bom)
    );
}
#[test]
fn mainline_repeated_fen_uses_its_ply_and_live_candidate_policy() {
    let mut state = State::fixture();
    let initial = state.game().positions()[0].clone();
    state.data_mut().game.replace_position(1, initial);
    let positions = &mut state.data_mut().real_result.as_mut().unwrap().positions;
    positions[1].fen = positions[0].fen.clone();
    positions[0].cp = 10;
    positions[1].cp = 42;
    positions[1].lines[0].cp = 42;
    state.data_mut().ply = 1;
    assert_eq!(state.position_analysis().unwrap().cp, 42);
    assert_eq!(state.candidates()[0].cp, 42);
    let mut live = state.real_result().as_ref().unwrap().positions[1].clone();
    live.depth += 1;
    live.cp = 99;
    live.lines[0].cp = 99;
    state
        .data_mut()
        .live_positions
        .insert(live.fen.clone(), live);
    assert_eq!(state.position_analysis().unwrap().cp, 99);
    assert_eq!(state.candidates()[0].cp, 99);
    let position = state.position().clone();
    state.data_mut().variations.root(1, position);
    state.data_mut().active_variation = Some(0);
    state.data_mut().live_positions.clear();
    assert_eq!(state.position_analysis().unwrap().cp, 42);
    assert_eq!(state.candidates()[0].cp, 42);
}

#[test]
fn classification_lookup_handles_non_sequential_results() {
    let mut state = State::fixture();
    let moves = &mut state.data_mut().real_result.as_mut().unwrap().moves;
    moves.swap(0, 1);
    assert_eq!(
        state.classification(1),
        Some(review_data::Classification::Book)
    );
    assert_eq!(state.classification(0), None);
    assert_eq!(state.classification(usize::MAX), None);
}
#[test]
fn playback_depth_does_not_hide_requested_candidate_lines() {
    use engineroom_backend::review::types::Search;
    let state = State::fixture();
    let mut full = state.real_result().as_ref().unwrap().positions[0].clone();
    assert!(full.lines.len() > 1);
    full.search = Some(Search {
        purpose: "refinement".into(),
        movetime_ms: 1000,
        multipv: 3,
    });
    let mut playback = full.clone();
    playback.lines.truncate(1);
    playback.depth += 5;
    playback.search = Some(Search {
        purpose: "playback".into(),
        movetime_ms: 500,
        multipv: 1,
    });
    assert!(prefer_live(&playback, &full));
    assert!(!prefer_live(&full, &playback));
}
#[test]
fn candidate_chances_come_from_the_same_analysis_as_the_lines() {
    let mut state = State::fixture();
    let original = state.real_result().as_ref().unwrap().positions[0].clone();
    let mut live = original.clone();
    live.lines.truncate(1);
    live.depth += 10;
    state
        .data_mut()
        .live_positions
        .insert(live.fen.clone(), live);
    let candidates = state.candidates();
    assert_eq!(candidates.len(), original.lines.len());
    assert_eq!(candidates[1].win_pct, original.lines[1].win_pct);
}
#[test]
fn live_error_pauses_playback_and_retains_the_failed_request_key() {
    let mut state = State::fixture();
    state.review.playing = true;
    state.data_mut().live_running = true;
    state.data_mut().live_key = Some("position:settings:true".into());
    state.stop_live_with_error("motor indisponível".into());
    assert!(!state.review.playing);
    assert!(!state.live_running());
    assert_eq!(
        state.data().live_key.as_deref(),
        Some("position:settings:false")
    );
    assert_eq!(state.live_error().as_deref(), Some("motor indisponível"));
}
#[test]
fn stronger_evaluations_and_variation_feedback_remain_separate() {
    use engineroom_backend::review::types::{Classification, Search};
    let mut state = State::fixture();
    let original = state.real_result().as_ref().unwrap().positions[0].clone();
    let mut weaker = original.clone();
    weaker.depth = original.depth.saturating_sub(1);
    weaker.cp = 999;
    state
        .data_mut()
        .live_positions
        .insert(weaker.fen.clone(), weaker);
    assert_eq!(state.position_analysis().unwrap().cp, original.cp);
    let mut playback = original.clone();
    playback.search = Some(Search {
        purpose: "playback".into(),
        movetime_ms: 500,
        multipv: 1,
    });
    assert!(!prefer_incoming(&original, &playback));
    state.click_square(52);
    state.click_square(36);
    let node = state
        .variation_node_id()
        .expect("variation move has identity");
    let index = state.active_variation().unwrap();
    state
        .data_mut()
        .variations
        .set_class(index, 1, Some(Classification::Bom));
    assert_eq!(
        state.displayed_classification(),
        Some(review_data::Classification::Good)
    );
    state.previous();
    assert!(state.variation_node_id().is_none());
    assert!(state.displayed_classification().is_none());
    state.next();
    assert_eq!(state.variation_node_id().as_deref(), Some(node.as_str()));
    assert_eq!(
        state.displayed_classification(),
        Some(review_data::Classification::Good)
    );
    state.previous();
    state.click_square(51); // d2
    state.click_square(35); // d4 replaces the old branch
    assert_ne!(state.variation_node_id().as_deref(), Some(node.as_str()));
    assert!(state.displayed_classification().is_none());
}
#[test]
fn selecting_and_closing_reviews_preserves_the_import_draft_and_current_task() {
    for page in [Page::History, Page::Settings] {
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace.active.unwrap();
        let draft = "[White \"Rascunho incompleto";
        state.import.pgn.replace_text(draft);
        state.navigate(Page::Home);
        state.activate_review(first);
        state.navigate(Page::Home);
        assert_eq!(
            state.import.pgn.text, draft,
            "session selection overwrote import draft"
        );
        state.activate_review(first);
        state.navigate(page);
        state.close_review(first);
        assert_eq!(state.page, page, "closing review stole the current task");
        assert!(state.workspace.active.is_none());
        assert_eq!(state.import.pgn.text, draft);
    }
}
#[test]
fn delayed_history_load_does_not_override_newer_session_or_navigation() {
    let mut state = crate::fixtures::workspace_scene();
    let first = state.workspace.reviews[0].key;
    let config = state.workspace.reviews[0].config.clone();
    state.navigate(Page::History);
    state.history_open(7, false);
    let old = state.history.load_id;
    state.activate_review(first);
    state.apply_history_load(old, Ok(Some(Box::new(config.clone()))), false);
    assert_eq!(state.workspace.active, Some(first));
    assert_eq!(state.workspace.reviews.len(), 2);
    state.navigate(Page::History);
    state.history_open(7, false);
    let old = state.history.load_id;
    state.history_open(8, false);
    let latest = state.history.load_id;
    state.apply_history_load(old, Err("old failure".into()), false);
    assert!(state.history.error.is_none());
    state.navigate(Page::Settings);
    state.apply_history_load(latest, Ok(Some(Box::new(config))), false);
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.workspace.reviews.len(), 2);
}
#[test]
fn frame_analysis_shares_one_resolution_with_position_and_candidate_policies() {
    let mut state = State::fixture();
    state.page = Page::Review;
    // Position policy prefers the deeper live result; candidate policy
    // prefers more lines. A live entry that is deeper but has fewer
    // lines splits the two views, and the frame must reflect both.
    let original = state.real_result().as_ref().unwrap().positions[0].clone();
    let mut live = original.clone();
    live.lines.truncate(1);
    live.depth += 10;
    live.cp = 777;
    state
        .data_mut()
        .live_positions
        .insert(live.fen.clone(), live.clone());
    let frame = FrameAnalysis::new(&state);
    assert_eq!(
        frame.position().unwrap().cp,
        777,
        "position prefers deeper live"
    );
    assert_eq!(
        frame.candidate().unwrap().cp,
        original.cp,
        "candidate prefers the fuller original lines"
    );
    assert_eq!(
        frame.candidate_previews(&state).len(),
        original.lines.len().min(state.preferences.lines)
    );
    assert_eq!(
        frame.candidate_roots(&state),
        state.candidate_roots(),
        "frame roots match the standalone resolution"
    );
    // Borrowed results are the very entries in the state, not copies.
    assert!(std::ptr::eq(
        frame.position().unwrap(),
        state.data().live_positions.get(&live.fen).unwrap()
    ));
}

#[test]
fn frame_last_move_comes_from_packed_moves_without_san_reparse() {
    let mut state = State::fixture();
    state.page = Page::Review;
    state.go_to(2);
    let expected = state.last_move();
    assert!(expected.is_some());
    let frame = FrameAnalysis::new(&state);
    assert_eq!(frame.last_move(), expected);
    // Corrupting the SAN text after parse must not change the highlight:
    // the packed move decoded at parse time is authoritative.
    let corrupt_at = state.ply() - 1;
    state.data_mut().game.moves[corrupt_at] = "not-a-move".into();
    assert_eq!(state.last_move(), expected);
    assert_eq!(FrameAnalysis::new(&state).last_move(), expected);
    // Castling highlight uses the king destination from the packed move.
    let mut castle = State::fixture();
    castle.page = Page::Review;
    castle.data_mut().game = crate::game::parse(
        "[Event \"x\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d4 exd4 6. cxd4 Bb4+ 7. Nc3 Nxe4 8. O-O Nxc3 *",
    )
    .expect("castle PGN is legal");
    castle.go_to(15); // after 8. O-O
    assert_eq!(
        castle.last_move(),
        Some((60, 62)),
        "e1 king to g1 display squares"
    );
    assert_eq!(
        castle.last_move(),
        Some(crate::review_data::packed_squares(
            castle.game().packed_move(14).unwrap()
        ))
    );
}

#[test]
fn cached_fen_matches_serialized_position_across_mainline_and_variations() {
    let mut state = State::fixture();
    for ply in 0..=state.game().moves.len() {
        state.go_to(ply);
        assert_eq!(
            state.current_fen(),
            engineroom_backend::review::core::fen(state.position()),
            "mainline ply {ply}"
        );
    }
    state.go_to(1);
    state.explore_candidate();
    let index = state.active_variation().expect("fixture has a candidate");
    for cursor in 0..state.variations()[index].len() {
        state.data_mut().variations[index].cursor = cursor;
        assert_eq!(
            state.current_fen(),
            engineroom_backend::review::core::fen(state.position()),
            "variation cursor {cursor}"
        );
    }
    let mut setup = State::fixture();
    setup.data_mut().game =
        crate::game::parse("[SetUp \"1\"]\n[FEN \"7k/P7/8/8/8/8/4K3/8 w - - 0 1\"]\n\n1. a8=Q+ *")
            .expect("FEN setup PGN");
    for ply in 0..=setup.game().moves.len() {
        setup.go_to(ply);
        assert_eq!(
            setup.current_fen(),
            engineroom_backend::review::core::fen(setup.position()),
            "FEN setup ply {ply}"
        );
    }
}
