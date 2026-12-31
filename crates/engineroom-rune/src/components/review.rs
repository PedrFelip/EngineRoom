//! Full review presentation with deterministic fixture scenes and legal board exploration.
use super::{board, review_analysis, review_feedback, review_graph, review_summary, ui};
use crate::{
    layout::Layout,
    review_data::Classification,
    state::{FrameAnalysis, Page, ReviewTab, State},
};
use rune::{Color, Cursor, Drag, El, GrowthSpec, Icon, Phase, ScrollSpec, col, el, row};
use rune_kit::{
    Button, ButtonVariant, Callout, ControlSize, Dialog, IconButton, IconButtonVariant, Kit, Menu,
    MenuItem, SegmentedControl,
};
use shakmaty::Position;
use std::{borrow::Cow, rc::Rc};

// Primer Octicons, MIT; attribution is bundled in assets/OCTICONS-LICENSE.txt.
static SIDEBAR_EXPAND: Icon = Icon {
    name: "sidebar-expand",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../../assets/sidebar-expand-16.svg"),
        "</g>"
    ),
};
static SIDEBAR_COLLAPSE: Icon = Icon {
    name: "sidebar-collapse",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../../assets/sidebar-collapse-16.svg"),
        "</g>"
    ),
};

pub(super) fn panel_toggle(s: &State, k: &Kit) -> El {
    ui::icon_feedback(
        IconButton::new(if s.review_sidebar.is_open() {
            &SIDEBAR_COLLAPSE
        } else {
            &SIDEBAR_EXPAND
        })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .label(if s.review_sidebar.is_open() {
            "Ocultar painéis da revisão"
        } else {
            "Mostrar painéis da revisão"
        })
        .help(if s.review_sidebar.is_open() {
            "Ocultar painéis da revisão"
        } else {
            "Mostrar painéis da revisão"
        })
        .shortcut("Ctrl+Alt+B")
        .expanded(s.review_sidebar.is_open())
        .build(k),
        k,
    )
    .key("focus-board")
    .on_press(|s: &mut State| s.review_sidebar.toggle())
}

/// Right-docked pane: Play's inspector, the training or preview panel while
/// one of those modes is open, otherwise the review inspector.
pub fn docked_sidebar(s: &State, k: &Kit, layout: Layout, frame: &FrameAnalysis<'_>) -> El {
    if s.page == Page::Play {
        return docked_pane(
            s,
            k,
            "review-sidebar-pane",
            "review-sidebar-grip",
            "Redimensionar painéis da revisão",
            "focus-board",
            super::play::inspector(s, k, true),
        );
    }
    if s.training_active() {
        return super::training::docked_sidebar(s, k);
    }
    if s.preview_open() {
        return super::preview::docked_sidebar(s, k);
    }
    docked_pane(
        s,
        k,
        "review-sidebar-pane",
        "review-sidebar-grip",
        "Redimensionar painéis da revisão",
        "focus-board",
        inspector(s, k, false, layout, frame),
    )
}

/// Shared right-docked pane frame: a resize grip and a content pane. Review,
/// training and preview all use the review sidebar width, so they share one
/// resizable right slot.
pub(crate) fn docked_pane(
    s: &State,
    k: &Kit,
    pane_key: &str,
    grip_key: &str,
    grip_label: &str,
    focus_return: &str,
    content: El,
) -> El {
    row()
        .key(pane_key)
        .w(s.review_sidebar.width() + 10.0)
        .h_full()
        .child(resize_grip(s, k, grip_key, grip_label, focus_return))
        .child(content.w(s.review_sidebar.width()).h_full())
}

fn resize_grip(s: &State, k: &Kit, key: &str, label: &str, focus_return: &str) -> El {
    col()
        .key(key)
        .focus_return(focus_return)
        .role("separator")
        .label(label)
        .range_value(
            s.review_sidebar.width() as f64,
            s.review_sidebar.min_width() as f64,
            s.review_sidebar.max_width() as f64,
        )
        .range_step(8.0)
        .w(10.0)
        .h_full()
        .cursor(Cursor::ResizeColumn)
        .items_center()
        .fill(Color::TRANSPARENT)
        // The only edge between the page and its panel.
        .child(el().w(1.0).h_full().fill(k.c.border_weak).inert())
        .help("Arraste ou use as setas para ajustar. Duplo clique restaura a largura.")
        .on_drag(|s: &mut State, d: &mut Drag, tx| match d.phase {
            Phase::Down => d.data = s.review_sidebar.width(),
            Phase::Move => {
                tx.instant();
                s.review_sidebar.set_width(d.data - d.dx);
            }
            Phase::Up => {
                if d.cancelled() {
                    s.review_sidebar.set_width(d.data);
                }
            }
        })
        .on_double_press(|s: &mut State| s.review_sidebar.reset_width())
        .on_step(|s: &mut State, steps, _| {
            s.review_sidebar
                .set_width(s.review_sidebar.width() + steps as f32 * 8.0)
        })
}

