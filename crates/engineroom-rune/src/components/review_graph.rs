//! Interactive evaluation timeline and orientation-aware evaluation meter.
use super::ui;
use crate::{
    review_data,
    state::{Appearance, FrameAnalysis, ReviewTab, State},
};
use rune::{Color, El, LineCap, Phase, Shape, col, el, oklch, row};
use rune_kit::Kit;
use shakmaty::{Color as Side, Position};
/// Smoothstep samples between two evaluations; the curve passes through each one.
const SMOOTH_STEPS: usize = 8;

/// The evaluation curve, smoothed and split where it crosses the midline so
/// each filled polygon is simple and can be triangulated by `Shape`.
///
/// Built in one pass into one contiguous buffer: `parts` are ranges of
/// `points`, and a crossing point ends one part and starts the next.
#[derive(Debug, Default, PartialEq)]
struct Curve {
    points: Vec<[f32; 2]>,
    parts: Vec<(bool, std::ops::Range<usize>)>,
}

impl Curve {
    fn new(samples: &[[f32; 2]], mid: f32) -> Self {
        let mut curve = Self {
            points: Vec::with_capacity(samples.len().saturating_sub(1) * (SMOOTH_STEPS + 1) + 1),
            parts: Vec::new(),
        };
        let Some(&first) = samples.first() else {
            return curve;
        };
        let mut above = first[1] <= mid;
        let mut start = 0;
        let mut previous = first;
        curve.points.push(first);
        let mut push = |curve: &mut Self, point: [f32; 2]| {
            let next_above = point[1] <= mid;
            if next_above != above {
                let t = (mid - previous[1]) / (point[1] - previous[1]);
                let crossing = [previous[0] + t * (point[0] - previous[0]), mid];
                curve.points.push(crossing);
                curve.parts.push((above, start..curve.points.len()));
                start = curve.points.len();
                curve.points.push(crossing);
                above = next_above;
            }
            curve.points.push(point);
            previous = point;
        };
        for pair in samples.windows(2) {
            for step in 1..=SMOOTH_STEPS {
                let t = step as f32 / SMOOTH_STEPS as f32;
                let eased = t * t * (3.0 - 2.0 * t);
                push(
                    &mut curve,
                    [
                        pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                        pair[0][1] + (pair[1][1] - pair[0][1]) * eased,
                    ],
                );
            }
        }
        let end = curve.points.len();
        curve.parts.push((above, start..end));
        curve
    }

    fn parts(&self) -> impl Iterator<Item = (bool, &[[f32; 2]])> {
        self.parts
            .iter()
            .map(|(above, range)| (*above, &self.points[range.clone()]))
    }
}

fn dashed(mut shape: Shape, a: [f32; 2], b: [f32; 2], color: Color) -> Shape {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut offset = 0.0_f32;
    while offset < length {
        let point = |distance: f32| {
            [
                a[0] + (b[0] - a[0]) * distance / length,
                a[1] + (b[1] - a[1]) * distance / length,
            ]
        };
        shape = shape.line(
            point(offset),
            point((offset + 2.0).min(length)),
            0.75,
            LineCap::Butt,
            color,
        );
        offset += 6.0;
    }
    shape
}

fn circle_pts(cx: f32, cy: f32, radius: f32) -> Vec<[f32; 2]> {
    (0..32)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 32.0;
            [cx + radius * angle.cos(), cy + radius * angle.sin()]
        })
        .collect()
}

