//! Time, Blood heap allocations and process memory per call through the C ABI.
use std::{hint::black_box, time::Instant};
use uci_blood_bridge::*;

const BATCH: usize = 4096;

fn rss_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmRSS")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

fn measure(name: &str, line: &str, call: impl Fn(&[u8])) {
    let line = line.as_bytes();
    let mut samples = Vec::with_capacity(105);
    for _ in 0..105 {
        let start = Instant::now();
        for _ in 0..BATCH {
            call(black_box(line));
        }
        samples.push(start.elapsed().as_nanos() as f64 / BATCH as f64);
    }
    let samples = &mut samples[5..];
    samples.sort_by(f64::total_cmp);
    let before = heap_allocs();
    for _ in 0..BATCH {
        call(black_box(line));
    }
    let allocs = (heap_allocs() - before) as f64 / BATCH as f64;
    println!(
        "{name:<14} {:>3} bytes  p50 {:>6.1} ns  p95 {:>6.1} ns  {allocs} Blood allocs/call",
        line.len(),
        samples[49],
        samples[94]
    );
}

fn main() {
    let info = |l: &[u8]| {
        let _ = black_box(parse_info(l));
    };
    let head = "info depth 20 seldepth 28 multipv 1 score cp 31 nodes 1234567 nps 1500000 hashfull 412 tbhits 0 time 823 pv";
    measure("info", &format!("{head}{}", " e2e4 e7e5".repeat(8)), info);
    measure(
        "info long pv",
        &format!("{head}{}", " e2e4 e7e5".repeat(100)),
        info,
    );
    measure("info rejected", "id name x", info);
    measure("bestmove", "bestmove e2e4 ponder e7e5", |l| {
        let _ = black_box(parse_bestmove(l));
    });
    measure("bestmove short", "bestmove e2e4", |l| {
        let _ = black_box(parse_bestmove(l));
    });

    let line = format!("{head}{}", " e2e4 e7e5".repeat(100));
    let before = rss_kib();
    for _ in 0..2_000_000 {
        info(black_box(line.as_bytes()));
    }
    let growth = rss_kib().saturating_sub(before);
    println!("RSS growth after 2M calls: {growth} KiB");
    assert!(growth < 4096, "memory grows with calls");
}