/// Shared surface for a docked inspector panel. Concrete panels provide
/// their own key, label and focus-return target, then append content.
pub(crate) fn inspector_surface(key: &str, label: &str, focus_return: &str) -> El {
    col()
        .key(key)
        .role("region")
        .label(label)
        .focus_return(focus_return)
        .min_h(0.0)
        .px(16.0)
        .pt(4.0)
        .pb(12.0)
        .gap(12.0)
}

macro_rules! octicon {
    ($name:ident, $file:literal, $label:literal) => {
        pub(super) static $name: Icon = Icon {
            name: $label,
            view: 16.0,
            body: concat!(
                "<g fill=\"currentColor\" stroke=\"none\">",
                include_str!($file),
                "</g>"
            ),
        };
    };
}
octicon!(
    FIRST,
    "../../../../assets/move-to-start-16.svg",
    "move-to-start"
);
octicon!(
    PREVIOUS,
    "../../../../assets/chevron-left-16.svg",
    "chevron-left"
);
octicon!(
    NEXT,
    "../../../../assets/chevron-right-16.svg",
    "chevron-right"
);
octicon!(LAST, "../../../../assets/move-to-end-16.svg", "move-to-end");
octicon!(
    FLIP,
    "../../../../assets/arrow-switch-16.svg",
    "arrow-switch"
);

pub(super) fn flip_button(s: &State, k: &Kit) -> El {
    ui::icon_feedback(
        IconButton::new(&FLIP)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Large)
            .label("Virar tabuleiro")
            .help("Virar tabuleiro")
            .shortcut(crate::shortcuts::FLIP)
            .on_press(|s: &mut State| s.flip_board())
            .build(k),
        k,
    )
    .key("flip")
    .checked(s.flipped())
    .size(32.0, 32.0)
}

/// The bar's lead over a board: who plays, then the quieter detail. A short
/// bar cuts the detail first, or the names when the detail is `news`.
pub(super) fn players_title(s: &State, detail: El, news: bool, k: &Kit) -> El {
    let game = s.displayed_game();
    let detail = if news {
        row().child(detail)
    } else {
        col().grow(1.0).w(0.0).child(detail.truncate())
    };
    row()
        .key("players-title")
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .center_y()
        .child(
            rune::text(format!("{} × {}", game.white, game.black))
                .font(k.ty.ui_medium)
                .color(k.c.text_base)
                .truncate()
                .min_w(0.0)
                .shrink()
                .key("bar-title"),
        )
        .child(detail.key("bar-detail"))
}

pub(super) fn playback(s: &State, k: &Kit) -> El {
    let (position, total) = if s.page == Page::Play {
        (s.play.cursor(), s.displayed_game().moves.len())
    } else {
        s.active_variation()
            .map_or((s.ply(), s.game().moves.len()), |i| {
                let variation = &s.variations()[i];
                let start = variation.branch_from.map_or(0, |(_, cursor)| cursor);
                (
                    variation.cursor.saturating_sub(start),
                    variation.len().saturating_sub(start),
                )
            })
    };
    let counter = s.active_variation().map_or_else(
        || format!("{position:02} / {total}"),
        |i| format!("V{} {position}/{total}", i + 1),
    );
    let nav = |key: &str,
               label: &str,
               shortcut: &str,
               icon: &'static Icon,
               disabled: bool,
               action: fn(&mut State)| {
        ui::icon_feedback(
            IconButton::new(icon)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Large)
                .label(label)
                .help(label)
                .shortcut(shortcut)
                .disabled(disabled)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    action(s);
                    crate::reveal_move(s, tx);
                })
                .build(k),
            k,
        )
        .key(key)
        .size(32.0, 32.0)
    };
    row()
        .key("playback")
        .role("group")
        .label("Navegação do tabuleiro")
        .gap(6.0)
        .center_y()
        .h(36.0)
        .child(
            row()
                .key("move-navigation")
                .role("group")
                .label("Navegar pelos lances")
                .gap(0.0)
                .padding(1.0)
                .center_y()
                .radius(k.radius.md)
                .fill(ui::well(k))
                .child(nav(
                    "first",
                    "Primeiro lance",
                    "Home",
                    &FIRST,
                    position == 0,
                    State::first,
                ))
                .child(nav(
                    "previous",
                    "Lance anterior",
                    "←",
                    &PREVIOUS,
                    position == 0 && s.active_variation().is_none(),
                    State::previous,
                ))
                .child(
                    ui::mono(counter, 12.0, k.c.text_muted)
                        .key("move-counter")
                        .role("status")
                        .label(s.active_variation().map_or_else(
                            || format!("Meio-lance {position} de {total}"),
                            |i| format!("Variação {}, meio-lance {position} de {total}", i + 1),
                        ))
                        .w(72.0)
                        .center(),
                )
                .child(nav(
                    "next",
                    "Próximo lance",
                    "→",
                    &NEXT,
                    position >= total,
                    State::next,
                ))
                .child(nav(
                    "last",
                    "Último lance",
                    "End",
                    &LAST,
                    position >= total,
                    State::last,
                )),
        )
        .children(s.active_variation().map(|_| {
            ui::icon_feedback(
                IconButton::new(&super::icons::RETURN)
                    .variant(IconButtonVariant::GhostMuted)
                    .control_size(ControlSize::Large)
                    .label("Voltar à partida")
                    .help("Voltar à partida")
                    .shortcut(crate::shortcuts::ESC)
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        s.return_to_game();
                        crate::reveal_move(s, tx);
                    })
                    .build(k),
                k,
            )
            .key("return-mainline")
            .size(32.0, 32.0)
        }))
        .children(s.active_variation().map(|_| {
            ui::icon_feedback(
                IconButton::new(if s.review.playing {
                    &super::icons::PAUSE
                } else {
                    &super::icons::PLAY
                })
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Large)
                .label(if s.review.playing {
                    "Pausar"
                } else {
                    "Reproduzir"
                })
                .help(if s.review.playing {
                    "Pausar"
                } else {
                    "Reproduzir"
                })
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.toggle_playback();
                    tx.wake_after(std::time::Duration::from_millis(50));
                })
                .build(k),
                k,
            )
            .key("pause-variation")
            .size(32.0, 32.0)
        }))
}
fn playing_page(s: &State) -> bool {
    s.page == Page::Play
}