fn phases(mut shape: Shape, count: usize, width: f32, height: f32, color: Color) -> Shape {
    let scale = width / count.max(1) as f32;
    let boundaries = [
        0.0,
        (count / 3) as f32 * scale,
        (count * 2 / 3) as f32 * scale,
        width,
    ];
    for (i, pair) in boundaries.windows(2).enumerate() {
        shape = shape.fill(
            vec![
                [pair[0], 0.0],
                [pair[1], 0.0],
                [pair[1], height],
                [pair[0], height],
            ],
            color.alpha(if i == 1 { 0.06 } else { 0.035 }),
        );
    }
    shape
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Advantage {
    White,
    Black,
    Equal,
}

impl Advantage {
    fn of(cp: i32) -> Self {
        match cp.cmp(&0) {
            std::cmp::Ordering::Greater => Self::White,
            std::cmp::Ordering::Less => Self::Black,
            std::cmp::Ordering::Equal => Self::Equal,
        }
    }

    fn visible(self) -> &'static str {
        match self {
            Self::White => "Brancas melhor",
            Self::Black => "Pretas melhor",
            Self::Equal => "Equilíbrio",
        }
    }

    fn sentence(self) -> &'static str {
        match self {
            Self::White => "vantagem das brancas",
            Self::Black => "vantagem das pretas",
            Self::Equal => "posição equilibrada",
        }
    }
}

/// Score presentation for the current position, always from White's perspective.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evaluation {
    Scored { white_cp: i32, preliminary: bool },
    Loading,
    Unavailable,
}

impl Evaluation {
    pub fn value(self) -> String {
        self.score_value().unwrap_or_else(|| "—".into())
    }

    pub fn visible_status(self) -> String {
        match self {
            Self::Scored {
                white_cp,
                preliminary,
            } => {
                let side = Advantage::of(white_cp).visible();
                if preliminary {
                    format!("{side} · preliminar")
                } else {
                    side.into()
                }
            }
            Self::Loading => "em andamento".into(),
            Self::Unavailable => "indisponível".into(),
        }
    }

    pub fn accessible_label(self) -> String {
        match self {
            Self::Scored {
                white_cp,
                preliminary,
            } => {
                let prefix = if preliminary {
                    "Avaliação preliminar"
                } else {
                    "Avaliação"
                };
                format!(
                    "{prefix} {}, {}",
                    score(white_cp),
                    Advantage::of(white_cp).sentence()
                )
            }
            Self::Loading => "Avaliação em andamento".into(),
            Self::Unavailable => "Avaliação indisponível".into(),
        }
    }

    pub fn score_value(self) -> Option<String> {
        match self {
            Self::Scored { white_cp, .. } => Some(score(white_cp)),
            Self::Loading | Self::Unavailable => None,
        }
    }
}

/// Normalize a side-to-move engine score to White's perspective.
pub fn white_cp(turn: Side, cp: i32) -> i32 {
    turn.fold_wb(cp, cp.saturating_neg())
}

/// Evaluation from the frame's already-resolved analysis (no new lookup).
pub fn evaluation_with(s: &State, frame: &FrameAnalysis<'_>) -> Evaluation {
    evaluation_from(s, frame.position())
}

fn evaluation_from(
    s: &State,
    analysis: Option<&engineroom_backend::review::types::PositionAnalysis>,
) -> Evaluation {
    if s.page == crate::state::Page::Play {
        return match s.play.game() {
            Some(game) => match game.evaluations.get(s.play.cursor()).copied().flatten() {
                Some(white_cp) => Evaluation::Scored {
                    white_cp,
                    preliminary: true,
                },
                None if game.aid_error.is_none() => Evaluation::Loading,
                None => Evaluation::Unavailable,
            },
            None => Evaluation::Unavailable,
        };
    }
    let Some(analysis) = analysis else {
        return if s.real_progress().is_some() || s.live_running() {
            Evaluation::Loading
        } else {
            Evaluation::Unavailable
        };
    };
    let preliminary = s.real_progress().is_some()
        || analysis
            .search
            .as_ref()
            .is_some_and(|search| search.purpose == "playback");
    Evaluation::Scored {
        white_cp: white_cp(s.position().turn(), analysis.cp),
        preliminary,
    }
}

pub fn score(cp: i32) -> String {
    if cp.unsigned_abs() >= 90_000 {
        format!(
            "{}M{}",
            if cp >= 0 { "+" } else { "−" },
            100_000_u32.saturating_sub(cp.unsigned_abs())
        )
    } else {
        review_data::eval(cp)
    }
}

