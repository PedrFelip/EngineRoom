//! Small single-series charts: a progress ring, solves per day and the rating.
use super::ui;
use engineroom_backend::puzzles::{Day, RECENT_DAYS};
use rune::{El, LineCap, Shape, col, el, row};
use rune_kit::Kit;

/// Points of an arc that covers `share` of a circle, clockwise from the top.
fn arc(share: f32, center: f32, radius: f32) -> Vec<[f32; 2]> {
    let share = share.clamp(0.0, 1.0);
    let steps = (share * 64.0).ceil() as usize;
    (0..=steps)
        .map(|step| {
            let angle = share * step as f32 / steps.max(1) as f32 * std::f32::consts::TAU;
            [center + radius * angle.sin(), center - radius * angle.cos()]
        })
        .collect()
}

/// A ring filled up to `share`, around `center`.
pub(super) fn ring(share: f32, size: f32, center: El, label: &str, k: &Kit) -> El {
    let width = (size * 0.09).round();
    let middle = size / 2.0;
    let radius = middle - width / 2.0;
    let mut shape = Shape::new().stroke(arc(1.0, middle, radius), width, k.c.layer_03);
    if share > 0.0 {
        shape = shape.stroke(arc(share, middle, radius), width, k.c.bg_accent);
    }
    el().size(size, size)
        .center()
        .role("progressbar")
        .label(label)
        .range_value(f64::from(share.clamp(0.0, 1.0)), 0.0, 1.0)
        .shape(shape.view_box(size, size))
        .child(center)
}

/// First letter of a weekday, from its local day number.
fn weekday(day: i64) -> &'static str {
    // Day numbers are Julian, and day zero was a Monday.
    ["S", "T", "Q", "Q", "S", "S", "D"][day.rem_euclid(7) as usize]
}

/// `solved` of each of the last seven days, today last.
fn week(days: &[Day], today: i64) -> [(i64, u32); 7] {
    std::array::from_fn(|index| {
        let day = today - 6 + index as i64;
        let solved = days
            .iter()
            .find(|entry| entry.day == day)
            .map_or(0, |entry| entry.solved);
        (day, solved)
    })
}

/// Solves of the last seven days as bars, under a line that marks the goal.
pub(super) fn week_bars(days: &[Day], today: i64, goal: u32, height: f32, k: &Kit) -> El {
    const NUMBER: f32 = 18.0;
    const LETTER: f32 = 18.0;
    let week = week(days, today);
    let top = week
        .iter()
        .map(|(_, solved)| *solved)
        .chain([goal, 1])
        .max()
        .unwrap_or(1) as f32;
    let plot = (height - NUMBER - LETTER - 6.0).max(16.0);
    let bars = week.map(|(day, solved)| {
        let bar = if solved == 0 {
            3.0
        } else {
            (solved as f32 / top * plot).max(6.0)
        };
        let reached = goal > 0 && solved >= goal;
        let noun = if solved == 1 { "acerto" } else { "acertos" };
        let when = match today - day {
            0 => "Hoje".into(),
            1 => "Ontem".into(),
            ago => format!("Há {ago} dias"),
        };
        col()
            .key(format!("week-{}", today - day))
            .grow(1.0)
            .w(0.0)
            .h_full()
            .items_center()
            .label(format!("{when}: {solved} {noun}"))
            .help(format!("{when}: {solved} {noun}"))
            .child(el().grow(1.0))
            .child(
                row().h(NUMBER).center_y().child(
                    ui::label(
                        if solved == 0 {
                            String::new()
                        } else {
                            solved.to_string()
                        },
                        12.0,
                        k.c.text_base,
                    )
                    .a11y_hidden(),
                ),
            )
            .child(
                el().w_full()
                    .max_w(36.0)
                    .h(bar)
                    .corners([4.0, 4.0, 0.0, 0.0])
                    .fill(if solved == 0 {
                        k.c.layer_03
                    } else if reached {
                        k.c.bg_accent
                    } else {
                        k.c.bg_accent.alpha(0.5)
                    }),
            )
            .child(el().h(6.0))
            .child(
                ui::label(
                    weekday(day),
                    12.0,
                    if day == today {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    },
                )
                .h(LETTER)
                .a11y_hidden(),
            )
    });
    let line = (goal > 0).then(|| {
        el().key("week-goal")
            .absolute(0.0, NUMBER + plot - goal as f32 / top * plot)
            .w_full()
            .h(1.0)
            .fill(k.c.border_strong)
            .inert()
            .a11y_hidden()
    });
    el().w_full()
        .h(height)
        .role("group")
        .label("Acertos nos últimos sete dias")
        .children(line)
        .child(row().w_full().h_full().gap(8.0).children(bars))
}