pub(super) fn workspace(
    s: &State,
    k: &Kit,
    size: f32,
    compact: bool,
    // The panel is out of sight: what it says about the move goes under the board.
    alone: bool,
    frame: &FrameAnalysis<'_>,
) -> El {
    let accuracy = |white: bool| {
        let result = s.real_result().as_ref().filter(|_| !playing_page(s))?;
        Some(if white {
            result.accuracy.white
        } else {
            result.accuracy.black
        })
    };
    let row_width = if playing_page(s) && !s.play.game().is_some_and(|g| g.show_eval) {
        size
    } else {
        size + review_graph::METER_WIDTH + review_graph::METER_GAP
    };
    let game = s.displayed_game();
    let playing = s.page == Page::Play;
    let show_eval = if playing {
        s.play.game().is_some_and(|g| g.show_eval)
    } else {
        true
    };
    let ratings = if playing {
        &[None, None]
    } else {
        &game.ratings
    };
    let (top, bottom) = if s.flipped() {
        ((&game.white, "Brancas"), (&game.black, "Pretas"))
    } else {
        ((&game.black, "Pretas"), (&game.white, "Brancas"))
    };
    col()
        .key("board-workspace")
        .w_full()
        .items_center()
        .gap(4.0)
        .py(if compact { 2.0 } else { 8.0 })
        .child(board::player_with(
            top.0,
            top.1,
            if playing {
                None
            } else {
                s.avatar(if s.flipped() { 0 } else { 1 })
            },
            &ratings[if s.flipped() { 0 } else { 1 }],
            accuracy(s.flipped()),
            k,
            row_width,
        ))
        .child(
            col()
                .key("position-evaluation")
                .items_center()
                .gap(0.0)
                .child(
                    row()
                        .gap(review_graph::METER_GAP)
                        .items_start()
                        .children(show_eval.then(|| review_graph::meter(s, k, size, frame)))
                        .child(board::view(s, k, size, frame)),
                ),
        )
        .child(board::player_with(
            bottom.0,
            bottom.1,
            if playing {
                None
            } else {
                s.avatar(if s.flipped() { 1 } else { 0 })
            },
            &ratings[if s.flipped() { 1 } else { 0 }],
            accuracy(!s.flipped()),
            k,
            row_width,
        ))
        .children((alone && !playing).then(|| review_feedback::strip(s, k, row_width, frame)))
        .children(alone.then(|| playback(s, k)))
}
fn branches_at(s: &State, k: &Kit, root_ply: usize, indices: &[usize]) -> Option<El> {
    if indices.is_empty() {
        return None;
    }
    let mut branches = col()
        .key(format!("branches-{root_ply}"))
        .gap(8.0)
        .padding(10.0)
        .radius(k.radius.lg)
        .fill(k.c.layer_01);
    for &i in indices {
        let v = &s.variations()[i];
        let mut moves = row().gap(8.0).flex_wrap();
        let branch_start = v.branch_from.map_or(0, |(_, cursor)| cursor);
        for offset in branch_start..v.len() {
            let node = s.variations().node(i, offset + 1);
            let san = &node.san;
            let position = &s.variations().node(i, offset).position;
            let caption = format!(
                "{}{} {}",
                position.fullmoves(),
                if position.turn().is_black() {
                    "…"
                } else {
                    "."
                },
                san
            );
            let selected = s.visible_variation_cursor() == Some((i, offset + 1));
            let mut move_cell = row()
                .key(format!("variation-{i}-cell-{}", offset + 1))
                .gap(4.0)
                .center_y()
                .radius(k.radius.md)
                .motion(rune::Spring::new(0.18, 0.0))
                .fill(if selected {
                    ui::selected(k)
                } else {
                    Color::TRANSPARENT
                });
            move_cell = move_cell.child(
                Button::new(&caption)
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Large)
                    .build(k)
                    .key(format!("variation-{i}-move-{}", offset + 1))
                    .label(format!(
                        "Variação {}, {caption}{}",
                        i + 1,
                        if selected { ", lance atual" } else { "" }
                    ))
                    .fill(Color::TRANSPARENT)
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.go_to_variation(i, offset + 1);
                        crate::reveal_move(s, tx);
                    }),
            );
            if s.preferences.feedback
                && let Some(class) = &node.class
            {
                move_cell = move_cell.child(review_feedback::badge(
                    crate::state::display_classification(*class),
                ));
            }
            moves = moves.child(move_cell);
        }
        let origin = if let Some((parent, cursor)) = v.branch_from {
            if let Some(previous) = cursor.checked_sub(1) {
                let position = &s.variations().node(i, previous).position;
                format!(
                    "ramo de V{} após {}{} {}",
                    parent + 1,
                    position.fullmoves(),
                    if position.turn().is_black() {
                        "…"
                    } else {
                        "."
                    },
                    s.variations().node(i, cursor).san
                )
            } else {
                format!("ramo de V{} na origem", parent + 1)
            }
        } else if v.root_ply == 0 {
            "posição inicial".to_string()
        } else {
            let before = &s.game().positions()[v.root_ply - 1];
            format!(
                "após {}{} {}",
                before.fullmoves(),
                if before.turn().is_black() { "…" } else { "." },
                s.game().moves[v.root_ply - 1]
            )
        };
        branches = branches.child(
            col()
                .gap(4.0)
                .child(ui::label(
                    format!("Variação {} · {origin}", i + 1),
                    12.0,
                    k.c.text_muted,
                ))
                .child(moves),
        );
    }
    Some(branches)
}
/// Variation indices ordered by root ply in one contiguous buffer, read by a
/// forward cursor while the move list walks the plies in order. Transient
/// render data: a game without variations allocates nothing.
struct Branches {
    roots: Vec<usize>,
    indices: Vec<usize>,
    cursor: usize,
}

