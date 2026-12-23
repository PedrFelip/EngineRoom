use engineroom_metrics::{Kind, Report, Samples};
use std::process::Command;

fn main() {
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).unwrap();
    std::fs::create_dir_all("target").unwrap();
    let exe = "target/uci-bench";
    assert!(
        Command::new("blood")
            .args(["build", "uci.main", "-o", exe])
            .status()
            .unwrap()
            .success()
    );
    let output = Command::new(exe).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut samples = [Samples::default(), Samples::default(), Samples::default()];
    for row in std::str::from_utf8(&output.stdout).unwrap().lines() {
        let mut values = row.split_whitespace().map(|x| x.parse::<u64>().unwrap());
        for sample in &mut samples {
            sample.push(values.next().unwrap());
        }
        assert!(values.next().is_none());
    }
    assert_eq!(samples[0].len(), 100);
    let report = Report::from_env("uci-blood");
    for (case, sample) in ["info", "bestmove"].into_iter().zip(&samples) {
        let s = sample.summary();
        report.summary(case, "batch_4096", "ns", Kind::Timing, &s);
        println!(
            "{case} ns/line p50 {:.2} p95 {:.2} p99 {:.2}",
            s.p50 as f64 / 4096.,
            s.p95 as f64 / 4096.,
            s.p99 as f64 / 4096.
        );
    }
    let allocs = samples[2].summary();
    report.summary(
        "combined",
        "heap_allocs_8192",
        "allocs",
        Kind::Count,
        &allocs,
    );
    println!(
        "Max Blood heap allocations per paired batch: {}",
        allocs.max
    );
    assert_eq!(allocs.max, 0, "Blood parser allocated during measurement");
}
