//! The quick search dialog.
use super::{icons, ui};
use crate::{
    features::palette::{PaletteAction, PaletteEntry, PaletteGroup},
    state::State,
};
use rune::{El, Icon, Key, KeyEvent, ScrollSpec, Tx, col, icon, row};
use rune_kit::{Dialog, Kit, TextInput};

const WIDTH: f32 = 600.0;
const LIST_HEIGHT: f32 = 380.0;
const INPUT: &str = "palette-input";

pub(crate) fn open(s: &mut State, _: &mut Tx) {
    s.open_palette();
}

fn run(s: &mut State, action: PaletteAction, tx: &mut Tx) {
    let moves = matches!(action, PaletteAction::NextMistake);
    if action == PaletteAction::Flip {
        // As `board::flip`: the two positions never fade over each other.
        tx.settle();
    }
    s.run_palette(action);
    if moves {
        crate::reveal_move(s, tx);
    }
}

fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let forward = match event.key {
        Key::Down => true,
        Key::Up => false,
        _ => return false,
    };
    let entries = s.palette_entries();
    s.palette.step(&entries, forward);
    if let Some(index) = s.palette.selected(&entries) {
        tx.scroll_into_view(entry_key(index));
    }
    true
}

fn submit(s: &mut State, tx: &mut Tx) {
    let entries = s.palette_entries();
    if let Some(index) = s.palette.selected(&entries) {
        run(s, entries[index].action.clone(), tx);
    }
}

fn entry_key(index: usize) -> String {
    format!("palette-entry-{index}")
}

fn glyph(action: &PaletteAction) -> &'static Icon {
    use crate::{session_style::SessionKey, state::Page};
    match action {
        PaletteAction::Session(SessionKey::Play(_)) | PaletteAction::NewGame => &icons::GAME,
        PaletteAction::Session(SessionKey::Review(_))
        | PaletteAction::Review(_)
        | PaletteAction::OpenFile
        | PaletteAction::NextMistake
        | PaletteAction::Export
        | PaletteAction::SearchChess(_)
        | PaletteAction::Go(Page::Home) => &icons::REVIEW,
        PaletteAction::Go(Page::Start) => &icons::HOME,
        PaletteAction::Go(Page::History) => &icons::HISTORY,
        PaletteAction::Go(_) | PaletteAction::Train | PaletteAction::DailyPuzzle => &icons::STAR,
        PaletteAction::NewFolder => &icons::PLUS,
        PaletteAction::Flip => &icons::RETURN,
        PaletteAction::SidePanel | PaletteAction::Sidebar => &icons::SIDEBAR_EXPAND,
        PaletteAction::Appearance(_)
        | PaletteAction::Sound
        | PaletteAction::Motion
        | PaletteAction::Settings(_) => &icons::GEAR,
    }
}

fn entry(index: usize, entry: &PaletteEntry, selected: bool, k: &Kit) -> El {
    let action = entry.action.clone();
    let detail = (!entry.detail.is_empty() && entry.detail != entry.title)
        .then(|| ui::label(&entry.detail, 12.0, k.c.text_muted).truncate());
    ui::line(
        row()
            .center_y()
            .gap(10.0)
            .child(icon(glyph(&entry.action), ui::icon_size::ACTION).color(k.c.text_muted))
            .child(
                col()
                    .key("title")
                    .grow(1.0)
                    .w(0.0)
                    .child(ui::label(&entry.title, 14.0, k.c.text_base).truncate()),
            )
            .children(detail),
        selected,
        k,
    )
    .min_h(36.0)
    .key(entry_key(index))
    .role("option")
    .checked(selected)
    .label(if entry.detail.is_empty() {
        entry.title.clone()
    } else {
        format!("{}, {}", entry.title, entry.detail)
    })
    .hover_fill(k.c.layer_01)
    // The field keeps the keyboard; entries answer to the pointer.
    .focusable(false)
    .on_press(move |s: &mut State, tx: &mut Tx| run(s, action.clone(), tx))
}

