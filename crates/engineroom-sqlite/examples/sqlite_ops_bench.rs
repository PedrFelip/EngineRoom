//! Micro-benchmark of `SqliteRepository` per-operation cost on a real file.
//!
//! Run with `cargo run --release --locked -p engineroom-sqlite --example sqlite_ops_bench`.
//! Mirrors the review access patterns: one bulk lookup per game, batched puts,
//! and single-position lookups/puts during live navigation.

use engineroom_application::review::{core, repository::Repository, types::RawPosition};
use engineroom_sqlite::{db::mode::Mode, review::repository::SqliteRepository};
use shakmaty::{Chess, Position};
use std::{sync::Arc, time::Instant};

fn positions(count: usize) -> Vec<RawPosition> {
    let mut pos = Chess::default();
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let fen = core::fen(&pos);
        let mut raw = core::terminal_raw(&fen, (i as i32 % 50) - 25);
        raw.depth = 20;
        let moves = pos.legal_moves();
        if let Some(line) = raw.lines.first_mut() {
            line.depth = Some(20);
            line.pv = moves
                .first()
                .map(|m| {
                    vec![
                        m.to_uci(shakmaty::CastlingMode::Standard)
                            .to_string()
                            .parse()
                            .unwrap(),
                    ]
                })
                .unwrap_or_default();
        }
        out.push(raw);
        if moves.is_empty() {
            pos = Chess::default();
        } else {
            pos = pos.play(moves[(i * 7 + 3) % moves.len()]).unwrap();
        }
    }
    out
}

async fn time<F, Fut>(label: &str, iterations: usize, mut op: F)
where
    F: FnMut(usize) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    for i in 0..iterations.min(20) {
        op(i).await;
    }
    let start = Instant::now();
    for i in 0..iterations {
        op(i).await;
    }
    let per = start.elapsed().as_secs_f64() * 1e6 / iterations as f64;
    println!("{label:<36} {per:>10.1} µs/op  ({iterations} ops)");
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    // BENCH_DIR selects the filesystem (the default temp dir may be tmpfs).
    let dir = match std::env::var_os("BENCH_DIR") {
        Some(base) => tempfile::tempdir_in(base).unwrap(),
        None => tempfile::tempdir().unwrap(),
    };
    println!("database dir: {}", dir.path().display());
    let repo = Arc::new(SqliteRepository::new(dir.path().join("bench.db")));
    let raws = positions(80);
    let fens: Vec<String> = raws.iter().map(|r| r.fen.clone()).collect();
    repo.put(&raws, Mode::Depth, 20, 1).await.unwrap();

    time("lookup 1 fen (hit)", 2000, |i| {
        let repo = repo.clone();
        let fen = fens[i % fens.len()].clone();
        async move {
            let hit = repo.lookup(&[fen], Mode::Depth, 20, 1).await.unwrap();
            assert!(hit[0].is_some());
        }
    })
    .await;
    time("lookup 80 fens (bulk, game)", 500, |_| {
        let repo = repo.clone();
        let fens = fens.clone();
        async move {
            repo.lookup(&fens, Mode::Depth, 20, 1).await.unwrap();
        }
    })
    .await;
    time("put 1 position", 1000, |i| {
        let repo = repo.clone();
        let raw = raws[i % raws.len()].clone();
        async move {
            repo.put(&[raw], Mode::Time, 1000 + i as u32, 1)
                .await
                .unwrap();
        }
    })
    .await;
    time("put 80 positions (batch)", 200, |i| {
        let repo = repo.clone();
        let raws = raws.clone();
        async move {
            repo.put(&raws, Mode::Time, 50_000 + i as u32, 1)
                .await
                .unwrap();
        }
    })
    .await;
    time("list_games(50)", 1000, |_| {
        let repo = repo.clone();
        async move {
            repo.list_games(50, None, Default::default()).await.unwrap();
        }
    })
    .await;
    time("8 concurrent lookups 1 fen", 500, |i| {
        let repo = repo.clone();
        let fens = fens.clone();
        async move {
            let tasks: Vec<_> = (0..8)
                .map(|k| {
                    let repo = repo.clone();
                    let fen = fens[(i * 8 + k) % fens.len()].clone();
                    tokio::spawn(async move {
                        repo.lookup(&[fen], Mode::Depth, 20, 1).await.unwrap();
                    })
                })
                .collect();
            for t in tasks {
                t.await.unwrap();
            }
        }
    })
    .await;
    // Interleaved reads and writes, as during a live review.
    time("mixed: 4 lookups + 1 put concurrently", 300, |i| {
        let repo = repo.clone();
        let fens = fens.clone();
        let raw = raws[i % raws.len()].clone();
        async move {
            let mut tasks: Vec<_> = (0..4)
                .map(|k| {
                    let repo = repo.clone();
                    let fen = fens[(i * 4 + k) % fens.len()].clone();
                    tokio::spawn(async move {
                        repo.lookup(&[fen], Mode::Depth, 20, 1).await.unwrap();
                    })
                })
                .collect();
            let writer = repo.clone();
            tasks.push(tokio::spawn(async move {
                writer
                    .put(&[raw], Mode::Time, 100_000 + i as u32, 1)
                    .await
                    .unwrap();
            }));
            for t in tasks {
                t.await.unwrap();
            }
        }
    })
    .await;
}
