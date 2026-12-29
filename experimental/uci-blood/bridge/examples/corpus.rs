//! End-to-end Rust wrapper on the same header corpus as compare.sh.
use engineroom_metrics::{Kind, Report, Samples};
use std::{fs, hint::black_box, time::Instant};
use uci_blood_bridge::{heap_allocs, parse_info};

fn main() {
    let sources = ["start", "multi", "mate", "terminal"]
        .map(|s| fs::read_to_string(format!("../fixtures/{s}.uci")).unwrap());
    let lines: Vec<_> = sources
        .iter()
        .flat_map(|s| s.lines())
        .filter(|l| l.starts_with("info ") && l.contains(" score "))
        .map(str::as_bytes)
        .collect();
    assert!(!lines.is_empty());
    let mut times = Samples::default();
    let mut counts = Samples::default();
    for _ in 0..6 {
        for i in 0..105 {
            let before = heap_allocs();
            let start = Instant::now();
            for j in 0..4096 {
                black_box(parse_info(lines[j % lines.len()]).unwrap());
            }
            let ns = start.elapsed().as_nanos() as u64;
            let n = heap_allocs() - before;
            if i >= 5 {
                times.push(ns);
                counts.push(n);
            }
        }
    }
    let report = Report::from_env("uci-blood");
    let case = format!("bridge_{}", std::env::var("UCI_BRIDGE_LINK").unwrap());
    let s = times.summary();
    report.summary(&case, "batch_4096", "ns", Kind::Timing, &s);
    report.summary(
        &case,
        "heap_allocs_4096",
        "allocs",
        Kind::Count,
        &counts.summary(),
    );
    println!(
        "{case} {} headers p50 {:.2} ns/line, {:.3} Blood allocations/line",
        lines.len(),
        s.p50 as f64 / 4096.,
        counts.summary().p50 as f64 / 4096.
    );
}
