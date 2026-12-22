//! Board and player tags. Position data comes from the validated PGN preview.

use super::{pieces, review_feedback, ui::label};
use crate::{
    review_data,
    state::{FrameAnalysis, State},
    variation,
};
use rune::{El, LineCap, Phase, Shape, col, el, icon, oklch, row};
use rune_kit::Kit;
use shakmaty::Position;
pub fn view(s: &State, k: &Kit, size: f32, frame: &FrameAnalysis<'_>) -> El {
    // The board palette stays constant across themes, so its markers do too.
    let move_ink = rune::color::hex("#292722").unwrap();
    let square_size = size / 8.0;
    let puzzle = s.page == crate::state::Page::Puzzles;
    let motion = if puzzle && !s.preferences.reduced_motion {
        s.puzzles.round.motion.frame()
    } else {
        None
    };
    let mut moving = Vec::new();
    let pieces = if let Some(step) = motion {
        variation::board(&step.position)
    } else if puzzle || s.page == crate::state::Page::Play || s.active_variation().is_some() {
        variation::board(s.position())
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
    } else {
        frame.last_move()
    };
    let mut targets = [false; 64];
    if let Some(source) = s.selected_square() {
        for m in s.position().legal_moves() {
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
            let (piece_icon, piece_name) = match piece {
                'K' => (
                    Some((&pieces::KING_BODY, &pieces::KING_LINES, true)),
                    "Rei branco",
                ),
                'Q' => (
                    Some((&pieces::QUEEN_BODY, &pieces::QUEEN_LINES, true)),
                    "Dama branca",
                ),
                'R' => (
                    Some((&pieces::ROOK_BODY, &pieces::ROOK_LINES, true)),
                    "Torre branca",
                ),
                'B' => (
                    Some((&pieces::BISHOP_BODY, &pieces::BISHOP_LINES, true)),
                    "Bispo branco",
                ),
                'N' => (
                    Some((&pieces::KNIGHT_BODY, &pieces::KNIGHT_LINES, true)),
                    "Cavalo branco",
                ),
                'P' => (
                    Some((&pieces::PAWN_BODY, &pieces::PAWN_LINES, true)),
                    "Peão branco",
                ),
                'k' => (
                    Some((&pieces::KING_BODY, &pieces::KING_LINES, false)),
                    "Rei preto",
                ),
                'q' => (
                    Some((&pieces::QUEEN_BODY, &pieces::QUEEN_LINES, false)),
                    "Dama preta",
                ),
                'r' => (
                    Some((&pieces::ROOK_BODY, &pieces::ROOK_LINES, false)),
                    "Torre preta",
                ),
                'b' => (
                    Some((&pieces::BISHOP_BODY, &pieces::BISHOP_LINES, false)),
                    "Bispo preto",
                ),
                'n' => (
                    Some((&pieces::KNIGHT_BODY, &pieces::KNIGHT_LINES, false)),
                    "Cavalo preto",
                ),
                'p' => (
                    Some((&pieces::PAWN_BODY, &pieces::PAWN_LINES, false)),
                    "Peão preto",
                ),
                _ => (None, "vazia"),
            };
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
                .fill(if (rank + file) % 2 == 0 {
                    oklch(0.86, 0.025, 88.0)
                } else {
                    oklch(0.59, 0.055, 125.0)
                });
            tile = tile
                .role("button")
                .focusable(true)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.click_square(index);
                    crate::reveal_move(s, tx);
                })
                .on_drag(move |s: &mut State, d, tx| match d.phase {
                    Phase::Up if !d.cancelled() && d.dx.hypot(d.dy) > 6.0 => {
                        let to_file = file as i32 + (d.x / square_size).floor() as i32;
                        let to_rank = rank as i32 + (d.y / square_size).floor() as i32;
                        if (0..8).contains(&to_file) && (0..8).contains(&to_rank) {
                            let target = to_rank as usize * 8 + to_file as usize;
                            // A second press would deselect the piece being dragged.
                            if s.selected_square() != Some(index) {
                                s.click_square(index);
                            }
                            s.click_square(if s.flipped() { 63 - target } else { target });
                            crate::reveal_move(s, tx);
                        }
                    }
                    _ => {}
                });
            if last.is_some_and(|(from, to)| from == index || to == index) {
                tile = tile.fill(oklch(0.75, 0.11, 92.0));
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
                let (fill, stroke) = if white {
                    (rune::color::hex("#f5f1e8").unwrap(), move_ink)
                } else {
                    (
                        rune::color::hex("#302e2a").unwrap(),
                        rune::color::hex("#d3c9b7").unwrap(),
                    )
                };
                let piece = el()
                    .size(sz, sz)
                    .child(icon(body, sz).color(fill).absolute(0.0, 0.0))
                    .child(icon(lines, sz).color(stroke).absolute(0.0, 0.0))
                    .inert()
                    .a11y_hidden();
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
    if !puzzle && s.page != crate::state::Page::Play && s.preferences.live_engine {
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
            let center = |index: usize| {
                let index = if s.flipped() { 63 - index } else { index };
                [
                    (index % 8) as f32 * square_size + square_size / 2.0,
                    (index / 8) as f32 * square_size + square_size / 2.0,
                ]
            };
            let start = center(from);
            let end = center(to);
            let dx = end[0] - start[0];
            let dy = end[1] - start[1];
            let len = dx.hypot(dy).max(1.0);
            let ux = dx / len;
            let uy = dy / len;
            let shared = candidates
                .iter()
                .take(i)
                .filter(|candidate| candidate.is_some_and(|m| review_data::squares(m).0 == from))
                .count();
            let offset = shared as f32 * square_size * 0.12;
            let start = [
                start[0] + ux * square_size * 0.24 - uy * offset,
                start[1] + uy * square_size * 0.24 + ux * offset,
            ];
            let end = [
                end[0] - ux * square_size * 0.18 - uy * offset,
                end[1] - uy * square_size * 0.18 + ux * offset,
            ];
            let tip = square_size * 0.26;
            let arrow = Shape::new()
                .line(start, end, square_size * 0.1, LineCap::Round, color)
                .fill(
                    vec![
                        end,
                        [
                            end[0] - ux * tip - uy * tip * 0.6,
                            end[1] - uy * tip + ux * tip * 0.6,
                        ],
                        [
                            end[0] - ux * tip + uy * tip * 0.6,
                            end[1] - uy * tip - ux * tip * 0.6,
                        ],
                    ],
                    color,
                );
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
    col()
        .gap(7.0)
        .child(board)
        .child((0..8).fold(row().w(size), |line, file| {
            let file = if s.flipped() { 7 - file } else { file };
            line.child(el().w(square_size).center().child(label(
                ((b'a' + file) as char).to_string(),
                10.0,
                k.c.text_muted,
            )))
        }))
}
pub fn player(
    name: &str,
    side: &str,
    image: Option<&rune::Image>,
    rating: &Option<String>,
    k: &Kit,
    size: f32,
    compact: bool,
) -> El {
    let avatar_size = if compact { 32.0 } else { 40.0 };
    let fallback = name
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let mut avatar = el()
        .size(avatar_size, avatar_size)
        .radius(if compact { 6.0 } else { 8.0 })
        .fill(k.c.layer_01)
        .center();
    if let Some(image) = image.filter(|image| image.is_ready() && image.error().is_none()) {
        avatar = avatar.pixels_fit(image.pixels(), rune::SurfaceFit::Fill);
    } else {
        avatar = avatar.child(label(fallback, 11.0, k.c.text_base));
    }
    row()
        .w(size)
        .h(avatar_size)
        .gap(10.0)
        .center_y()
        .child(avatar.a11y_hidden())
        .child(
            label(name, 13.0, k.c.text_base)
                .truncate()
                .max_w((size - avatar_size - 132.0).max(40.0)),
        )
        .child(
            rating
                .as_ref()
                .map_or_else(el, |rating| label(rating, 12.0, k.c.text_base)),
        )
        .child(el().grow(1.0))
        .child(label(side, 10.0, k.c.text_muted))
}
