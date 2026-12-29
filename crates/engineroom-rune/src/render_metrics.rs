//! Opt-in render harness: real Rune runtime, headless, CPU side of each frame.
//!
//! Every case builds a deterministic state (generated legal games, a complete
//! fixture review, synthetic history pages), drives the same interactions as a
//! user and records, per frame, the wall time of `Runtime::frame`, the
//! allocations and bytes requested by this thread, plus the element count and
//! the process peak of live bytes over the case. Records go to
//! `ENGINE_ROOM_METRICS_OUT` (see `engineroom-metrics`) for
//! `scripts/perf_compare.py`.
//!
//! Run in release with one test thread so cases never share the allocator
//! window:
//!
//! ```sh
//! ENGINE_ROOM_METRICS_OUT=metrics.jsonl cargo test --release --locked \
//!   -p engineroom-rune render_metrics -- --ignored --test-threads=1
//! ```
use crate::{
    fixtures, spec,
    state::{Page, ReviewTab, State},
};
use engineroom_backend::db::{games::GameSummary, mode::Mode};
use engineroom_metrics::{Kind, Report, Samples, alloc};
use rune::{Env, Key, KeyEvent, Runtime};
use std::time::Instant;

const VIEWPORT: (f32, f32) = (1220.0, 900.0);
const DT: f64 = 1.0 / 60.0;

fn runtime(state: State) -> Runtime<State> {
    let mut rt = rune::App::new(spec()).headless_runtime(
        VIEWPORT,
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.state = state;
    rt.state.preferences.sound = false;
    rt.invalidate();
    // Settle entrance motion and text shaping before measuring.
    for _ in 0..30 {
        rt.frame(DT);
    }
    rt
}

/// Per-frame measurements of one case.
struct Case {
    name: String,
    time_us: Samples,
    allocs: Samples,
    bytes: Samples,
    live_before: usize,
}

impl Case {
    fn new(name: impl Into<String>, frames: usize) -> Self {
        alloc::reset_peak();
        Self {
            name: name.into(),
            time_us: Samples::with_capacity(frames),
            allocs: Samples::with_capacity(frames),
            bytes: Samples::with_capacity(frames),
            live_before: alloc::live_bytes(),
        }
    }

    /// Applies `change` (outside the measurement) and measures the frame it causes.
    fn frame(&mut self, rt: &mut Runtime<State>, change: impl FnOnce(&mut Runtime<State>)) {
        change(rt);
        let counts = alloc::thread_counts();
        let start = Instant::now();
        rt.frame(DT);
        let elapsed = start.elapsed();
        let delta = alloc::thread_counts().since(counts);
        self.time_us.push(elapsed.as_micros() as u64);
        self.allocs.push(delta.allocs);
        self.bytes.push(delta.bytes);
    }

    fn finish(self, rt: &Runtime<State>) {
        // Read the peak before the summaries below allocate.
        let peak = alloc::peak_bytes();
        let allocs = self.allocs.summary().p50;
        let report = Report::from_env("render");
        let counted = alloc::installed();
        report.summary(
            &self.name,
            "frame_time",
            "us",
            Kind::Timing,
            &self.time_us.summary(),
        );
        if counted {
            report.summary(
                &self.name,
                "frame_allocs",
                "count",
                Kind::Count,
                &self.allocs.summary(),
            );
            report.summary(
                &self.name,
                "frame_alloc_bytes",
                "bytes",
                Kind::Count,
                &self.bytes.summary(),
            );
            report.value(
                &self.name,
                "peak_live_growth",
                "bytes",
                Kind::Memory,
                peak.saturating_sub(self.live_before) as u64,
            );
        }
        report.value(
            &self.name,
            "elements",
            "count",
            Kind::Count,
            rt.elements().len() as u64,
        );
        // Deterministic counters for `perf/review-frames.bench.ts`, which runs
        // one test (hence one case set) per process.
        if std::env::var_os("ENGINE_ROOM_STROBE").is_some() {
            println!(
                "\nstrobe:metric {}_allocs={allocs}\nstrobe:metric {}_elements={}",
                self.name,
                self.name,
                rt.elements().len()
            );
        }
    }
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Default::default(),
    });
}

fn review(plies: usize, tab: ReviewTab) -> Runtime<State> {
    let pgn = fixtures::long_pgn(plies);
    let mut state = State::fixture_with(&pgn);
    assert_eq!(
        state.game().moves.len(),
        plies,
        "generated game is complete"
    );
    state.page = Page::Review;
    state.set_review_tab(tab);
    runtime(state)
}