pub fn view(s: &State, k: &Kit, layers: &mut Vec<El>) {
    if !s.palette.open {
        return;
    }
    let entries = s.palette_entries();
    let selected = s.palette.selected(&entries);
    let searching = !s.palette.text().is_empty();
    let error = if searching {
        s.palette.error.as_ref()
    } else {
        s.history.recent_error.as_ref()
    };
    let note = |key: &str, text: String| {
        row()
            .key(key)
            .min_h(32.0)
            .px(10.0)
            .center_y()
            .child(ui::label(text, 13.0, k.c.text_muted).wrap().w_full())
    };
    let mut list = col()
        .key("palette-list")
        .role("listbox")
        .label("Resultados")
        .w_full()
        .gap(2.0);
    for group in [
        PaletteGroup::Sessions,
        PaletteGroup::Reviews,
        PaletteGroup::Actions,
    ] {
        // The reviews also tell how their search goes.
        let status = (group == PaletteGroup::Reviews)
            .then(|| match error {
                Some(error) => Some(note(
                    "palette-error",
                    format!("Não foi possível buscar as revisões salvas: {error}"),
                )),
                None if s.palette.loading && s.palette.results.is_empty() => {
                    Some(note("palette-loading", "Buscando revisões salvas…".into()))
                }
                None => None,
            })
            .flatten();
        let mut rows = entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.group == group)
            .peekable();
        if status.is_none() && rows.peek().is_none() {
            continue;
        }
        list = list.child(
            col()
                .key(format!("palette-{}", group as u8))
                .role("group")
                .label(group.title())
                .w_full()
                .gap(2.0)
                .child(
                    ui::label(group.title(), 12.0, k.c.text_muted)
                        .key("palette-title")
                        .px(10.0)
                        .pt(8.0)
                        .pb(2.0),
                )
                .children(status)
                .children(rows.map(|(i, item)| entry(i, item, selected == Some(i), k))),
        );
    }
    if entries.is_empty() && !s.palette.loading && error.is_none() {
        list = list.child(
            col()
                .key("palette-empty")
                .role("status")
                .w_full()
                .items_center()
                .gap(6.0)
                .pt(96.0)
                .px(24.0)
                .child(icon(&icons::SEARCH, 24.0).color(k.c.text_faint))
                .child(
                    ui::label(
                        format!("Nada encontrado para “{}”", s.palette.text()),
                        14.0,
                        k.c.text_base,
                    )
                    .truncate(),
                )
                .child(ui::label(
                    "Busque por jogador, tela ou ação, como “tema claro”.",
                    13.0,
                    k.c.text_muted,
                )),
        );
    }
    let input = TextInput::new(&s.palette.query)
        .label("Buscar")
        .placeholder("Buscar partidas, revisões e ações")
        .plain()
        .height(44.0)
        .width(None)
        .active_descendant(selected.map(entry_key))
        .on_edit(|s: &mut State| &mut s.palette.query)
        .on_change(|s: &mut State, _| s.palette_edited())
        .on_key(key)
        .on_submit(submit)
        .build(k)
        .key(INPUT);
    Dialog::new("palette", "Buscar")
        .open(true)
        .header(false)
        .width(WIDTH)
        .fit()
        .body_padded(false)
        .body_scrollable(false)
        .on_close(|s: &mut State| s.palette.close())
        .child(
            col()
                .w_full()
                .child(col().key("palette-field").px(8.0).child(input))
                .child(ui::rule(k))
                .child(
                    col()
                        .key("palette-scroll")
                        .w_full()
                        // Fixed, so the field stays put while results change.
                        .h(LIST_HEIGHT)
                        .scroll(ScrollSpec {
                            stick_bottom: false,
                        })
                        .child(col().w_full().padding(8.0).child(list)),
                ),
        )
        .build(k, layers);
}