impl Branches {
    fn new(s: &State, playing: bool) -> Self {
        let mut pairs: Vec<(usize, usize)> = if playing {
            Vec::new()
        } else {
            s.variations()
                .iter()
                .enumerate()
                .map(|(index, variation)| (variation.root_ply, index))
                .collect()
        };
        pairs.sort_unstable();
        Self {
            roots: pairs.iter().map(|&(root, _)| root).collect(),
            indices: pairs.into_iter().map(|(_, index)| index).collect(),
            cursor: 0,
        }
    }

    fn skip_before(&mut self, ply: usize) {
        while self.roots.get(self.cursor).is_some_and(|&root| root < ply) {
            self.cursor += 1;
        }
    }

    /// Whether any variation branches at `ply` (plies are visited in order).
    fn any_at(&mut self, ply: usize) -> bool {
        self.skip_before(ply);
        self.roots.get(self.cursor) == Some(&ply)
    }

    /// The variations rooted at `ply`, consumed.
    fn take_at(&mut self, ply: usize) -> &[usize] {
        self.skip_before(ply);
        let start = self.cursor;
        while self.roots.get(self.cursor) == Some(&ply) {
            self.cursor += 1;
        }
        &self.indices[start..self.cursor]
    }
}

/// One row of the move list: a line of up to two moves, or the variations
/// branching at a ply. Rows are derived in one pass into one contiguous
/// buffer; only the rows near the viewport are built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MoveRow {
    /// The variations rooted at this ply.
    Branches(usize),
    /// Moves `start + 1 ..= start + len`; `split` when a branch cut a white
    /// line after its first move (a spacer keeps the columns aligned).
    Line {
        start: usize,
        len: usize,
        split: bool,
    },
}

impl MoveRow {
    pub(crate) fn key(self) -> String {
        match self {
            Self::Branches(root) => format!("branches-{root}"),
            Self::Line { start, .. } => format!("move-row-{}", start + 1),
        }
    }
}

/// The move list's rows for the displayed game.
fn build_rows(s: &State) -> Vec<MoveRow> {
    let game = s.displayed_game();
    let playing = s.page == Page::Play;
    let mut branches = Branches::new(s, playing);
    let mut rows = Vec::with_capacity(game.moves.len() / 2 + 2);
    if branches.any_at(0) {
        branches.take_at(0);
        rows.push(MoveRow::Branches(0));
    }
    let mut index = 0;
    while index < game.moves.len() {
        let start = index;
        let black = game.positions()[index].turn().is_black();
        let mut split = false;
        for _ in 0..if black { 1 } else { 2 } {
            if index >= game.moves.len() {
                break;
            }
            index += 1;
            if branches.any_at(index) {
                split = game.positions()[index - 1].turn().is_white();
                break;
            }
        }
        rows.push(MoveRow::Line {
            start,
            len: index - start,
            split,
        });
        if branches.any_at(index) {
            branches.take_at(index);
            rows.push(MoveRow::Branches(index));
        }
    }
    rows
}

