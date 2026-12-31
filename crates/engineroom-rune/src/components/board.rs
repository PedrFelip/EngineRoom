//! Board and player tags. Position data comes from the validated PGN preview.

use super::{pieces, review_feedback, ui::label};
use crate::{
    review_data,
    state::{FrameAnalysis, State},
    variation,
};
use rune::{Easing, El, Phase, Shape, col, el, icon, oklch, row};
use rune_kit::Kit;
use shakmaty::Position;

/// Shared vector styling for a board glyph, reused by static squares, the
/// read-only preview board and the moving-piece overlay so a piece looks
/// identical before, during and after a move. Returns the lower layer, the
/// upper one and whether the piece is white.
fn piece_style(piece: char) -> Option<(&'static rune::Icon, &'static rune::Icon, bool)> {
    let art = match piece.to_ascii_lowercase() {
        'k' => &pieces::KING,
        'q' => &pieces::QUEEN,
        'r' => &pieces::ROOK,
        'b' => &pieces::BISHOP,
        'n' => &pieces::KNIGHT,
        'p' => &pieces::PAWN,
        _ => return None,
    };
    Some(if piece.is_ascii_uppercase() {
        (&art.body, &art.lines, true)
    } else {
        (&art.solid, &art.inlay, false)
    })
}

fn piece_name(piece: char) -> &'static str {
    match piece {
        'K' => "Rei branco",
        'Q' => "Dama branca",
        'R' => "Torre branca",
        'B' => "Bispo branco",
        'N' => "Cavalo branco",
        'P' => "Peão branco",
        'k' => "Rei preto",
        'q' => "Dama preta",
        'r' => "Torre preta",
        'b' => "Bispo preto",
        'n' => "Cavalo preto",
        'p' => "Peão preto",
        _ => "vazia",
    }
}

/// The board palette stays constant across themes, so its markers do too.
fn move_ink() -> rune::Color {
    rune::color::hex("#292722").unwrap_or(oklch(0.25, 0.01, 80.0))
}

/// Colours of the lower and upper layers of [`piece_style`].
fn piece_colors(white: bool) -> (rune::Color, rune::Color) {
    if white {
        (
            rune::color::hex("#f5f1e8").unwrap_or(oklch(0.97, 0.01, 90.0)),
            move_ink(),
        )
    } else {
        (
            rune::color::hex("#302e2a").unwrap_or(oklch(0.25, 0.01, 80.0)),
            rune::color::hex("#d3c9b7").unwrap_or(oklch(0.85, 0.02, 90.0)),
        )
    }
}

/// Shared square colouring for the interactive and read-only boards, so an
/// annotation preview never looks like a different widget.
fn square_fill(rank: usize, file: usize) -> rune::Color {
    if (rank + file).is_multiple_of(2) {
        oklch(0.86, 0.025, 88.0)
    } else {
        oklch(0.59, 0.055, 125.0)
    }
}

/// Either square of the last move.
fn moved_fill() -> rune::Color {
    oklch(0.75, 0.11, 92.0)
}

/// Outer radii of the square drawn at `rank` and `file`: only the four corners
/// of the board are rounded. Rounding the squares instead of clipping the board
/// keeps badges and selection borders whole.
fn square_corners(rank: usize, file: usize, size: f32) -> [f32; 4] {
    // A thumbnail's squares are too small for the full corner.
    let radius = super::ui::RADIUS_CONTROL.min(size / 16.0);
    [(0, 0), (0, 7), (7, 7), (7, 0)].map(|corner| if corner == (rank, file) { radius } else { 0.0 })
}

/// Smallest square that fits a readable coordinate beside its piece.
const MIN_COORDINATE_SQUARE: f32 = 28.0;

