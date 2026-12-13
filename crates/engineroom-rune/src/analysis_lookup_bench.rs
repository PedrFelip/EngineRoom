//! Opt-in micro-benchmark for the analysis lookup path used by review frames.
use super::*;
use std::hint::black_box;
use std::time::Instant;

const BENCH_GAME: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/perf/data/immortal.pgn"
));

fn bench_time<F: FnMut()>(label: &str, n: u32, mut f: F) {
    let start = Instant::now();
    for _ in 0..n {
        f();
    }
    let elapsed = start.elapsed();
    println!(
        "{label}: {n} iters, {elapsed:?} total, {:?}/iter",
        elapsed / n
    );
}

#[test]
#[ignore = "opt-in analysis lookup benchmark"]
fn analysis_lookup_bench() {
    use engineroom_backend::review::{
        core,
        types::{RawLine, RawPosition},
    };
    use shakmaty::san::SanPlus;

    const N: u32 = 20_000;

    let core_game = core::extract(BENCH_GAME).expect("legal bench PGN");
    let raw: Vec<RawPosition> = core_game
        .positions
        .iter()
        .enumerate()
        .map(|(ply, _)| {
            let ply_cp = i32::try_from(ply).expect("bench ply fits in i32");
            let pv: Vec<_> = core_game.moves[ply..]
                .iter()
                .take(8)
                .map(|m| m.uci.clone())
                .collect();
            let lines = (0_u32..3)
                .map(|i| RawLine {
                    unstable: false,
                    multipv: i + 1,
                    cp: ply_cp - i.cast_signed() * 10,
                    pv: pv.clone(),
                    san: None,
                    depth: Some(18),
                })
                .collect();
            RawPosition {
                fen: core_game.fens[ply].clone(),
                cp: ply_cp,
                depth: 18,
                pv,
                lines,
            }
        })
        .collect();
    let review = core::build(&core_game, &raw).expect("bench review builds");

    let mut state = State::fixture();
    state.game = crate::game::parse(BENCH_GAME).expect("legal bench PGN");
    state.ply = 32;
    state.real_result = Some(review);

    // A variation with cursor > 0 makes current_mainline_ply() return None so the
    // FEN lookup scans the positions vector, as it does for branch moves.
    let mut variation = crate::variation::Variation::new(0, state.game.positions()[0].clone());
    for san in &state.game.moves[..state.ply] {
        let mv = san
            .parse::<SanPlus>()
            .expect("legal SAN")
            .san
            .to_move(variation.position())
            .expect("legal move");
        variation.append(mv);
    }
    state.variations.push(variation);
    state.active_variation = Some(0);

    assert_eq!(state.candidates()[0].moves.len(), 8);
    for _ in 0..200 {
        black_box(state.position_analysis().map(|a| a.cp));
        black_box(state.candidate_roots().len());
        black_box(state.candidate_previews().len());
    }

    bench_time("bench:current_fen", N, || {
        black_box(state.current_fen());
    });
    bench_time("bench:position_analysis", N, || {
        black_box(state.position_analysis().map(|a| a.cp));
    });
    bench_time("bench:candidate_roots", N, || {
        black_box(state.candidate_roots().len());
    });
    bench_time("bench:candidate_previews", N, || {
        black_box(state.candidate_previews().len());
    });
    bench_time("analysis_lookup_bench", N, || {
        black_box(state.position_analysis().map(|a| a.cp));
        black_box(state.candidate_roots().len());
        black_box(state.candidate_previews().len());
    });
}

#[test]
#[ignore = "paired Strobe workload for branching and session snapshots"]
fn variation_branch_bench() {
    use shakmaty::Position;
    let mut state = State::fixture();
    state.page = Page::Review;
    state.game = crate::game::parse(BENCH_GAME).unwrap();
    state.ply = 0;
    for _ in 0..100 {
        state.variations.clear();
        state.active_variation = None;
        for san in state.game.moves.clone() {
            let m = san
                .parse::<shakmaty::san::SanPlus>()
                .unwrap()
                .san
                .to_move(state.position())
                .unwrap();
            state.play_exploration_move(m);
        }
        for _ in 0..256 {
            state.active_variation = Some(0);
            state.variations[0].cursor = 32;
            let m = state.position().legal_moves()[0];
            state.play_exploration_move(m);
        }
        assert_eq!(state.variations.len(), 257);
        black_box(state.variations.clone());
    }
}