/// Only the shape of the main line and branch roots affect row keys.
/// Turns alternate, so the initial side and ply count determine all turns.
/// Variation revisions are unique across sessions, including cloned arenas.
#[derive(Clone, Copy, Hash, Eq, PartialEq)]
struct RowShape {
    plies: usize,
    starts_black: bool,
    variations: u64,
}

#[derive(Default)]
pub(crate) struct MoveIndexCache(std::cell::RefCell<Option<Rc<MoveIndex>>>);

pub(crate) struct MoveIndex {
    shape: RowShape,
    rows: Vec<MoveRow>,
    by_ply: Vec<usize>,
}

pub(crate) fn move_index(s: &State) -> Rc<MoveIndex> {
    let game = s.displayed_game();
    let shape = RowShape {
        plies: game.moves.len(),
        starts_black: game.positions()[0].turn().is_black(),
        variations: if s.page == Page::Play {
            0
        } else {
            s.variations().revision()
        },
    };
    let mut cache = s.review.move_index.0.borrow_mut();
    if let Some(index) = cache.as_ref().filter(|index| index.shape == shape) {
        return Rc::clone(index);
    }
    let rows = build_rows(s);
    let mut by_ply = vec![0; shape.plies];
    for (i, row) in rows.iter().enumerate() {
        if let MoveRow::Line { start, len, .. } = *row {
            by_ply[start..start + len].fill(i);
        }
    }
    let index = Rc::new(MoveIndex {
        shape,
        rows,
        by_ply,
    });
    *cache = Some(Rc::clone(&index));
    index
}

#[cfg(test)]
impl MoveIndex {
    pub(crate) fn rows(&self) -> &[MoveRow] {
        &self.rows
    }
}

/// Key of the move-list row that shows `ply` on the main line.
pub(crate) fn move_row_key(s: &State, ply: usize) -> Option<String> {
    let index = move_index(s);
    let row = *index.by_ply.get(ply.checked_sub(1)?)?;
    Some(index.rows[row].key())
}

/// Estimated height of an unvisited row; measured rows keep their own.
const MOVE_ROW_HEIGHT: f32 = 34.0;

pub(super) fn move_list(s: &State, k: &Kit) -> El {
    let index = move_index(s);
    let keys = index.clone();
    // Rune only asks for every row's key when the rows themselves change.
    let version = index.shape;
    let kit = Rc::new(k.clone());
    col()
        .key("move-list")
        .w_full()
        .gap(2.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            index.rows.len(),
            MOVE_ROW_HEIGHT,
            move |_: &State, i| {
                Cow::Owned(
                    keys.rows
                        .get(i)
                        .map_or_else(|| format!("move-row-stale-{i}"), |row| row.key()),
                )
            },
            move |s: &State, i| match index.rows.get(i) {
                Some(&MoveRow::Branches(root)) => branch_row(s, &kit, root),
                Some(&MoveRow::Line { start, len, split }) => move_line(s, &kit, start, len, split),
                None => el(),
            },
        )
        .virtual_rows_version(version)
        .virtual_overscan(ui::LIST_OVERSCAN.0, ui::LIST_OVERSCAN.1)
}

fn branch_row(s: &State, k: &Kit, root: usize) -> El {
    let indices: Vec<usize> = s
        .variations()
        .iter()
        .enumerate()
        .filter(|(_, variation)| variation.root_ply == root)
        .map(|(index, _)| index)
        .collect();
    branches_at(s, k, root, &indices).unwrap_or_else(el)
}