type PlotPoints = smallvec::SmallVec<[[f32; 2]; RECENT_DAYS as usize]>;

/// Where each day falls in a `width` × `height` plot, and the ratings at its
/// top and bottom.
fn plot(days: &[Day], today: i64, width: f32, height: f32) -> (PlotPoints, i32, i32) {
    let low = days.iter().map(|day| day.rating).min().unwrap_or(0);
    let high = days.iter().map(|day| day.rating).max().unwrap_or(0);
    // A few points of change must not look like a cliff.
    let room = (40 - (high - low)).max(0);
    let (low, high) = (low - room / 2, high + (room - room / 2));
    let first = today - RECENT_DAYS + 1;
    let points = days
        .iter()
        .map(|day| {
            let x = (day.day - first) as f32 / (RECENT_DAYS - 1) as f32;
            let y = (high - day.rating) as f32 / (high - low).max(1) as f32;
            [x.clamp(0.0, 1.0) * width, y * height]
        })
        .collect();
    (points, low, high)
}

/// Rating at the end of each trained day of the last month. With fewer than
/// two such days there is no curve to draw.
pub(super) fn rating_curve(
    days: &[Day],
    today: i64,
    width: f32,
    height: f32,
    k: &Kit,
) -> Option<El> {
    const SCALE: f32 = 44.0;
    const CAPTION: f32 = 20.0;
    const INSET: f32 = 6.0;
    let (first, last) = (days.first()?, days.last()?);
    if days.len() < 2 {
        return None;
    }
    let drawn = (width - SCALE).max(40.0);
    let tall = height - CAPTION;
    let (mut points, low, high) = plot(days, today, drawn - INSET * 2.0, tall - INSET * 2.0);
    for point in &mut points {
        point[0] += INSET;
        point[1] += INSET;
    }
    let mut area = Vec::with_capacity(points.len() + 2);
    area.extend_from_slice(&points);
    area.push([points[points.len() - 1][0], tall]);
    area.push([points[0][0], tall]);
    let end = points[points.len() - 1];
    let dot = |radius: f32| {
        arc(1.0, 0.0, radius)
            .into_iter()
            .map(|[x, y]| [x + end[0], y + end[1]])
            .collect::<Vec<_>>()
    };
    let mut shape = Shape::new();
    for y in [INSET, tall / 2.0, tall - INSET] {
        shape = shape.line([0.0, y], [drawn, y], 1.0, LineCap::Butt, k.c.border_muted);
    }
    let shape = shape
        .fill(area, k.c.bg_accent.alpha(0.12))
        .stroke(points.to_vec(), 2.0, k.c.bg_accent)
        .fill(dot(6.0), k.c.bg_base)
        .fill(dot(4.0), k.c.bg_accent)
        .view_box(drawn, tall);
    // One column per day answers the pointer, wider than the line.
    let hits = points
        .iter()
        .zip(days)
        .enumerate()
        .map(|(index, (at, day))| {
            let left = index
                .checked_sub(1)
                .map_or(0.0, |before| (points[before][0] + at[0]) / 2.0);
            let right = points
                .get(index + 1)
                .map_or(drawn, |after| (after[0] + at[0]) / 2.0);
            let when = match today - day.day {
                0 => "Hoje".into(),
                1 => "Ontem".into(),
                ago => format!("Há {ago} dias"),
            };
            el().key(format!("rating-{}", today - day.day))
                .absolute(left, 0.0)
                .size(right - left, tall)
                .help(format!("{when}: rating {}", day.rating))
                .a11y_hidden()
        });
    let scale = |rating: i32| ui::label(rating.to_string(), 12.0, k.c.text_muted);
    Some(
        col()
            .w(width)
            .h(height)
            .role("img")
            .label(format!(
                "Rating nos últimos 30 dias: de {} a {}, entre {} e {}",
                first.rating,
                last.rating,
                days.iter().map(|day| day.rating).min().unwrap_or(0),
                days.iter().map(|day| day.rating).max().unwrap_or(0),
            ))
            .child(
                row()
                    .h(tall)
                    .child(
                        el().key("rating-plot")
                            .size(drawn, tall)
                            .shape(shape)
                            .children(hits),
                    )
                    .child(
                        col()
                            .w(SCALE)
                            .h_full()
                            .items_end()
                            .justify_between()
                            .child(scale(high))
                            .child(scale(low)),
                    ),
            )
            .child(
                row()
                    .w(drawn)
                    .h(CAPTION)
                    .items_end()
                    .justify_between()
                    .child(ui::label("há 30 dias", 12.0, k.c.text_muted))
                    .child(ui::label("hoje", 12.0, k.c.text_muted)),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(day: i64, solved: u32, rating: i32) -> Day {
        Day {
            day,
            solved,
            rating,
        }
    }

    #[test]
    fn an_arc_starts_at_the_top_and_never_passes_a_full_turn() {
        assert_eq!(arc(0.0, 10.0, 8.0), [[10.0, 2.0]]);
        let quarter = arc(0.25, 10.0, 8.0);
        let end = quarter[quarter.len() - 1];
        assert!((end[0] - 18.0).abs() < 0.01 && (end[1] - 10.0).abs() < 0.01);
        assert_eq!(arc(1.7, 10.0, 8.0), arc(1.0, 10.0, 8.0));
    }

    #[test]
    fn the_week_ends_today_and_keeps_days_without_training() {
        let days = [day(93, 9, 1500), day(98, 4, 1500), day(100, 2, 1500)];
        assert_eq!(
            week(&days, 100).map(|(_, solved)| solved),
            [0, 0, 0, 0, 4, 0, 2]
        );
        // 2000-01-01 was a Saturday.
        assert_eq!(weekday(2_451_545), "S");
        assert_eq!(weekday(2_451_546), "D");
    }

    #[test]
    fn the_curve_keeps_a_month_inline_and_handles_extra_dates() {
        let mut days = engineroom_backend::puzzles::RecentDays::new();
        for n in 1..=RECENT_DAYS {
            days.push(day(n, 1, 1500));
        }
        assert!(!days.spilled());
        assert!(!plot(&days, RECENT_DAYS, 290., 100.).0.spilled());
        days.push(day(RECENT_DAYS + 1, 1, 1500));
        let (points, _, _) = plot(&days, RECENT_DAYS, 290., 100.);
        assert_eq!(points.len(), days.len());
        assert!(points.spilled());
    }

    #[test]
    fn the_curve_spans_the_month_and_keeps_small_changes_small() {
        let (points, low, high) = plot(&[day(71, 1, 1500), day(100, 1, 1504)], 100, 290.0, 100.0);
        assert_eq!((points[0][0], points[1][0]), (0.0, 290.0));
        assert_eq!((low, high), (1482, 1522));
        assert!(points[0][1] - points[1][1] <= 10.0 + 0.01);
        let (points, low, high) = plot(&[day(90, 1, 1400), day(100, 1, 1600)], 100, 290.0, 100.0);
        assert_eq!((low, high), (1400, 1600));
        assert_eq!((points[0][1], points[1][1]), (100.0, 0.0));
    }
}