/// Width of the evaluation meter, wide enough for its score.
pub const METER_WIDTH: f32 = 28.0;
/// Space between the meter and the board.
pub const METER_GAP: f32 = 8.0;

/// The score as the meter shows it: unsigned, since the side it is written on
/// already says who is better.
fn meter_score(evaluation: Evaluation) -> String {
    match evaluation {
        Evaluation::Scored { white_cp, .. } if white_cp.unsigned_abs() >= 90_000 => {
            format!("M{}", 100_000_u32.saturating_sub(white_cp.unsigned_abs()))
        }
        Evaluation::Scored { white_cp, .. } => {
            format!("{:.1}", white_cp.unsigned_abs() as f32 / 100.0)
        }
        Evaluation::Loading => "…".into(),
        Evaluation::Unavailable => "—".into(),
    }
}

pub fn meter(s: &State, _k: &Kit, size: f32, frame: &FrameAnalysis<'_>) -> El {
    let evaluation = evaluation_with(s, frame);
    // The running analysis already knows who is ahead here, not yet by how much.
    let data = s.data();
    let partial = (s.page == crate::state::Page::Review
        && matches!(evaluation, Evaluation::Loading)
        && data.active_variation.is_none())
    .then(|| data.partial.win_pct(data.ply))
    .flatten();
    let value = if s.page == crate::state::Page::Play {
        match evaluation {
            Evaluation::Scored { white_cp, .. } => {
                engineroom_backend::review::scoring::win_pct(white_cp) as f32
            }
            _ => 50.0,
        }
    } else {
        partial
            .or(frame.position().map(|p| p.win_pct as f32))
            .unwrap_or(50.0)
    };
    const PAD: f32 = 1.0;
    const W: f32 = METER_WIDTH;
    let track_w = W - PAD * 2.0;
    let track_h = size - PAD * 2.0;
    let white_h = track_h * value.clamp(0.0, 100.0) / 100.0;
    let white_top = if s.flipped() { 0.0 } else { track_h - white_h };
    let marker_top = if s.flipped() {
        white_h - 1.0
    } else {
        track_h - white_h - 1.0
    };
    let marker_top = marker_top.clamp(0.0, track_h - 2.0);
    let dark = s.preferences.appearance == Appearance::Dark;
    let shell_top = if dark { "#303033" } else { "#eeeeef" };
    let shell_bottom = if dark { "#202022" } else { "#fafafa" };
    let shell_border = if dark { "#414145" } else { "#d4d4d8" };
    let meter = el()
        .key("evaluation-meter")
        .role("meter")
        .label("Barra de avaliação");
    let mut track = el()
        .size(track_w, track_h)
        .absolute(PAD, PAD)
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [
                (0.0, rune::color::hex("#18181b").unwrap()),
                (1.0, rune::color::hex("#29292e").unwrap()),
            ],
        )
        .clip_rounded(ui::RADIUS_CONTROL - 1.0)
        .child(
            el().size(6.0, 1.0)
                .absolute((track_w - 6.0) / 2.0, track_h / 2.0 - 0.5)
                .fill(rune::color::hex("#8c8c8c").unwrap().alpha(0.4))
                .a11y_hidden(),
        );
    // Without a settled score the rail stays neutral instead of implying a
    // 50/50 position, and the advantage marker is omitted.
    let scored = partial.is_some() || matches!(evaluation, Evaluation::Scored { .. });
    if scored {
        track = track
            .child(
                el().key("evaluation-fill")
                    .size(track_w, white_h)
                    .absolute(0.0, white_top)
                    .linear_gradient(
                        std::f32::consts::FRAC_PI_2,
                        [
                            (0.0, rune::color::hex("#e1e1de").unwrap()),
                            (1.0, rune::color::hex("#f5f5f4").unwrap()),
                        ],
                    )
                    .a11y_hidden(),
            )
            .child(
                el().size(track_w, 2.0)
                    .absolute(0.0, marker_top)
                    .fill(rune::color::hex("#a1a19b").unwrap())
                    .a11y_hidden(),
            )
            .child(
                el().size(track_w, 1.0)
                    .absolute(0.0, (marker_top - 1.0).max(0.0))
                    .fill(Color::WHITE.alpha(0.25))
                    .a11y_hidden(),
            )
            .child(
                el().size(track_w, 1.0)
                    .absolute(0.0, (marker_top + 2.0).min(track_h - 1.0))
                    .fill(Color::BLACK.alpha(0.20))
                    .a11y_hidden(),
            );
    }
    // Written on the side that is ahead, whose half always holds the text.
    let black_ahead = match evaluation {
        Evaluation::Scored { white_cp, .. } => white_cp < 0,
        _ => partial.is_some_and(|value| value < 50.0),
    };
    const SCORE_HEIGHT: f32 = 20.0;
    let at_top = black_ahead != s.flipped();
    let track = track.child(
        el().key("evaluation-score")
            .role("status")
            .label(evaluation.accessible_label())
            .size(track_w, SCORE_HEIGHT)
            .absolute(
                0.0,
                if at_top {
                    2.0
                } else {
                    track_h - SCORE_HEIGHT - 2.0
                },
            )
            .center()
            .child(
                rune::text(meter_score(evaluation))
                    .font(rune::TextStyle::new(11.0, 600.0))
                    .color(
                        rune::color::hex(if scored && !black_ahead {
                            "#27272a"
                        } else {
                            "#f4f4f5"
                        })
                        .unwrap(),
                    )
                    .a11y_hidden(),
            ),
    );
    meter
        .help(format!(
            "{} · {}",
            evaluation.value(),
            evaluation.visible_status()
        ))
        .size(W, size)
        .radius(ui::RADIUS_CONTROL)
        .gradient(
            rune::color::hex(shell_top).unwrap(),
            rune::color::hex(shell_bottom).unwrap(),
        )
        .border(1.0, rune::color::hex(shell_border).unwrap())
        .child(track)
}