/// Coordinates printed inside the edge squares: ranks down the left side and
/// files along the bottom, from the side the board is seen from.
fn coordinates(
    rank: usize,
    file: usize,
    flipped: bool,
    square_size: f32,
    highlighted: bool,
) -> Vec<El> {
    if square_size < MIN_COORDINATE_SQUARE {
        return Vec::new();
    }
    let color = if highlighted || (rank + file).is_multiple_of(2) {
        oklch(0.40, 0.055, 125.0)
    } else {
        oklch(0.97, 0.015, 90.0)
    };
    let size = (square_size * 0.2).clamp(9.0, 14.0);
    // Smaller than `label` allows: on a small board it must clear the piece.
    let text = |value: String| {
        rune::text(value)
            .font(rune::TextStyle::new(size, 600.0))
            .color(color)
            .inert()
            .a11y_hidden()
    };
    let (number, column) = if flipped {
        (rank + 1, 7 - file)
    } else {
        (8 - rank, file)
    };
    let mut labels = Vec::new();
    if file == 0 {
        labels.push(
            text(number.to_string())
                .key("rank-label")
                .absolute(2.0, 0.0),
        );
    }
    if rank == 7 {
        let height = size * 1.35;
        labels.push(
            el().key("file-label")
                .size(square_size - 2.0, height)
                .absolute(0.0, square_size - height)
                .inert()
                .a11y_hidden()
                .child(
                    row()
                        .w_full()
                        .justify_end()
                        .child(text(((b'a' + column as u8) as char).to_string())),
                ),
        );
    }
    labels
}

/// Pixel centre of a board index in the current orientation.
fn square_center(index: usize, flipped: bool, square_size: f32) -> [f32; 2] {
    let display = if flipped { 63 - index } else { index };
    [
        (display % 8) as f32 * square_size + square_size / 2.0,
        (display / 8) as f32 * square_size + square_size / 2.0,
    ]
}

fn glyph(body: &'static rune::Icon, lines: &'static rune::Icon, white: bool, sz: f32) -> El {
    let (fill, stroke) = piece_colors(white);
    el().size(sz, sz)
        .child(icon(body, sz).color(fill).absolute(0.0, 0.0))
        .child(icon(lines, sz).color(stroke).absolute(0.0, 0.0))
        .inert()
        .a11y_hidden()
}

fn drop_target(source: usize, flipped: bool, size: f32, x: f32, y: f32) -> Option<usize> {
    let display = if flipped { 63 - source } else { source };
    let file = (display % 8) as f32 + (x / size).floor();
    let rank = (display / 8) as f32 + (y / size).floor();
    if !(0.0..8.0).contains(&file) || !(0.0..8.0).contains(&rank) {
        return None;
    }
    let target = rank as usize * 8 + file as usize;
    (target != display).then_some(if flipped { 63 - target } else { target })
}

