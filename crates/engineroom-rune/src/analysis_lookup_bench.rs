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
                .map(|m| m.uci)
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
    state.data_mut().game = crate::game::parse(BENCH_GAME).expect("legal bench PGN");
    state.data_mut().ply = 32;
    state.data_mut().real_result = Some(review);

    // A variation with cursor > 0 makes current_mainline_ply() return None so the
    // FEN lookup scans the positions vector, as it does for branch moves.
    let start = state.game().positions()[0].clone();
    let variation = state.data_mut().variations.root(0, start);
    let sans: Vec<String> = state.game().moves[..state.ply()].to_vec();
    for san in &sans {
        let mv = san
            .parse::<SanPlus>()
            .expect("legal SAN")
            .san
            .to_move(&state.variations().current(variation).position)
            .expect("legal move");
        state.data_mut().variations.append(variation, mv);
    }

    state.data_mut().active_variation = Some(0);
    state.page = Page::Review;

    assert_eq!(state.candidates()[0].moves.len(), 8);
    for _ in 0..200 {
        black_box(state.position_analysis().map(|a| a.cp));
        black_box(state.candidate_roots().len());
        black_box(state.candidate_previews().len());
    }

    bench_time("bench:position_id", N, || {
        black_box(state.data().position_id());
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
    bench_time("bench:frame_analysis", N, || {
        let frame = FrameAnalysis::new(&state);
        black_box(frame.position().map(|a| a.cp));
        black_box(frame.candidate_roots(&state).len());
        black_box(frame.candidate_previews(&state).len());
        black_box(frame.last_move());
    });
    bench_time("bench:frame_shared_only", N, || {
        // One resolution shared by readout/meter/board/panel consumers.
        let frame = FrameAnalysis::new(&state);
        black_box(frame.position().map(|a| a.cp));
        black_box(frame.candidate_roots(&state).len());
        black_box(frame.last_move());
    });
}

#[test]
#[ignore = "paired Strobe workload for branching and session snapshots"]
fn variation_branch_bench() {
    use shakmaty::Position;
    let mut state = State::fixture();
    state.page = Page::Review;
    state.data_mut().game = crate::game::parse(BENCH_GAME).unwrap();
    state.data_mut().ply = 0;
    for _ in 0..100 {
        state.data_mut().variations.clear();
        state.data_mut().active_variation = None;
        for san in state.game().moves.clone() {
            let m = san
                .parse::<shakmaty::san::SanPlus>()
                .unwrap()
                .san
                .to_move(state.position())
                .unwrap();
            state.play_exploration_move(m);
        }
        for _ in 0..256 {
            state.data_mut().active_variation = Some(0);
            state.data_mut().variations[0].cursor = 32;
            let m = state.position().legal_moves()[0];
            state.play_exploration_move(m);
        }
        assert_eq!(state.variations().len(), 257);
        black_box(state.variations().clone());
    }
}