pub(super) struct Chart {
    /// White's winning chances after each move, `None` while not analysed.
    pub win_pct: Vec<Option<f32>>,
    /// Score of the current position, shown in the legend.
    pub score: Option<String>,
    pub count: usize,
    pub ply: usize,
    pub dark: bool,
    /// Drawn size: the shape stretches to its box, so round marks need both.
    pub width: f32,
    pub height: f32,
    /// Show who is above and below the midline, and the current score.
    pub legend: bool,
    /// Moves worth finding, drawn as dots on the curve.
    pub marks: Vec<(usize, Color)>,
}

/// The chart of a review, marking both players' mistakes. While the first
/// analysis runs, the curve grows with every position it finishes.
pub(super) fn timeline(s: &State, [width, height]: [f32; 2], legend: bool, k: &Kit) -> Option<El> {
    let data = s.data();
    let count = data.game.moves.len();
    let result = data.result().as_ref();
    if result.is_none() && data.real_progress.is_none() {
        return None;
    }
    let marks = result
        .into_iter()
        .flat_map(|result| &result.moves)
        .map(|m| {
            (
                m.played.ply,
                crate::state::display_classification(m.classification),
            )
        })
        .filter(|(_, class)| class.critical())
        .map(|(ply, class)| (ply, class.color()))
        .collect();
    Some(chart(
        Chart {
            win_pct: (0..=count)
                .map(|i| match result {
                    Some(result) => {
                        Some(result.positions.get(i).map_or(50.0, |p| p.win_pct as f32))
                    }
                    None => data.partial.win_pct(i),
                })
                .collect(),
            score: result
                .and_then(|result| result.positions.get(data.ply))
                .map(|p| score(white_cp(data.game.positions()[data.ply].turn(), p.cp))),
            count,
            ply: data.ply,
            dark: s.preferences.appearance == Appearance::Dark,
            width,
            height,
            legend,
            marks,
        },
        k,
    ))
}