/// Steps through every ply with the keyboard, as a reader of the game would.
fn navigate(name: &str, plies: usize, tab: ReviewTab) {
    let mut rt = review(plies, tab);
    let mut case = Case::new(name, plies);
    for ply in 1..=plies {
        case.frame(&mut rt, |rt| press(rt, Key::Right));
        assert_eq!(rt.state.ply(), ply);
    }
    case.finish(&rt);
}

fn summary(id: i64) -> GameSummary {
    GameSummary {
        id,
        white: format!("Jogador Branco {id}"),
        black: format!("Jogadora Preta {}", id * 7 % 101),
        result: ["1-0", "0-1", "1/2-1/2"][id as usize % 3].into(),
        plies: 40 + (id as u32 % 80),
        engine_tier: "custom".into(),
        mode: if id % 4 == 0 { Mode::Time } else { Mode::Depth },
        analysis_kind: ["manual", "auto-fast", "auto-deep"][id as usize % 3].into(),
        depth: 18,
        multipv: 3,
        accuracy_white: 70.0 + (id % 30) as f64,
        accuracy_black: 65.0 + (id % 33) as f64,
        created_at: format!("2026-11-{:02} 10:00", 1 + id % 28),
    }
}

fn history(count: usize) -> Runtime<State> {
    let mut state = State::default();
    state.page = Page::History;
    state.history.items = (1..=count as i64).map(summary).collect();
    state.history.total = count as i64;
    runtime(state)
}

#[test]
#[ignore = "opt-in render metrics"]
fn render_metrics_review_moves() {
    for plies in [80, 240, 480] {
        navigate(&format!("review-moves-{plies}"), plies, ReviewTab::Moves);
    }
}

#[test]
#[ignore = "opt-in render metrics"]
fn render_metrics_review_summary() {
    for plies in [80, 240, 480] {
        navigate(
            &format!("review-summary-{plies}"),
            plies,
            ReviewTab::Summary,
        );
    }
}

#[test]
#[ignore = "opt-in render metrics"]
fn render_metrics_review_rebuild() {
    // A full view rebuild with nothing changed: the floor of every commit.
    for tab in [ReviewTab::Moves, ReviewTab::Summary] {
        let mut rt = review(480, tab);
        let name = format!("review-rebuild-{tab:?}-480").to_lowercase();
        let mut case = Case::new(name, 120);
        for _ in 0..120 {
            case.frame(&mut rt, Runtime::invalidate);
        }
        case.finish(&rt);
    }
}

#[test]
#[ignore = "opt-in render metrics"]
fn render_metrics_review_scroll() {
    // Wheel through the whole move list and back: the price of a virtual list
    // that keeps fewer rows mounted is paid here, not while navigating.
    let mut rt = review(480, ReviewTab::Moves);
    let (x, y) = rt.find("move-list").expect("visible move list");
    let mut case = Case::new("review-scroll-480", 240);
    for step in 0..240 {
        let delta = if step < 120 { -80.0 } else { 80.0 };
        case.frame(&mut rt, |rt| {
            rt.wheel(x, y.min(VIEWPORT.1 - 80.0), delta);
        });
    }
    case.finish(&rt);
}

#[test]
#[ignore = "opt-in render metrics"]
fn render_metrics_history() {
    for count in [50, 200, 1000] {
        let mut rt = history(count);
        let mut case = Case::new(format!("history-rebuild-{count}"), 60);
        for _ in 0..60 {
            case.frame(&mut rt, Runtime::invalidate);
        }
        case.finish(&rt);

        // Typing a query filters every loaded entry on each keystroke.
        let mut case = Case::new(format!("history-filter-{count}"), 12);
        rt.state.history.filter.replace_text("");
        for query in [
            "j",
            "jo",
            "jog",
            "joga",
            "jogad",
            "jogado",
            "jogador",
            "jogador ",
            "jogador b",
            "jogador br",
            "jogadora",
            "",
        ] {
            case.frame(&mut rt, |rt| {
                rt.state.history.filter.replace_text(query);
                rt.invalidate();
            });
        }
        case.finish(&rt);
    }
}

#[test]
fn generated_games_reach_every_measured_length() {
    for plies in [80, 240, 480] {
        let pgn = fixtures::long_pgn(plies);
        assert_eq!(fixtures::long_pgn(plies), pgn, "deterministic");
        let game = crate::game::parse(&pgn).expect("legal PGN");
        assert_eq!(game.moves.len(), plies);
    }
}