fn move_line(s: &State, k: &Kit, start: usize, len: usize, split: bool) -> El {
    let game = s.displayed_game();
    let playing = s.page == Page::Play;
    let cursor = if playing { s.play.cursor() } else { s.ply() };
    let Some(position) = game.positions().get(start) else {
        return el();
    };
    let mut line = row().gap(6.0).center_y().child(
        ui::mono(
            format!(
                "{}{}",
                position.fullmoves(),
                if position.turn().is_black() {
                    "…"
                } else {
                    "."
                }
            ),
            12.0,
            k.c.text_muted,
        )
        .w(32.0),
    );
    if position.turn().is_black() {
        line = line.child(el().grow(1.0));
    }
    for index in start..(start + len).min(game.moves.len()) {
        let position = &game.positions()[index];
        let ply = index + 1;
        let notation = &game.moves[index];
        let selected = cursor == ply
            && s.active_variation()
                .is_none_or(|i| s.variations()[i].cursor == 0);
        let mut cell = k
            .interactive(row())
            .key(format!("move-{ply}"))
            .role("button")
            .focusable(true)
            .label(format!(
                "{}{} {}{}",
                position.fullmoves(),
                if game.positions()[index].turn().is_black() {
                    "…"
                } else {
                    "."
                },
                notation,
                if selected { ", lance atual" } else { "" }
            ))
            .grow(1.0)
            .min_w(0.0)
            .h(32.0)
            .px(8.0)
            .gap(5.0)
            .center_y()
            .radius(k.radius.md)
            .fill(if selected {
                ui::selected(k)
            } else {
                Color::TRANSPARENT
            })
            .child(
                rune::text(notation)
                    .font(k.ty.ui_medium)
                    .color(if !playing && s.awaits_analysis(ply) {
                        k.c.text_muted
                    } else {
                        k.c.text_base
                    })
                    .grow(1.0)
                    .center()
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                s.go_to(ply);
                crate::reveal_move(s, tx);
            });
        let class = if playing {
            s.play
                .game()
                .filter(|g| g.show_feedback)
                .and_then(|g| g.training_classification(ply))
        } else if s.preferences.feedback {
            // The list points at what to look into; the card names every move.
            s.classification(ply)
                .filter(|class| class.critical() || *class == Classification::Inaccuracy)
        } else {
            None
        };
        if let Some(class) = class {
            cell = cell.child(review_feedback::badge(class));
        }
        line = line.child(cell);
    }
    if split {
        line = line.child(el().grow(1.0));
    }
    line
}
fn moves_panel(s: &State, k: &Kit) -> El {
    let mut content = col().gap(12.0);
    if s.active_variation().is_none()
        && let Some(verification) = s
            .ply()
            .checked_sub(1)
            .and_then(|index| s.real_result().as_ref()?.moves.get(index))
            .and_then(|decision| decision.critical_verification.as_ref())
        && !verification.pending_plies.is_empty()
    {
        content = content.child(
            rune::text("Verificação crítica incompleta para este lance.")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        );
    }
    content = content.child(move_list(s, k));
    content
}
/// The analysis itself while it runs or fails; the visible move once it is done.
fn status(s: &State, k: &Kit, frame: &FrameAnalysis<'_>) -> Option<El> {
    if let Some(error) = s.review_error() {
        return Some(
            Callout::danger()
                .title("Não foi possível concluir a análise.")
                .description(error.as_str())
                .action(
                    ui::button("retry-analysis", "Tentar novamente", k)
                        .on_press(State::retry_review),
                )
                .role("alert")
                .build(k)
                .key("analysis-error")
                .w_full(),
        );
    }
    if let Some((done, total)) = s.real_progress() {
        return Some(progress(s, k, done, total));
    }
    if s.real_result().is_some() {
        return (s.review_tab() == ReviewTab::Moves).then(|| review_feedback::card(s, k, frame));
    }
    Some(
        row()
            .w_full()
            .min_h(STATUS)
            .center_y()
            .gap(8.0)
            .child(
                ui::label("Análise pausada", 13.0, k.c.text_muted)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(ui::button("resume-analysis", "Retomar", k).on_press(State::retry_review)),
    )
}
/// Height of the line that says what the analysis is doing.
const STATUS: f32 = 32.0;

/// The running analysis: its stage, how far it is, and the way out.
fn progress(s: &State, k: &Kit, done: usize, total: usize) -> El {
    let refining = s.data().partial.refining;
    let stage = if refining {
        "Aprofundando lances críticos"
    } else if done == 0 {
        "Preparando a análise"
    } else {
        "Analisando a partida"
    };
    col()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .h(STATUS)
                .center_y()
                .gap(4.0)
                .child(ui::analysis_label(
                    stage,
                    rune::TextStyle::new(13.0, 500.0),
                    s,
                    k,
                ))
                .child(el().grow(1.0))
                .children((done > 0).then(|| {
                    ui::mono(format!("{done} de {total}"), 12.0, k.c.text_muted)
                        .key("analysis-count")
                        .a11y_hidden()
                }))
                .child(
                    ui::icon_feedback(
                        IconButton::new(&super::icons::CLOSE)
                            .variant(IconButtonVariant::GhostMuted)
                            .control_size(ControlSize::Small)
                            .label("Cancelar análise")
                            .help("Cancelar análise")
                            .build(k),
                        k,
                    )
                    .key("cancel-analysis")
                    .on_press(State::cancel_review),
                ),
        )
        .child(
            // The second stage counts from zero: a new bar, not one moving back.
            super::puzzles::progress_line(
                &format!("{stage}: {done} de {total}"),
                done as f32 / total.max(1) as f32,
                3.0,
                k.c.bg_accent,
                k,
            )
            .key(if refining {
                "analysis-progress-refining"
            } else {
                "analysis-progress"
            }),
        )
}
/// The move navigation, always at the bottom of the panel.
pub(super) fn foot(s: &State, k: &Kit) -> El {
    row()
        .key("panel-foot")
        .w_full()
        .h(36.0)
        .center()
        .child(playback(s, k))
}
/// Height of the graph pinned under the move list.
const TIMELINE: f32 = 64.0;

