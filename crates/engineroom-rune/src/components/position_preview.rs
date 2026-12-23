//! Board shown beside a setup form, so the page previews the position it is about.
use super::{board, ui};
use crate::{game::Game, layout::Layout};
use rune::{El, col, row};
use rune_kit::Kit;

const GAP: f32 = 32.0;
/// Narrowest content area that keeps both a usable form and a readable board.
const MIN_CONTENT: f32 = 900.0;
const MAX_CONTENT: f32 = 1160.0;
const MIN_BOARD: f32 = 280.0;
const MAX_BOARD: f32 = 480.0;
/// Player rows, coordinates, caption and gaps around the board.
const CHROME: f32 = 170.0;

/// Board side for a page with a preview, or `None` when the form needs the
/// whole width (narrow or short windows).
pub fn board_size(layout: Layout) -> Option<f32> {
    let padding = layout.padding() * 2.0;
    let content = layout.width - padding;
    if content < MIN_CONTENT {
        return None;
    }
    let size = (content.min(MAX_CONTENT) * 0.41)
        .min(layout.height - padding - CHROME)
        .min(MAX_BOARD);
    (size >= MIN_BOARD).then(|| (size / 8.0).floor() * 8.0)
}

/// Lays out `form` beside `preview`, or alone when there is no room for it.
pub fn page(
    key: &str,
    form: El,
    form_width: f32,
    preview: Option<(f32, El)>,
    layout: Layout,
) -> El {
    let Some((size, preview)) = preview else {
        return ui::page(key, form, layout.padding(), form_width);
    };
    let content = layout.width - layout.padding() * 2.0;
    let form_width = (content.min(MAX_CONTENT) - GAP - size).min(form_width);
    ui::page(
        key,
        row()
            .items_start()
            .gap(GAP)
            .child(form.key("form").grow(1.0).min_w(0.0))
            .child(preview.key("position-preview").w(size)),
        layout.padding(),
        form_width + GAP + size,
    )
}

/// The final position of `game` between its players, seen from `flipped`'s side.
pub fn game(game: &Game, flipped: bool, size: f32, caption: &str, k: &Kit) -> El {
    let player = |white: bool| {
        let (name, side) = if white {
            (&game.white, "Brancas")
        } else {
            (&game.black, "Pretas")
        };
        // Unnamed players already read as their side.
        let side = if name == side { "" } else { side };
        board::player(
            name,
            side,
            None,
            &game.ratings[usize::from(!white)],
            k,
            size,
            true,
        )
    };
    col()
        .gap(8.0)
        .child(player(flipped))
        .child(board::read_only(
            game.board(game.moves.len()),
            flipped,
            size,
            format!("Posição: {} × {}", game.white, game.black),
            k,
        ))
        .child(player(!flipped))
        .child(
            ui::label(caption, 12.0, k.c.text_muted)
                .key("position-caption")
                .wrap()
                .w_full(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_needs_room_beside_the_form() {
        assert_eq!(board_size(Layout::new([700.0, 900.0])), None);
        assert_eq!(board_size(Layout::new([1200.0, 420.0])), None);
        for (width, height) in [(984.0, 836.0), (1200.0, 884.0), (2400.0, 1300.0)] {
            let size = board_size(Layout::new([width, height])).expect("room for a board");
            assert_eq!(size % 8.0, 0.0);
            assert!((MIN_BOARD..=MAX_BOARD).contains(&size));
        }
    }
}