pub fn view(s: &State, k: &Kit, size: f32, frame: &FrameAnalysis<'_>) -> El {
    let move_ink = move_ink();
    let square_size = size / 8.0;
    let puzzle = s.page == crate::state::Page::Puzzles;
    let motion = if puzzle && !s.preferences.reduced_motion {
        s.puzzles.round.motion.frame()
    } else {
        None
    };
    let mut moving = Vec::new();
    let training = s.training_active();
    let animation = training.then_some(s.training.animation.as_ref()).flatten();
    let pieces = if let Some(step) = motion {
        variation::board(&step.position)
    } else if let Some(animation) = animation {
        // The pre-move board with the squares the gliding pieces replace.
        let mut board = variation::board(&animation.base);
        for index in &animation.suppress {
            board[*index] = '.';
        }
        board
    } else if puzzle
        || training
        || s.page == crate::state::Page::Play
        || s.active_variation().is_some()
    {
        variation::board(s.board_position())
    } else {
        s.game().board(s.ply())
    };
    let last = if let Some(step) = motion {
        Some(review_data::squares(step.last))
    } else if puzzle {
        s.puzzles
            .round
            .current
            .as_ref()
            .map(|p| review_data::squares(p.last))
    } else if training {
        // Training never highlights the game's real move.
        s.board_last_move()
    } else {
        frame.last_move()
    };
    let mut targets = [false; 64];
    if let Some(source) = s.selected_square() {
        for m in s.board_position().legal_moves() {
            if m.from().is_some_and(|from| from.to_usize() ^ 56 == source) {
                targets[review_data::squares(m).1] = true;
            }
        }
    }
    let mut board = col()
        .key("chessboard")
        .role("group")
        .label("Tabuleiro de xadrez")
        .size(size, size);
    // Piece positions already follow the playback clock. Avoid Rune fading out old squares.
    if puzzle {
        board = board.instant_changes();
    }
    for rank in 0..8 {
        let mut line = row().h(square_size);
        for file in 0..8 {
            let index = if s.flipped() {
                63 - rank * 8 - file
            } else {
                rank * 8 + file
            };
            let piece = pieces[index];
            let piece_icon = piece_style(piece);
            let piece_name = piece_name(piece);
            let square = format!("{}{}", (b'a' + (index % 8) as u8) as char, 8 - index / 8);
            let mut tile = el()
                .key(format!("square-{square}"))
                .label(format!(
                    "{square} {piece_name}{}{}",
                    if s.selected_square() == Some(index) {
                        ", selecionada"
                    } else {
                        ""
                    },
                    if targets[index] {
                        ", destino legal"
                    } else {
                        ""
                    }
                ))
                .size(square_size, square_size)
                .center()
                .corners(square_corners(rank, file, size))
                .fill(square_fill(rank, file))
                .children(coordinates(
                    rank,
                    file,
                    s.flipped(),
                    square_size,
                    last.is_some_and(|(from, to)| from == index || to == index),
                ));
            tile = tile
                .role("button")
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.click_square(index);
                    crate::reveal_move(s, tx);
                })
                .on_drag(move |s: &mut State, d, tx| match d.phase {
                    Phase::Up if !d.cancelled() && d.dx.hypot(d.dy) > 6.0 => {
                        let position = s.board_position();
                        let source = shakmaty::Square::new((index ^ 56) as u32);
                        // An empty or opposing square may be a legal destination
                        // for the current selection. Never click it as a source.
                        if position.board().color_at(source) != Some(position.turn()) {
                            return;
                        }
                        if let Some(target) = drop_target(index, s.flipped(), square_size, d.x, d.y)
                        {
                            // A second press would deselect the piece being dragged.
                            if s.selected_square() != Some(index) {
                                s.click_square(index);
                            }
                            s.click_square(target);
                            crate::reveal_move(s, tx);
                        }
                    }
                    _ => {}
                });
            if last.is_some_and(|(from, to)| from == index || to == index) {
                tile = tile.fill(moved_fill());
            }
            if s.selected_square() == Some(index) {
                tile = tile.border(3.0, move_ink);
            }
            if puzzle {
                let t = &s.puzzles.round;
                if t.wrong == Some(index) {
                    tile = tile.border(4., k.c.danger.fg);
                } else if t.hint > 0
                    && t.hint_squares()
                        .is_some_and(|(from, to)| index == from || (t.hint == 2 && index == to))
                {
                    tile = tile.border(4., k.c.success.fg);
                }
            }
            if targets[index] && piece_icon.is_some() {
                // A ring leaves the captured piece visible.
                let inset = square_size * 0.04;
                let diameter = square_size - 2.0 * inset;
                tile = tile.child(
                    el().size(diameter, diameter)
                        .radius(diameter / 2.0)
                        .absolute(inset, inset)
                        .border(3.0, move_ink)
                        .inert()
                        .a11y_hidden(),
                );
            }
            if let Some((body, lines, white)) = piece_icon {
                let sz = (square_size * 0.78).round();
                let piece = glyph(body, lines, white, sz);
                if let Some((dx, dy)) = motion.and_then(|step| step.offset(index, s.flipped())) {
                    let inset = (square_size - sz) * 0.5;
                    moving.push(piece.key(format!("moving-{index}")).absolute(
                        (file as f32 + dx) * square_size + inset,
                        (rank as f32 + dy) * square_size + inset,
                    ));
                } else {
                    tile = tile.child(piece);
                }
            }
            if targets[index] && piece_icon.is_none() {
                tile = tile.child(
                    el().size(square_size * 0.2, square_size * 0.2)
                        .radius(square_size * 0.1)
                        .absolute(square_size * 0.4, square_size * 0.4)
                        .fill(move_ink)
                        .inert()
                        .a11y_hidden(),
                );
            }
            if !puzzle
                && !training
                && s.page != crate::state::Page::Play
                && s.preferences.feedback
                && last.is_some_and(|(_, to)| to == index)
                && let Some(class) = frame.classification()
            {
                tile = tile.child(
                    review_feedback::badge(class)
                        .absolute(square_size - 22.0, 0.0)
                        .inert(),
                );
            }
            line = line.child(tile);
        }
        board = board.child(line);
    }
    board = board.children(moving);
    if let Some(step) = motion
        && step.entering
    {
        board = board.opacity(0.55 + 0.45 * step.progress);
    }
    // Pieces in flight over the pre-move board. The committed board is
    // already settled, so this overlay is the only transient visual state.
    if let Some(animation) = animation.filter(|_| !s.preferences.reduced_motion) {
        let progress =
            ((s.review.clock - animation.started_at) / animation.duration).clamp(0.0, 1.0);
        let eased = Easing::EASE_IN_OUT.eval(progress as f32);
        let sz = (square_size * 0.78).round();
        for (i, motion) in animation.motions.iter().enumerate() {
            let Some((body, lines, white)) = piece_style(motion.piece) else {
                continue;
            };
            let from = square_center(motion.from, s.flipped(), square_size);
            let to = square_center(motion.to, s.flipped(), square_size);
            let x = from[0] + (to[0] - from[0]) * eased - sz / 2.0;
            let y = from[1] + (to[1] - from[1]) * eased - sz / 2.0;
            board = board.child(
                glyph(body, lines, white, sz)
                    .key(format!("training-move-piece-{i}"))
                    .absolute(x, y),
            );
        }
    }
    if !puzzle && !training && s.page != crate::state::Page::Play && s.preferences.live_engine {
        let opacities = [0.9, 0.7, 0.5, 0.35, 0.22];
        let arrow_color = oklch(0.72, 0.15, 155.0);
        let candidates = frame.candidate_roots(s);
        for (i, line) in candidates
            .iter()
            .take(s.preferences.lines.min(opacities.len()))
            .enumerate()
            .rev()
        {
            let Some(m) = *line else {
                continue;
            };
            let color = arrow_color.alpha(opacities[i]);
            let (from, to) = review_data::squares(m);
            let center = |index: usize| square_center(index, s.flipped(), square_size);
            // Better moves along the same line keep the middle; this one steps
            // aside so the two never blend. Other directions already part ways.
            let shared = candidates
                .iter()
                .take(i)
                .flatten()
                .filter(|m| same_ray((from, to), review_data::squares(**m)))
                .count();
            let offset = [0.0, 0.26, -0.26, 0.36, -0.36][shared] * square_size;
            let arrow = arrow(center(from), center(to), square_size, offset, color);
            board = board.child(
                el().key(format!("candidate-arrow-{i}"))
                    .shape(arrow)
                    .size(size, size)
                    .absolute(0.0, 0.0)
                    .inert()
                    .a11y_hidden(),
            );
        }
    }
    board
}
/// Whether two moves leave one square in the same direction.
fn same_ray(a: (usize, usize), b: (usize, usize)) -> bool {
    let step = |(from, to): (usize, usize)| {
        (
            (to % 8) as i32 - (from % 8) as i32,
            (to / 8) as i32 - (from / 8) as i32,
        )
    };
    let ((ax, ay), (bx, by)) = (step(a), step(b));
    a.0 == b.0 && ax * by == ay * bx && ax * bx + ay * by > 0
}