/// Low windows have no height for the graph, which stays in Resumo.
fn inspector(s: &State, k: &Kit, stacked: bool, layout: Layout, frame: &FrameAnalysis<'_>) -> El {
    let moves = s.review_tab() == ReviewTab::Moves;
    let tight = layout.compact_height();
    let width = if stacked {
        layout.width
    } else {
        s.review_sidebar.width()
    } - 32.0;
    let tabs = SegmentedControl::new(&["Lances", "Resumo"], Some(usize::from(!moves)))
        .label("Painéis da revisão")
        .width(None)
        .on_pick(|s: &mut State, i, tx| {
            s.set_review_tab(if i == 0 {
                ReviewTab::Moves
            } else {
                ReviewTab::Summary
            });
            s.review.playing = false;
            if i == 0 {
                crate::reveal_move(s, tx);
            }
        })
        .build(&ui::segmented_kit(k))
        .key("review-tabs")
        .grow(1.0)
        .min_w(0.0);
    let content = if moves {
        moves_panel(s, k).key("review-moves")
    } else {
        review_summary::view(s, k, width).key("review-summary")
    };
    let limit = if tight { 2 } else { 5 };
    inspector_surface("review-inspector", "Painéis da revisão", "focus-board")
        .children((!stacked).then(|| {
            row()
                .key("review-inspector-header")
                .center_y()
                .gap(8.0)
                .min_h(36.0)
                .child(tabs)
                .child(panel_toggle(s, k))
        }))
        .children(
            status(s, k, frame).map(|status| col().key("review-status").w_full().child(status)),
        )
        .children(
            moves
                .then(|| review_analysis::lines(s, k, limit, frame))
                .flatten(),
        )
        // The progress bar already closes the status off from the moves.
        .children(
            (moves && !(s.real_progress().is_some() && s.review_error().is_none()))
                .then(|| ui::rule(k).key("review-moves-rule")),
        )
        .child(
            col()
                .key("review-panel-scroll")
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(content),
        )
        .children(
            (moves && !tight)
                .then(|| review_graph::timeline(s, [width, TIMELINE], false, k))
                .flatten(),
        )
        .children((!stacked).then(|| foot(s, k)))
}
/// Tabs of the stacked layout, where the board and the panels share one slot.
fn toolbar(s: &State, k: &Kit) -> El {
    let selected = match (s.compact_panel(), s.review_tab()) {
        (false, _) => 0,
        (true, ReviewTab::Moves) => 1,
        (true, ReviewTab::Summary) => 2,
    };
    let tabs = SegmentedControl::new(&["Tabuleiro", "Lances", "Resumo"], Some(selected))
        .label("Área da revisão")
        .width(None)
        .on_pick(|s: &mut State, i, tx| {
            s.set_compact_panel(i != 0);
            if i != 0 {
                s.set_review_tab(if i == 1 {
                    ReviewTab::Moves
                } else {
                    ReviewTab::Summary
                });
            }
            s.review.playing = false;
            if i == 1 {
                crate::reveal_move(s, tx);
            }
        })
        .build(&ui::segmented_kit(k))
        .key("compact-review-tabs")
        .grow(1.0)
        .min_w(0.0);
    row()
        .key("review-toolbar")
        .center_y()
        .px(12.0)
        .h(36.0)
        .child(tabs)
}
static DOWNLOAD: Icon = Icon {
    name: "download",
    view: 16.0,
    body: r#"<path d="M8 2v8m-3-3 3 3 3-3M3 11v2h10v-2" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn export_button(k: &Kit) -> El {
    ui::icon_feedback(
        IconButton::new(&DOWNLOAD)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Large)
            .label("Exportar PGN anotado")
            .help("Exportar PGN anotado")
            .build(k),
        k,
    )
    .key("export-annotated-pgn")
    .on_press(|s: &mut State| s.review.export_open = true)
}

const MENU: &str = "review-menu";

fn review_menu(s: &State, k: &Kit, layers: &mut Vec<El>) {
    if !s.review.menu_open {
        return;
    }
    let mut menu = Menu::new(MENU).open(true).min_width(220.0);
    if s.real_result().is_some() {
        menu = menu.item(
            MenuItem::new("Treinar os erros")
                .key("review-menu-train")
                .icon(&super::icons::STAR)
                .on_select(|s: &mut State| {
                    s.review.menu_open = false;
                    s.start_training();
                }),
        );
    }
    menu.item(
        MenuItem::new("Configurar análise")
            .key("review-menu-settings")
            .icon(&super::icons::GEAR)
            .on_select(|s: &mut State| {
                s.review.menu_open = false;
                s.review.settings_open = true;
            }),
    )
    .on_close(|s: &mut State| s.review.menu_open = false)
    .build_overlay(k, layers);
}

