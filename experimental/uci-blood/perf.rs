use engineroom_metrics::{Kind, Report, Samples, alloc};
use std::{fs, hint::black_box, process::Command, time::Instant};

include!(concat!(env!("OUT_DIR"), "/header.rs"));

#[global_allocator]
static ALLOC: alloc::CountingAlloc = alloc::CountingAlloc;

const BATCH: usize = 4096;

fn rust_batch(lines: &[&str], parse: impl Fn(&str) -> Option<InfoHeader>) -> (u64, u64) {
    let before = alloc::thread_counts();
    let start = Instant::now();
    for i in 0..BATCH {
        let h = parse(lines[i % lines.len()]).unwrap();
        black_box(h.depth);
        black_box(h.multipv);
        black_box(h.cp);
        black_box(h.exact);
        black_box(h.time_ms);
        black_box(h.nodes);
        black_box(h.pv);
        black_box(h.first_move_end);
    }
    let elapsed = start.elapsed().as_nanos() as u64;
    (elapsed, alloc::thread_counts().since(before).allocs)
}

fn report_time(report: &Report, case: &str, sample: &Samples) {
    let s = sample.summary();
    report.summary(case, "batch_4096", "ns", Kind::Timing, &s);
    println!(
        "{case} ns/line p50 {:.2} p95 {:.2} p99 {:.2} throughput {:.2} M lines/s",
        s.p50 as f64 / BATCH as f64,
        s.p95 as f64 / BATCH as f64,
        s.p99 as f64 / BATCH as f64,
        1000.0 * BATCH as f64 / s.p50 as f64
    );
}

fn main() {
    assert!(alloc::installed());
    std::env::set_current_dir(env!("CARGO_MANIFEST_DIR")).unwrap();
    fs::create_dir_all("target").unwrap();
    let exe = "target/uci-bench";
    assert!(
        Command::new("blood")
            .args(["build", "uci.main", "--release", "--opt", "3", "-o", exe])
            .status()
            .unwrap()
            .success()
    );
    let corpus = ["start", "multi", "mate", "terminal"]
        .map(|name| fs::read_to_string(format!("fixtures/{name}.uci")).unwrap());
    let lines: Vec<_> = corpus
        .iter()
        .flat_map(|s| s.lines())
        .filter(|l| l.starts_with("info ") && l.contains(" score "))
        .collect();
    let moves: Vec<_> = corpus
        .iter()
        .flat_map(|s| s.lines())
        .filter(|l| l.starts_with("bestmove "))
        .collect();
    assert!(!lines.is_empty() && !moves.is_empty());
    println!("{} scored headers, {} best moves", lines.len(), moves.len());
    let headers_path = "target/headers.txt";
    let moves_path = "target/moves.txt";
    fs::write(headers_path, lines.join("\n")).unwrap();
    fs::write(moves_path, moves.join("\n")).unwrap();
    let report = Report::from_env("uci-blood");
    let mut blood: [Samples; 4] = std::array::from_fn(|_| Samples::default());
    for line in &lines {
        let a = parse_info_header(line).unwrap();
        let b = baseline_header(line).unwrap();
        let fields = |h: InfoHeader| {
            (
                h.depth,
                h.multipv,
                h.cp,
                h.exact,
                h.time_ms,
                h.nodes,
                h.pv,
                h.first_move_end,
            )
        };
        assert_eq!(fields(a), fields(b));
    }
    let mut rust = Samples::default();
    let mut baseline = Samples::default();
    let mut baseline_counts = Samples::default();
    let mut counts = Samples::default();
    // Alternate execution order to reduce drift across runs.
    for round in 0..6 {
        for step in 0..3 {
            let variant = (round + step) % 3;
            if variant == 0 {
                let output = Command::new(exe)
                    .args([headers_path, moves_path])
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                let rows = std::str::from_utf8(&output.stdout).unwrap();
                assert_eq!(rows.lines().count(), 200);
                for (i, row) in rows.lines().enumerate() {
                    let mut values = row.split_whitespace().map(|x| x.parse::<u64>().unwrap());
                    let case = i / 100;
                    blood[case].push(values.next().unwrap());
                    blood[case + 2].push(values.next().unwrap());
                    assert!(values.next().is_none());
                }
            } else {
                let (times, allocations) = if variant == 1 {
                    (&mut rust, &mut counts)
                } else {
                    (&mut baseline, &mut baseline_counts)
                };
                for i in 0..105 {
                    let (ns, n) = if variant == 1 {
                        rust_batch(&lines, parse_info_header)
                    } else {
                        rust_batch(&lines, baseline_header)
                    };
                    if i >= 5 {
                        times.push(ns);
                        allocations.push(n);
                    }
                }
            }
        }
        let median = |samples: &Samples| {
            let mut batch = Samples::default();
            for &ns in &samples.as_slice()[round * 100..] {
                batch.push(ns);
            }
            batch.summary().p50 as f64 / BATCH as f64
        };
        let (b, r, a) = (median(&blood[0]), median(&rust), median(&baseline));
        println!(
            "round {} ns/line Blood {b:.2} Rust {r:.2} Baseline {a:.2} Blood/Rust {:.3}",
            round + 1,
            b / r
        );
    }
    report_time(&report, "rust_header", &rust);
    report_time(&report, "rust_unicode_baseline", &baseline);
    report_time(&report, "blood_header", &blood[0]);
    report_time(&report, "blood_bestmove", &blood[1]);
    for (case, metric, sample) in [
        ("rust_header", "heap_allocs_4096", &counts),
        (
            "rust_unicode_baseline",
            "heap_allocs_4096",
            &baseline_counts,
        ),
        ("blood_header", "heap_allocs_4096", &blood[2]),
        ("blood_bestmove", "heap_allocs_4096", &blood[3]),
    ] {
        let s = sample.summary();
        report.summary(case, metric, "allocs", Kind::Count, &s);
        assert_eq!(s.max, 0, "{case} allocated during parsing");
    }
}