/// The arrow of a move between two square centres, shifted sideways by `offset`.
///
/// It is one outline, so a translucent colour stays even where the shaft meets
/// the head. It leaves from the edge of the piece instead of covering it.
pub(super) fn arrow(
    from: [f32; 2],
    to: [f32; 2],
    square: f32,
    offset: f32,
    color: rune::Color,
) -> Shape {
    Shape::new().fill(arrow_outline(from, to, square, offset), color)
}

fn arrow_outline(from: [f32; 2], to: [f32; 2], square: f32, offset: f32) -> Vec<[f32; 2]> {
    const CORNER_STEPS: usize = 6;
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = dx.hypot(dy).max(1.0);
    let (ux, uy) = (dx / length, dy / length);
    let tail = square * 0.38;
    let tip = length - square * 0.08;
    let neck = tip - square * 0.34;
    let shaft = square * 0.065;
    let wing = square * 0.19;
    // Along the move, across it, and how far each corner is rounded.
    let corners = [
        (tail, shaft, shaft),
        (neck, shaft, 0.0),
        (neck, wing, square * 0.05),
        (tip, 0.0, square * 0.05),
        (neck, -wing, square * 0.05),
        (neck, -shaft, 0.0),
        (tail, -shaft, shaft),
    ];
    let place = |along: f32, across: f32| {
        let across = across + offset;
        [
            from[0] + ux * along - uy * across,
            from[1] + uy * along + ux * across,
        ]
    };
    let mut outline = Vec::with_capacity(corners.len() * (CORNER_STEPS + 1));
    for (i, &(x, y, radius)) in corners.iter().enumerate() {
        if radius == 0.0 {
            outline.push(place(x, y));
            continue;
        }
        let toward = |(cx, cy, _): (f32, f32, f32)| {
            let (vx, vy) = (cx - x, cy - y);
            let reach = radius / vx.hypot(vy).max(radius);
            (x + vx * reach, y + vy * reach)
        };
        let a = toward(corners[(i + corners.len() - 1) % corners.len()]);
        let b = toward(corners[(i + 1) % corners.len()]);
        for step in 0..=CORNER_STEPS {
            let t = step as f32 / CORNER_STEPS as f32;
            let (p, q, r) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            outline.push(place(a.0 * p + x * q + b.0 * r, a.1 * p + y * q + b.1 * r));
        }
    }
    outline
}

