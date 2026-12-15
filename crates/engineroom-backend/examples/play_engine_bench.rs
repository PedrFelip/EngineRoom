//! Real Stockfish latency of Play requests with and without engine reuse.
//!
//! Run with `ENGINE_ROOM_STOCKFISH=<path> cargo run --release --locked -p
//! engineroom-backend --example play_engine_bench`. Each request performs
//! the same UCI exchange as an opponent move (`movetime 1000`) or a
//! training-aid score (`movetime 250`) and then shuts its port down.
use engineroom_backend::{
    host::adapters::NativeEngineFactory,
    review::{
        engine::{self, Cancellation, EngineFactory},
        standby::Standby,
    },
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

async fn request(factory: &dyn EngineFactory, cancel: &Cancellation, movetime: u32) {
    let mut port = factory.acquire(cancel).await.expect("acquire engine");
    let port_ref = port.as_mut();
    engine::ask(port_ref, "uci", "uciok", 10_000, cancel)
        .await
        .unwrap();
    for command in [
        "setoption name Threads value 1",
        "setoption name Hash value 32",
        "setoption name MultiPV value 1",
        "setoption name UCI_LimitStrength value true",
        "setoption name UCI_Elo value 1500",
        "ucinewgame",
    ] {
        engine::send(port_ref, command, cancel).await.unwrap();
    }
    engine::ask(port_ref, "isready", "readyok", 10_000, cancel)
        .await
        .unwrap();
    engine::send(port_ref, "position startpos moves e2e4 e7e5", cancel)
        .await
        .unwrap();
    engine::send(port_ref, &format!("go movetime {movetime}"), cancel)
        .await
        .unwrap();
    while !port_ref.next().await.unwrap().starts_with("bestmove ") {}
    port.shutdown().await;
}

async fn measure(label: &str, factory: &dyn EngineFactory, movetime: u32, count: u32) {
    let (_tx, closed) = tokio::sync::watch::channel(false);
    let cancel = Cancellation {
        closed,
        revision: None,
    };
    request(factory, &cancel, movetime).await;
    let start = Instant::now();
    for _ in 0..count {
        request(factory, &cancel, movetime).await;
    }
    let per = start.elapsed().as_secs_f64() * 1000.0 / f64::from(count);
    println!(
        "{label:<28} movetime {movetime:>4} ms: {per:>7.1} ms/request (overhead {:>6.1} ms)",
        per - f64::from(movetime)
    );
}

#[tokio::main]
async fn main() {
    let path = std::env::var_os("ENGINE_ROOM_STOCKFISH").expect("set ENGINE_ROOM_STOCKFISH");
    let native: Arc<dyn EngineFactory> = Arc::new(NativeEngineFactory::new(path.into()));
    let standby = Standby::new(native.clone(), Duration::from_secs(60));
    let reusing = standby.reusing();
    for movetime in [1000, 250] {
        measure("new process per request", native.as_ref(), movetime, 8).await;
        measure("reused process", reusing.as_ref(), movetime, 8).await;
    }
    standby.close().await;
}
