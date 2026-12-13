//! Session selection only. No engine, checkpoint I/O or Rune rendering.
use super::{Page, fixtures, game};
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "opt-in workspace selection benchmark"]
fn workspace_switch_bench() {
    for count in [2, 5, 10, 20] {
        let mut state = fixtures::workspace_scene();
        for i in 2..count {
            state.navigate(Page::Home);
            state
                .import
                .pgn
                .replace_text(game::DEMO_PGN.replace("Jogador de brancas", &format!("White {i}")));
            state.prepare();
            state.start_review();
        }
        let keys: Vec<_> = state
            .workspace
            .reviews
            .iter()
            .map(|entry| entry.key)
            .collect();
        assert_eq!(keys.len(), count);
        let mut allocations = Vec::new();
        for &key in &keys {
            state.activate_review(key);
            assert!(!state.game().moves.is_empty());
            allocations.push(state.game().moves.as_ptr());
        }
        let switches = 100_000;
        let start = Instant::now();
        for key in keys.iter().copied().cycle().take(switches) {
            state.activate_review(black_box(key));
            black_box(&state);
        }
        let elapsed = start.elapsed();
        for (&key, ptr) in keys.iter().zip(allocations) {
            state.activate_review(key);
            assert_eq!(state.game().moves.as_ptr(), ptr);
        }
        eprintln!("{count} reviews, {switches} switches: {elapsed:?}");
    }
}

#[test]
#[ignore = "opt-in play selection benchmark"]
fn play_switch_bench() {
    for count in [2, 5, 10, 20] {
        let mut state = fixtures::play_scene(count);
        let keys: Vec<_> = state.play.sessions.iter().map(|entry| entry.key).collect();
        assert_eq!(keys.len(), count);
        let switches = 100_000;
        let start = Instant::now();
        for key in keys.iter().copied().cycle().take(switches) {
            state.activate_play(black_box(key));
            black_box(state.displayed_game().moves.len());
        }
        let elapsed = start.elapsed();
        eprintln!("{count} matches, {switches} switches: {elapsed:?}");
    }
}

#[test]
#[ignore = "opt-in mixed review/play selection benchmark"]
fn mixed_switch_bench() {
    let mut state = fixtures::play_scene(10);
    for i in 0..10 {
        state.navigate(Page::Home);
        state
            .import
            .pgn
            .replace_text(game::DEMO_PGN.replace("Jogador de brancas", &format!("White {i}")));
        state.prepare();
        state.start_review();
    }
    let reviews: Vec<_> = state
        .workspace
        .reviews
        .iter()
        .map(|entry| entry.key)
        .collect();
    let plays: Vec<_> = state.play.sessions.iter().map(|entry| entry.key).collect();
    let switches = 100_000;
    let start = Instant::now();
    for (review, play) in reviews
        .iter()
        .copied()
        .cycle()
        .zip(plays.iter().copied().cycle())
        .take(switches / 2)
    {
        state.activate_review(black_box(review));
        black_box(state.displayed_game().moves.len());
        state.activate_play(black_box(play));
        black_box(state.displayed_game().moves.len());
    }
    eprintln!(
        "10 reviews + 10 matches, {switches} switches: {:?}",
        start.elapsed()
    );
}