/// Non-interactive board for the annotation preview.
///
/// Shares the piece glyphs and square colours with [`view`] but has no
/// press/drag handlers, candidate arrows, evaluation badge, last-move
/// selection state. `last` marks the squares of the last move. Its keys use a distinct `preview-square-`
/// prefix so it never collides with the review board's accessibility tree.
/// `board_label` describes which real position is displayed. `id` names the
/// board among those of the window: it is built again only when it changes.
pub fn read_only(
    id: &str,
    pieces: [char; 64],
    last: Option<(usize, usize)>,
    flipped: bool,
    size: f32,
    board_label: String,
) -> El {
    let version = (pieces, last, flipped, size.to_bits(), board_label.clone());
    let build = move || el().child(position(pieces, last, flipped, size, board_label));
    el().size(size, size)
        .child(rune::memo(format!("board-{id}"), version, build))
}

fn position(
    pieces: [char; 64],
    last: Option<(usize, usize)>,
    flipped: bool,
    size: f32,
    board_label: String,
) -> El {
    let square_size = size / 8.0;
    let mut squares = Shape::new();
    let mut tiles = Vec::new();
    for rank in 0..8 {
        for file in 0..8 {
            let index = if flipped {
                63 - rank * 8 - file
            } else {
                rank * 8 + file
            };
            let (x, y) = (file as f32 * square_size, rank as f32 * square_size);
            let moved = last.is_some_and(|(from, to)| from == index || to == index);
            let corner = matches!(rank, 0 | 7) && matches!(file, 0 | 7);
            if !corner {
                let (right, bottom) = (x + square_size, y + square_size);
                squares = squares.fill(
                    [[x, y], [right, y], [right, bottom], [x, bottom]],
                    square_fill(rank, file),
                );
            }
            // Several of these boards share a page, so a square gets elements
            // only for what the shape under them does not draw.
            let marks = coordinates(rank, file, flipped, square_size, moved);
            if moved || corner || !marks.is_empty() {
                let mut tile = el()
                    .key(format!("preview-square-{index}"))
                    .absolute(x, y)
                    .size(square_size, square_size)
                    .children(marks)
                    .a11y_hidden();
                if moved || corner {
                    tile = tile
                        .corners(square_corners(rank, file, size))
                        .fill(if moved {
                            moved_fill()
                        } else {
                            square_fill(rank, file)
                        });
                }
                tiles.push(tile);
            }
            if let Some((body, lines, white)) = piece_style(pieces[index]) {
                let glyph = (square_size * 0.78).round();
                let inset = (square_size - glyph) / 2.0;
                let (fill, stroke) = piece_colors(white);
                for (part, icon, color) in [("body", body, fill), ("lines", lines, stroke)] {
                    tiles.push(
                        rune::icon(icon, glyph)
                            .key(format!("preview-{part}-{index}"))
                            .color(color)
                            .absolute(x + inset, y + inset)
                            .a11y_hidden(),
                    );
                }
            }
        }
    }
    el().key("preview-chessboard")
        .role("group")
        .label(board_label)
        .size(size, size)
        .shape(squares.view_box(size, size))
        .children(tiles)
}

