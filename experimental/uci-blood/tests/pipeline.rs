//! Replay captured Stockfish output without a process, disk or network in the timed loop.
use engineroom_application::{
    db::mode::Mode,
    review::{
        engine::{self, Cancellation, EnginePort, SearchCheckpoints, Task},
        types::{RawPosition, Result},
    },
};
use engineroom_metrics::{Kind, Report, Samples, alloc};
use std::{hint::black_box, time::Instant};
use tokio::sync::watch;

#[global_allocator]
static ALLOC: alloc::CountingAlloc = alloc::CountingAlloc;

const FEN: &str = "rnbqkbnr/pp2pppp/3p4/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 3";
const OUTPUT: &str = include_str!("../fixtures/multi.uci");

struct Replay(std::str::Lines<'static>);
impl EnginePort for Replay {
    fn send<'a>(&'a mut self, _: &'a str) -> Task<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn next(&mut self) -> Task<'_, Result<String>> {
        Box::pin(async { Ok(self.0.next().expect("missing bestmove").to_owned()) })
    }
    fn shutdown(&mut self) -> Task<'_, ()> {
        Box::pin(async {})
    }
}

async fn run(cancel: &Cancellation, observed: bool) -> RawPosition {
    let mut port = Replay(OUTPUT.lines());
    if observed {
        let (tx, _rx) = SearchCheckpoints::channel(4);
        engine::evaluate_with_checkpoints(&mut port, FEN, None, 100, 1000, cancel, tx)
            .await
            .unwrap()
    } else {
        engine::evaluate(&mut port, FEN, Mode::Time, 100, 1000, cancel)
            .await
            .unwrap()
    }
}

#[test]
fn multipv_final_result_is_identical() {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            let (_tx, closed) = watch::channel(false);
            let cancel = Cancellation {
                closed,
                revision: None,
            };
            let raw = run(&cancel, false).await;
            assert_eq!(raw.lines.len(), 4);
            assert_eq!(
                serde_json::to_value(raw).unwrap(),
                serde_json::to_value(run(&cancel, true).await).unwrap()
            );
        });
}

#[test]
#[ignore = "release benchmark, run with --ignored --nocapture"]
fn multipv_metrics() {
    assert!(alloc::installed());
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            let (_tx, closed) = watch::channel(false);
            let cancel = Cancellation {
                closed,
                revision: None,
            };
            let report = Report::from_env("uci-pipeline");
            let mut samples: [[Samples; 3]; 2] = Default::default();
            for round in 0..105 {
                for step in 0..2 {
                    let i = (round + step) % 2;
                    let before = alloc::thread_counts();
                    let start = Instant::now();
                    for _ in 0..64 {
                        black_box(run(&cancel, i == 1).await);
                    }
                    let ns = start.elapsed().as_nanos() as u64;
                    let delta = alloc::thread_counts().since(before);
                    if round >= 5 {
                        for (s, n) in samples[i].iter_mut().zip([ns, delta.allocs, delta.bytes]) {
                            s.push(n / 64);
                        }
                    }
                }
            }
            for (name, metrics) in ["final_only", "with_checkpoints"].into_iter().zip(samples) {
                for ((metric, unit, kind), values) in [
                    ("search", "ns", Kind::Timing),
                    ("allocations", "count", Kind::Count),
                    ("allocated", "bytes", Kind::Memory),
                ]
                .into_iter()
                .zip(metrics)
                {
                    report.summary(name, metric, unit, kind, &values.summary());
                }
            }
        });
}