pub(super) fn promotion_dialog(s: &State, k: &Kit, layers: &mut Vec<El>) {
    let mut choices = col().gap(8.0);
    let mut choice_row = row().gap(8.0);
    for (index, (name, role, icon)) in [
        ("Dama", shakmaty::Role::Queen, &super::pieces::QUEEN.solid),
        ("Torre", shakmaty::Role::Rook, &super::pieces::ROOK.solid),
        (
            "Bispo",
            shakmaty::Role::Bishop,
            &super::pieces::BISHOP.solid,
        ),
        (
            "Cavalo",
            shakmaty::Role::Knight,
            &super::pieces::KNIGHT.solid,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        choice_row = choice_row.child(
            ui::action(
                &format!("promote-{name}"),
                Button::new(name)
                    .shortcut((index + 1).to_string())
                    .show_shortcut()
                    .icon(icon)
                    .control_size(ControlSize::ExtraLarge),
                k,
            )
            .grow(1.0)
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                s.promote(role);
                crate::reveal_move(s, tx);
            }),
        );
        if index % 2 == 1 {
            choices = choices.child(choice_row);
            choice_row = row().gap(8.0);
        }
    }
    Dialog::new("promotion", "Escolha a promoção")
        .open(s.promotion_pending().is_some())
        .width(440.0)
        .fit()
        .on_close(|s: &mut State| s.cancel_promotion())
        .child(choices.padding(16.0))
        .build(k, layers);
}

pub fn view(
    s: &State,
    k: &Kit,
    layout: Layout,
    layers: &mut Vec<El>,
    frame: &FrameAnalysis<'_>,
) -> El {
    if s.training_active() {
        return super::training::view(s, k, layout, layers, frame);
    }
    if s.preview_open() {
        return super::preview::view(s, k, layout);
    }
    review_analysis::dialog(s, k, layers);
    super::export_dialog::build(s, k, layers);
    promotion_dialog(s, k, layers);
    let subtitle = if s.export_in_progress() {
        ui::label("Exportando PGN…", 12.0, k.c.text_muted).role("status")
    } else if matches!(s.export_outcome(), Some(Ok(()))) {
        ui::label("PGN anotado salvo.", 12.0, k.c.success.fg).role("status")
    } else {
        ui::label(
            format!("{} · {} meios-lances", s.game().event, s.game().moves.len()),
            12.0,
            k.c.text_muted,
        )
    };
    review_menu(s, k, layers);
    let actions = row()
        .key("review-actions")
        .gap(4.0)
        .center_y()
        .child(flip_button(s, k))
        .children(s.data().result().is_some().then(|| export_button(k)))
        .child(
            Menu::new(MENU)
                .trigger(
                    IconButton::new(&super::icons::MORE)
                        .variant(IconButtonVariant::GhostMuted)
                        .control_size(ControlSize::Large)
                        .label("Mais ações da revisão")
                        .help("Mais ações")
                        .build(k)
                        .on_press(|s: &mut State| s.review.menu_open = !s.review.menu_open),
                )
                .open(s.review.menu_open)
                .build_trigger(k),
        )
        .children(
            (layout.stacked_review() || !s.review_sidebar.is_open()).then(|| panel_toggle(s, k)),
        );
    let header = ui::bar_with(
        players_title(
            s,
            subtitle,
            s.export_in_progress() || s.export_outcome().is_some(),
            k,
        ),
        Some(actions),
    );
    let open = s.review_sidebar.is_open();
    let docked = open && !layout.stacked_review();
    // The tab row counts even while hidden: the board keeps its size then.
    let size = layout.review_board_size(docked, layout.stacked_review());
    let board = workspace(s, k, size, layout.compact_height(), !docked, frame);
    let body = if !s.review_sidebar.is_open() {
        col()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .key("review-scroll")
            .child(board)
    } else if layout.stacked_review() {
        if s.compact_panel() {
            col()
                .key("compact-panel")
                .grow(1.0)
                .min_h(0.0)
                .child(inspector(s, k, true, layout, frame).grow(1.0).min_h(0.0))
                .child(row().h(40.0).center().child(playback(s, k)))
        } else {
            col()
                .key("review-scroll")
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(board)
        }
    } else {
        col()
            .key("board-scroll")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(board)
    };
    let page = col()
        .key("review-page")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(header)
        .children(s.export_outcome().and_then(|outcome| {
            let error = outcome.as_ref().err()?;
            Some(
                ui::error_callout(&format!("Não foi possível salvar o PGN. {error}"), k)
                    .key("pgn-export-error")
                    .w_full(),
            )
        }))
        .children((layout.stacked_review() && s.review_sidebar.is_open()).then(|| toolbar(s, k)))
        .child(body);
    // The caller keys this wrapper `page-body`; the keyed child is the page
    // root, so switching from another page never reuses its unkeyed children.
    col().grow(1.0).min_h(0.0).w_full().child(page)
}