pub fn player(
    name: &str,
    side: &str,
    image: Option<&rune::Image>,
    rating: &Option<String>,
    k: &Kit,
    size: f32,
) -> El {
    player_with(name, side, image, rating, None, k, size)
}

/// Height of the row naming a player beside the board.
const PLAYER_ROW: f32 = 32.0;

/// [`player`] with the accuracy of an analyzed game beside the side's name.
pub fn player_with(
    name: &str,
    side: &str,
    image: Option<&rune::Image>,
    rating: &Option<String>,
    accuracy: Option<f64>,
    k: &Kit,
    size: f32,
) -> El {
    let avatar_size = PLAYER_ROW;
    let fallback = name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let mut avatar = el()
        .size(avatar_size, avatar_size)
        .radius(k.radius.md)
        .fill(k.c.layer_02)
        .center();
    if let Some(image) = image.filter(|image| image.is_ready() && image.error().is_none()) {
        avatar = avatar.pixels_fit(image.pixels(), rune::SurfaceFit::Fill);
    } else {
        avatar = avatar.child(label(fallback, 13.0, k.c.text_muted));
    }
    row()
        .w(size)
        .h(avatar_size)
        .gap(10.0)
        .center_y()
        .child(avatar.a11y_hidden())
        .child(
            label(name, 13.0, k.c.text_base).truncate().max_w(
                (size
                    - avatar_size
                    - if accuracy.is_some() && size >= 420.0 {
                        176.0
                    } else {
                        132.0
                    })
                .max(40.0),
            ),
        )
        .child(rating.as_ref().map_or_else(el, |rating| {
            label(rating, 12.0, k.c.text_base)
                .truncate()
                .max_w(52.0)
                .help(rating)
        }))
        .child(el().grow(1.0))
        // Beside a small board the accuracy matters more than a side the
        // pieces already show.
        .children((accuracy.is_none() || size >= 420.0).then(|| label(side, 10.0, k.c.text_muted)))
        .children(accuracy.map(|value| {
            super::ui::mono(format!("{value:.1}%"), 12.0, k.c.text_base)
                .label(format!("Acurácia das {}: {value:.1}%", side.to_lowercase()))
                .help("Acurácia")
                .px(7.0)
                .py(3.0)
                .radius(k.radius.md)
                .fill(k.c.layer_02)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_moves_along_one_line_share_a_ray() {
        // a2 to a3 and a4, then b3, and a1 behind it.
        assert!(super::same_ray((48, 40), (48, 32)));
        assert!(!super::same_ray((48, 40), (48, 41)));
        assert!(!super::same_ray((48, 40), (48, 56)));
        assert!(!super::same_ray((48, 40), (49, 41)));
    }

    #[test]
    fn an_arrow_leaves_the_piece_visible_and_ends_inside_its_target() {
        for (dx, dy) in [(0.0, -1.0), (0.0, -2.0), (1.0, 2.0), (-7.0, 7.0)] {
            let (square, from) = (100.0, [400.0, 400.0]);
            let to = [from[0] + dx * square, from[1] + dy * square];
            let outline = super::arrow_outline(from, to, square, 0.0);
            let nearest = |center: [f32; 2]| {
                outline
                    .iter()
                    .map(|p| (p[0] - center[0]).hypot(p[1] - center[1]))
                    .fold(f32::INFINITY, f32::min)
            };
            assert!(nearest(from) >= square * 0.37, "covers the moving piece");
            assert!(nearest(to) <= square * 0.15, "stops short of the target");
        }
    }

    #[test]
    fn dragging_from_an_empty_target_does_not_play_the_selected_piece() {
        let mut rt = crate::tests::runtime();
        for key in ["session-1", "square-e2"] {
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
        }
        assert_eq!(rt.state.selected_square(), Some(52));
        let from = rt.find("square-e4").unwrap();
        let to = rt.find("square-e5").unwrap();
        rt.pointer_down(from.0, from.1);
        rt.pointer_move(to.0, to.1);
        rt.pointer_up(to.0, to.1);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.selected_square(), Some(52));
        assert!(rt.state.active_variation().is_none());
    }

    #[test]
    fn drops_respect_orientation_and_ignore_same_square_or_outside() {
        for size in [28.0, 96.0] {
            let half = size / 2.0;
            assert_eq!(drop_target(52, false, size, half, -1.5 * size), Some(36));
            assert_eq!(drop_target(52, true, size, half, 2.5 * size), Some(36));
            assert_eq!(drop_target(52, false, size, half, half), None);
            assert_eq!(drop_target(0, false, size, -0.1, half), None);
            assert_eq!(drop_target(0, true, size, size, half), None);
        }
    }

    #[test]
    fn square_centers_follow_orientation() {
        assert_eq!(square_center(0, false, 10.0), [5.0, 5.0]);
        assert_eq!(square_center(0, true, 10.0), [75.0, 75.0]);
        assert_eq!(square_center(63, false, 10.0), [75.0, 75.0]);
    }

    #[test]
    fn every_piece_letter_has_a_style_and_name() {
        for piece in "KQRBNPkqrbnp".chars() {
            let (_, _, white) = piece_style(piece).expect("styled piece");
            assert_eq!(white, piece.is_ascii_uppercase());
            assert_ne!(piece_name(piece), "vazia");
        }
        assert!(piece_style('.').is_none());
        assert_ne!(square_fill(0, 0), square_fill(0, 1));
    }

    #[test]
    fn coordinates_label_the_left_and_bottom_edges() {
        let count = |rank, file, size| coordinates(rank, file, false, size, false).len();
        assert_eq!(count(7, 0, 50.0), 2);
        assert_eq!((count(0, 0, 50.0), count(7, 7, 50.0)), (1, 1));
        assert_eq!((count(0, 7, 50.0), count(3, 3, 50.0)), (0, 0));
        assert_eq!(count(7, 0, 22.0), 0, "a thumbnail has no room for them");
    }

    #[test]
    fn only_the_board_corners_are_rounded() {
        let rounded = (0..64)
            .filter(|i| square_corners(i / 8, i % 8, 400.0) != [0.0; 4])
            .collect::<Vec<_>>();
        assert_eq!(rounded, [0, 7, 56, 63]);
        assert_eq!(square_corners(0, 7, 400.0), [0.0, 8.0, 0.0, 0.0]);
        assert_eq!(square_corners(7, 0, 160.0), [0.0, 0.0, 0.0, 8.0]);
    }
}
