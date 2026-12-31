//! Board shown beside a setup form, so the page previews the position it is about.
use super::{board, ui};
use crate::{game::Game, layout::Layout};
use rune::{El, ScrollSpec, col, row};
use rune_kit::Kit;

const GAP: f32 = 32.0;
/// Narrowest content area that keeps both a usable form and a readable board.
const MIN_CONTENT: f32 = 700.0;
const MIN_BOARD: f32 = 280.0;
const MAX_BOARD: f32 = 360.0;
/// Bar, player rows, coordinates, caption, action and the gaps around them.
const CHROME: f32 = 250.0;

fn content_width(layout: Layout) -> f32 {
    (layout.width - layout.padding() * 2.0).min(ui::WIDE_COLUMN)
}

/// Board side for a page with a preview, or `None` when the form needs the
/// whole width (narrow or short windows).
pub fn board_size(layout: Layout) -> Option<f32> {
    let content = content_width(layout);
    if content < MIN_CONTENT {
        return None;
    }
    let size = (content * 0.42).min(layout.height - CHROME).min(MAX_BOARD);
    (size >= MIN_BOARD).then(|| (size / 8.0).floor() * 8.0)
}

/// Width left for the form of [`Setup`].
pub fn form_width(layout: Layout) -> f32 {
    content_width(layout) - board_size(layout).map_or(0.0, |size| size + GAP)
}

/// A page that prepares something about a position.
pub struct Setup {
    pub key: &'static str,
    pub form: El,
    /// The board and its side, from [`board_size`].
    pub preview: Option<(f32, El)>,
    /// What the page is for. Under the board it never scrolls away.
    pub action: El,
    /// Whatever follows the form and may be long.
    pub tail: Option<El>,
}

impl Setup {
    pub fn build(self, layout: Layout) -> El {
        let padding = layout.padding();
        // The parts keep their own keys inside these.
        let part = |key: &'static str, part: El| col().key(key).w_full().child(part);
        let action = part("setup-action", self.action);
        let form = part("form", self.form);
        let tail = self.tail.map(|tail| part("setup-tail", tail));
        let Some((size, preview)) = self.preview else {
            let content = col().gap(16.0).child(form).child(action).children(tail);
            return ui::page(self.key, content, padding, ui::WIDE_COLUMN);
        };
        // Room for the focus ring inside the scrolling column.
        const RING: f32 = 4.0;
        let form = col()
            .key("setup-form")
            .grow(1.0)
            .w(0.0)
            .h_full()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                col()
                    .key("setup-content")
                    .w_full()
                    .px(RING)
                    .pt(padding.min(24.0))
                    .pb(padding)
                    .gap(20.0)
                    .child(form)
                    .children(tail),
            );
        let aside = col()
            .key("setup-aside")
            .w(size)
            .pt(padding.min(24.0))
            .gap(16.0)
            .child(preview.key("position-preview").w(size))
            .child(action);
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(padding)
            .justify_center()
            .child(
                row()
                    .key(self.key)
                    .grow(1.0)
                    .max_w(ui::WIDE_COLUMN)
                    .h_full()
                    .gap(GAP - RING * 2.0)
                    .child(form)
                    .child(aside),
            )
    }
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
        )
    };
    col()
        .gap(8.0)
        .child(player(flipped))
        .child(board::read_only(
            "setup",
            game.board(game.moves.len()),
            game.last_move(game.moves.len()),
            flipped,
            size,
            format!("Posição: {} × {}", game.white, game.black),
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

#[cfg(test)]
mod transitions {
    use crate::{
        features::export::{PolicyChoice, PreviewStatus},
        fixtures,
        tests::runtime,
    };

    fn check_change(setup: bool, key: &str) {
        let mut rt = runtime();
        if setup {
            rt.state.open_play_setup();
        } else {
            rt.state = fixtures::preview_scene(PolicyChoice::Worksheet, PreviewStatus::Ready);
        }
        rt.invalidate();
        for _ in 0..30 {
            rt.frame(1. / 60.);
        }
        let snapshot = |rt: &rune::Runtime<crate::state::State>| {
            (0..64)
                .filter_map(|i| {
                    rt.presented(&format!("preview-body-{i}"))
                        .map(|frame| (i, frame))
                })
                .collect::<Vec<_>>()
        };
        let before = snapshot(&rt);
        let (x, y) = rt.find(key).expect("control");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1. / 60.);
        let first = snapshot(&rt);
        for _ in 0..40 {
            rt.frame(1. / 60.);
        }
        let last = snapshot(&rt);
        assert!(!last.is_empty());
        assert_ne!(before, last);
        assert!(first == last, "preview mixes positions after {key}");
    }

    #[test]
    fn worksheet_changes_position_in_one_frame() {
        check_change(false, "preview-next");
    }

    #[test]
    fn choosing_black_flips_preview_in_one_frame() {
        check_change(true, "play-color/segment1");
    }
}