/// Radius of the current move's halo. The scale keeps this much room above and
/// below, so the curve and every mark share one height without being cut.
const MARKER_HALO: f32 = 9.0;

/// Height of White's winning chances in a chart `height` tall.
fn chart_y(win_pct: f32, height: f32) -> f32 {
    let inset = MARKER_HALO.min(height / 2.0);
    inset + (height - inset * 2.0) * (1.0 - win_pct.clamp(0.0, 100.0) / 100.0)
}

fn chart(model: Chart, k: &Kit) -> El {
    let Chart {
        win_pct,
        score,
        count,
        ply,
        dark,
        width,
        height,
        legend: with_legend,
        marks,
    } = model;
    let known = |i: usize| win_pct.get(i).copied().flatten();
    let height_at = |i: usize| chart_y(known(i).unwrap_or(50.0), height);
    let samples: Vec<Option<[f32; 2]>> = (0..=count)
        .map(|i| known(i).map(|_| [i as f32 / count.max(1) as f32 * width, height_at(i)]))
        .collect();
    // Positions can finish out of order: a gap splits the curve, never bridges it.
    let curves: Vec<Curve> = samples
        .split(Option::is_none)
        .filter(|run| run.len() > 1)
        .map(|run| {
            let run: Vec<[f32; 2]> = run.iter().copied().flatten().collect();
            Curve::new(&run, height / 2.0)
        })
        .collect();
    drop(samples);
    let white_line = if dark {
        oklch(0.967, 0.001, 286.4)
    } else {
        oklch(0.552, 0.016, 285.9)
    };
    let black_line = if dark {
        oklch(0.705, 0.015, 286.1)
    } else {
        oklch(0.274, 0.006, 286.0)
    };
    let white_fill = Color::WHITE.alpha(if dark { 0.14 } else { 0.72 });
    let black_fill = if dark {
        Color::BLACK.alpha(0.30)
    } else {
        black_line.alpha(0.12)
    };
    let x = ply as f32 / count.max(1) as f32 * width;
    let y = height_at(ply);
    let mut shape = phases(Shape::new(), count, width, height, k.c.text_base);
    for y in [chart_y(75.0, height), chart_y(25.0, height)] {
        shape = dashed(shape, [0.0, y], [width, y], k.c.border_base);
    }
    shape = shape.line(
        [0.0, height / 2.0],
        [width, height / 2.0],
        1.0,
        LineCap::Butt,
        k.c.border_base,
    );
    for boundary in [count / 3, count * 2 / 3] {
        let x = boundary as f32 / count.max(1) as f32 * width;
        shape = dashed(shape, [x, 0.0], [x, height], k.c.border_base);
    }
    for (above, line) in curves.iter().flat_map(Curve::parts) {
        if line.len() >= 2 {
            let mut area = Vec::with_capacity(line.len() + 2);
            area.extend_from_slice(line);
            area.push([line[line.len() - 1][0], height / 2.0]);
            area.push([line[0][0], height / 2.0]);
            shape = shape.fill(area, if above { white_fill } else { black_fill });
        }
    }
    for (above, line) in curves.iter().flat_map(Curve::parts) {
        shape = shape.stroke(line, 2.0, if above { white_line } else { black_line });
    }
    for (ply, color) in marks {
        let x = (ply as f32 / count.max(1) as f32 * width).clamp(5.0, width - 5.0);
        let y = height_at(ply);
        shape = shape
            .fill(circle_pts(x, y, 5.0), k.c.bg_deep)
            .fill(circle_pts(x, y, 3.5), color);
    }
    shape = shape.line([x, 0.0], [x, height], 1.0, LineCap::Butt, k.c.bg_accent);
    // Without an evaluation there is no height to mark, only the move.
    if known(ply).is_some() {
        // The first and last moves sit on the edge: keep their dot whole.
        let x = x.clamp(5.0, width - 5.0);
        let tip = circle_pts(x, y, 4.0);
        shape = shape
            .fill(circle_pts(x, y, MARKER_HALO), k.c.text_base.alpha(0.08))
            .fill(tip.clone(), k.c.bg_base)
            .stroke_with(
                tip,
                true,
                1.75,
                LineCap::Round,
                if y <= height / 2.0 {
                    white_line
                } else {
                    black_line
                },
            );
    }
    shape = shape.view_box(width, height);
    let legend = |label, fill| {
        row()
            .center_y()
            .gap(6.0)
            .child(
                el().size(10.0, 10.0)
                    .radius(5.0)
                    .fill(fill)
                    .border(1.0, k.c.border_strong)
                    .a11y_hidden(),
            )
            .child(ui::label(label, 12.0, k.c.text_muted))
    };
    col()
        .key("evaluation-chart")
        .gap(8.0)
        .w_full()
        .children(with_legend.then(|| {
            row()
                .key("evaluation-legend")
                .justify_between()
                .center_y()
                .child(
                    row()
                        .gap(12.0)
                        .center_y()
                        .child(legend("Brancas", Color::WHITE))
                        .child(legend("Pretas", Color::BLACK)),
                )
                .child(ui::mono(
                    score.unwrap_or_else(|| "—".into()),
                    13.0,
                    k.c.text_base,
                ))
        }))
        .child(
            el().key("evaluation-graph")
                .role("slider")
                .label("Gráfico de avaliação · selecione um lance")
                .range_value(ply as f64, 0.0, count as f64)
                .range_step(1.0)
                .focusable(true)
                .w_full()
                .h(height)
                .radius(k.radius.md)
                .clip_rounded(k.radius.md)
                .fill(k.c.layer_01)
                .shape(shape)
                .on_step(|s: &mut State, steps, tx| {
                    s.go_to(
                        (s.ply() as i64 + steps as i64).clamp(0, s.game().moves.len() as i64)
                            as usize,
                    );
                    crate::reveal_move(s, tx);
                })
                .on_drag(|s: &mut State, d, tx| {
                    if d.cancelled() {
                        return;
                    }
                    let count = s.game().moves.len();
                    let ply =
                        ((d.x / d.w.max(1.0)).clamp(0.0, 1.0) * count as f32).round() as usize;
                    // Pointer-up may carry a newer coordinate than the last move.
                    let changed = ply != s.ply() || s.active_variation().is_some();
                    if changed || matches!(d.phase, Phase::Down) {
                        s.go_to(ply);
                    }
                    // Keep the summary graph under the pointer until release.
                    if matches!(d.phase, Phase::Up) {
                        s.set_review_tab(ReviewTab::Moves);
                    }
                    if changed || !matches!(d.phase, Phase::Move) {
                        crate::reveal_move(s, tx);
                    }
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::{Curve, Evaluation, MARKER_HALO, SMOOTH_STEPS, Side, chart_y, score, white_cp};

    #[test]
    fn mate_for_either_side_leaves_room_for_the_marker_on_the_curve() {
        for height in [64.0, 108.0, 200.0] {
            assert_eq!(chart_y(100.0, height), MARKER_HALO);
            assert_eq!(chart_y(0.0, height), height - MARKER_HALO);
            assert_eq!(chart_y(50.0, height), height / 2.0);
        }
    }

    #[test]
    fn score_distinguishes_advantage_and_mate() {
        assert_eq!(score(142), "+1.42");
        assert_eq!(score(-142), "−1.42");
        assert_eq!(score(0), "+0.00");
        assert_eq!(score(99_997), "+M3");
        assert_eq!(score(-99_997), "−M3");
    }

    #[test]
    fn evaluation_is_always_reported_from_whites_perspective() {
        assert_eq!(white_cp(Side::White, -142), -142);
        assert_eq!(white_cp(Side::Black, -142), 142);
    }

    #[test]
    fn evaluation_states_distinguish_value_advantage_and_progress() {
        let white = Evaluation::Scored {
            white_cp: 142,
            preliminary: false,
        };
        assert_eq!(white.value(), "+1.42");
        assert_eq!(white.visible_status(), "Brancas melhor");
        assert_eq!(
            white.accessible_label(),
            "Avaliação +1.42, vantagem das brancas"
        );

        let black = Evaluation::Scored {
            white_cp: -142,
            preliminary: false,
        };
        assert_eq!(black.value(), "−1.42");
        assert_eq!(black.visible_status(), "Pretas melhor");
        assert_eq!(
            black.accessible_label(),
            "Avaliação −1.42, vantagem das pretas"
        );

        let mate = Evaluation::Scored {
            white_cp: -99_997,
            preliminary: true,
        };
        assert_eq!(mate.value(), "−M3");
        assert_eq!(mate.visible_status(), "Pretas melhor · preliminar");
        assert_eq!(
            mate.accessible_label(),
            "Avaliação preliminar −M3, vantagem das pretas"
        );

        let equal = Evaluation::Scored {
            white_cp: 0,
            preliminary: false,
        };
        assert_eq!(equal.visible_status(), "Equilíbrio");

        for evaluation in [Evaluation::Loading, Evaluation::Unavailable] {
            assert_eq!(evaluation.value(), "—");
            assert!(evaluation.score_value().is_none());
        }
        assert_eq!(Evaluation::Loading.visible_status(), "em andamento");
        assert_eq!(
            Evaluation::Loading.accessible_label(),
            "Avaliação em andamento"
        );
        assert_eq!(
            Evaluation::Unavailable.accessible_label(),
            "Avaliação indisponível"
        );
    }

    /// The previous two-pass construction, kept as the reference the
    /// single-pass curve must reproduce point for point.
    fn reference(points: &[[f32; 2]], mid: f32) -> Vec<(bool, Vec<[f32; 2]>)> {
        let mut smooth = vec![points[0]];
        for pair in points.windows(2) {
            for step in 1..=SMOOTH_STEPS {
                let t = step as f32 / SMOOTH_STEPS as f32;
                let eased = t * t * (3.0 - 2.0 * t);
                smooth.push([
                    pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                    pair[0][1] + (pair[1][1] - pair[0][1]) * eased,
                ]);
            }
        }
        let mut above = smooth[0][1] <= mid;
        let mut current = vec![smooth[0]];
        let mut parts = Vec::new();
        for pair in smooth.windows(2) {
            let next_above = pair[1][1] <= mid;
            if next_above != above {
                let t = (mid - pair[0][1]) / (pair[1][1] - pair[0][1]);
                let crossing = [pair[0][0] + t * (pair[1][0] - pair[0][0]), mid];
                current.push(crossing);
                parts.push((above, current));
                current = vec![crossing];
                above = next_above;
            }
            current.push(pair[1]);
        }
        parts.push((above, current));
        parts
    }

    #[test]
    fn smoothed_curve_passes_through_each_evaluation() {
        let points = [[0.0, 50.0], [10.0, 5.0], [20.0, 90.0]];
        let curve = Curve::new(&points, 62.0);
        for point in points {
            assert!(
                curve.points.contains(&point),
                "missing evaluation {point:?}"
            );
        }
    }

    #[test]
    fn single_pass_curve_matches_the_two_pass_reference() {
        let mid = 62.0;
        for points in [
            vec![[0.0, 50.0]],
            vec![
                [0.0, 50.0],
                [10.0, 5.0],
                [20.0, 90.0],
                [30.0, 62.0],
                [40.0, 10.0],
            ],
            (0..=200)
                .map(|i| [i as f32 * 1.6, 62.0 + ((i * 37 % 23) as f32 - 11.0) * 5.0])
                .collect(),
        ] {
            let curve = Curve::new(&points, mid);
            let parts: Vec<(bool, Vec<[f32; 2]>)> = curve
                .parts()
                .map(|(above, line)| (above, line.to_vec()))
                .collect();
            assert_eq!(parts, reference(&points, mid));
            assert!(
                curve.points.capacity() >= curve.points.len(),
                "one buffer holds every part"
            );
        }
        assert_eq!(Curve::new(&[], mid), Curve::default());
    }
}
