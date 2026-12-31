//! Native Rune desktop shell with a resizable sidebar.
use super::{
    icon_motion::{self, Spot},
    icons, ui,
};
use crate::{
    session_style::{
        self, DragItem, FolderState, InsertSide, SessionColor, SessionDrag, SessionDropTarget,
        SessionFolder, SessionKey, SessionState,
    },
    state::{Page, State},
};
use rune::{Color, Cursor, Cx, Drag, El, Phase, col, el, icon, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, IconButton, IconButtonVariant, Kit, MenuItem,
    TextInput, context_menu,
    shell::{Sidebar, SidebarRow},
};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

const MARK: f32 = 24.0;
const SEARCH_KEYS: &str = if cfg!(target_os = "macos") {
    "⌘K"
} else {
    "Ctrl K"
};
/// Height of a navigation or session row.
const ROW: f32 = 32.0;

/// The application mark beside the name.
fn mark(wake: Option<&rune::Waker>) -> &'static rune::Image {
    static MARK_IMAGE: OnceLock<rune::Image> = OnceLock::new();
    let image = MARK_IMAGE.get_or_init(|| {
        let cache = rune::ImageCache::new(wake.cloned().unwrap_or_else(|| Arc::new(|| {})));
        cache.svg(
            include_bytes!("../../../../docs/brand/engineroom-icon.svg").as_slice(),
            MARK,
            3.0,
        )
    });
    // A headless snapshot captures a single frame without a desktop wake loop.
    if wake.is_none() {
        image.wait().expect("embedded EngineRoom mark must decode");
    }
    image
}

/// The sidebar's context menu, mounted into the root layer stack by the caller. Every action
/// clears the transient menu state; the kit restores focus to the trigger on close.
fn session_menu(key: SessionKey, trigger: El, s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let point = s
        .sessions
        .menu
        .filter(|(target, _)| *target == key)
        .map(|(_, press)| press);
    let menu_id = match key {
        SessionKey::Review(key) => format!("session-menu-{key}"),
        SessionKey::Play(key) => format!("play-menu-{key}"),
    };
    let menu = context_menu(menu_id, trigger, point);
    if point.is_none() {
        return menu.build(k, layers);
    }
    let current = s.session_folder(key).map(|folder| folder.id.as_str());
    let mut menu = menu.group_label("Mover para pasta");
    menu = menu.item(
        MenuItem::new("Sem pasta")
            .lead(session_style::marker(SessionColor::None, k))
            .checked(current.is_none())
            .on_select(move |s: &mut State| s.move_session(key, None)),
    );
    for folder in &s.preferences.sessions.folders {
        let id = folder.id.clone();
        menu = menu.item(
            MenuItem::new(&folder.name)
                .lead(session_style::marker(folder.color, k))
                .checked(current == Some(folder.id.as_str()))
                .on_select(move |s: &mut State| s.move_session(key, Some(id.clone()))),
        );
    }
    menu = menu
        .separator()
        .item(
            MenuItem::new("Nova pasta…")
                .icon(&icons::PLUS)
                .on_select(move |s: &mut State| s.edit_folder(None, Some(key))),
        )
        .separator()
        .item(
            MenuItem::new("Fechar sessão")
                .icon(&icons::CLOSE)
                .danger(true)
                .on_select_tx(move |s: &mut State, tx: &mut rune::Tx| close_session(s, key, tx)),
        )
        .on_close(|s: &mut State| s.close_session_menu());
    menu.build(k, layers)
}

/// Closes a session, asking first while a match or an analysis is unfinished.
fn close_session(s: &mut State, key: SessionKey, tx: &mut rune::Tx) {
    if s.session_unfinished(key) {
        s.sessions.menu = None;
        s.sessions.closing = Some(key);
    } else {
        finish_close(s, key, tx);
    }
}

/// Closes a session and, for the keyboard, moves on to the row beside it.
fn finish_close(s: &mut State, key: SessionKey, tx: &mut rune::Tx) {
    let rows: Vec<SessionKey> = s
        .session_groups()
        .into_iter()
        .filter(|group| {
            group.folder.is_none_or(|folder| {
                !s.preferences
                    .sessions
                    .collapsed_folders
                    .contains(&folder.id)
            })
        })
        .flat_map(|group| group.entries)
        .collect();
    let at = rows.iter().position(|row| *row == key);
    let beside = at.and_then(|at| rows.get(at + 1).or_else(|| rows.get(at.checked_sub(1)?)));
    let beside = beside.map_or_else(|| "start-nav".into(), |row| row_key(*row));
    s.close_session(key);
    if tx.focus_visible() {
        tx.focus(beside, true);
    }
}

fn row_key(session: SessionKey) -> String {
    match session {
        SessionKey::Review(key) => format!("session-{key}"),
        SessionKey::Play(key) => format!("play-session-{key}"),
    }
}

/// Asks before an unfinished session closes. It opens on the answer that
/// keeps the session, so neither Enter nor Escape can lose it by accident.
fn close_dialog(s: &State, k: &Kit, layers: &mut Vec<El>) {
    let Some(session) = s.sessions.closing else {
        return;
    };
    let (title, description) = match session {
        SessionKey::Play(_) => (
            "Fechar a partida?",
            "A partida ainda não terminou. Depois de fechada, não dá para retomá-la.",
        ),
        SessionKey::Review(_) => (
            "Fechar a revisão?",
            "A análise ainda não terminou. Fechar interrompe a análise e tira a revisão da lista.",
        ),
    };
    let answers = row()
        .flex_wrap()
        .justify_end()
        .w_full()
        .gap(8.0)
        .child(
            ui::action(
                "close-session-cancel",
                ui::escape_button("Manter aberta").control_size(ControlSize::ExtraLarge),
                k,
            )
            .autofocus()
            .press_on_return()
            .on_press(|s: &mut State| s.sessions.closing = None),
        )
        .child(
            ui::danger_button("close-session-confirm", "Fechar sessão", k)
                .press_on_return()
                .on_press(move |s: &mut State, tx: &mut rune::Tx| finish_close(s, session, tx)),
        );
    Dialog::new("close-session-dialog", title)
        .description(description)
        .open(true)
        .width(420.0)
        .fit()
        .body_padded(true)
        .close_label("Fechar")
        .on_close(|s: &mut State| s.sessions.closing = None)
        .child(answers)
        .build(k, layers);
}

/// Collapses or expands the sidebar. Focus inside it would leave with its
/// control, so it goes to the button that undoes the change.
pub(crate) fn toggle_sidebar(s: &mut State, tx: &mut rune::Tx) {
    let inside = tx.focus_within("sidebar-pane") || tx.focus_within("sidebar-rail");
    s.toggle_sidebar();
    if inside {
        tx.focus("sidebar-toggle", tx.focus_visible());
    }
}

fn drag_session(s: &mut State, item: DragItem, drag: &mut Drag, tx: &mut rune::Tx) {
    match drag.phase {
        Phase::Move | Phase::Up
            if !drag.cancelled()
                && (s.sessions.drag.is_some() || drag.dx.hypot(drag.dy) >= 6.0) =>
        {
            s.sessions.menu = None;
            s.sessions.folder_menu = None;
            let active = s.sessions.drag.get_or_insert(SessionDrag {
                item: item.clone(),
                point: drag.window_point(),
                target: None,
            });
            active.point = drag.window_point();
            let drop = drag.phase == Phase::Up;
            let [x, y] = drag.window_point();
            tx.element_at_in("sidebar-list", x, y, move |s: &mut State, picked, _| {
                if !s
                    .sessions
                    .drag
                    .as_ref()
                    .is_some_and(|drag| drag.item == item)
                {
                    return;
                }
                let target = picked.and_then(|picked| s.session_drop_target(&item, picked.path()));
                if drop {
                    s.sessions.drag = None;
                    if let Some(target) = target {
                        s.apply_session_drop(item, target);
                    }
                } else if let Some(drag) = &mut s.sessions.drag {
                    drag.target = target;
                }
            });
        }
        Phase::Down | Phase::Up => s.sessions.drag = None,
        Phase::Move => {}
    }
}

fn reorder_indicator(s: &State, item: &DragItem, k: &Kit) -> Option<El> {
    let Some(SessionDropTarget::Reorder(target, side)) = s.sessions.drag.as_ref()?.target.as_ref()
    else {
        return None;
    };
    if item != target {
        return None;
    }
    let (top, bottom) = match side {
        InsertSide::Before => (Some(0.0), None),
        InsertSide::After => (None, Some(0.0)),
    };
    Some(
        el().key("session-reorder-indicator")
            .pin(Some(0.0), top, Some(0.0), bottom)
            .h(2.0)
            .fill(k.c.bg_accent)
            .a11y_hidden()
            .inert(),
    )
}

/// Reserve the full title line for the session. A stable second line keeps
/// progress updates from moving the truncation point or the close action.
fn session_row(
    s: &State,
    session: SessionKey,
    name: &str,
    folder: Option<&SessionFolder>,
    k: &Kit,
    layers: &mut Vec<El>,
) -> El {
    let title = s.session_title(session).unwrap_or_default();
    let (status, detail, current, analysing) = match session {
        SessionKey::Review(key) => {
            let entry = s.workspace.index_of(key).map(|i| &s.workspace.reviews[i]);
            let entry = entry.expect("grouped review is open");
            let active = s.workspace.active == Some(key);
            let running = entry.progress().is_some() && entry.data.bridge_error.is_none();
            let detail = match (&entry.data.bridge_error, entry.progress()) {
                (Some(error), _) => format!("Erro · {error}"),
                (None, Some((done, total))) => format!("Analisando {done} de {total}"),
                (None, None) => entry.render_status().detail().to_string(),
            };
            (
                entry.short_status(),
                detail,
                active && s.page == Page::Review,
                active && running,
            )
        }
        SessionKey::Play(key) => {
            let entry = s.play.session(key).expect("grouped match is open");
            (
                entry.short_status(),
                entry.status_label().to_string(),
                s.play.active == Some(key) && s.page == Page::Play,
                false,
            )
        }
    };
    let (row_key, close_key, close_label) = match session {
        SessionKey::Review(key) => (
            format!("session-{key}"),
            format!("close-session-{key}"),
            format!("Fechar sessão {title}"),
        ),
        SessionKey::Play(key) => (
            format!("play-session-{key}"),
            format!("close-play-{key}"),
            format!("Fechar partida {key}"),
        ),
    };
    let folder_name = folder.map_or("Sem pasta", |folder| folder.name.as_str());
    let drag_item = DragItem::Session(session);
    let dragging = s
        .sessions
        .drag
        .as_ref()
        .is_some_and(|drag| drag.item == drag_item);
    let accessible = format!("{title}, {status}, Pasta: {folder_name}");
    let close = ui::icon_feedback(
        IconButton::new(&icons::CLOSE)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(close_label)
            .help("Fechar")
            .build(k),
        k,
    )
    .group_opacity(0.0, 1.0)
    .key(close_key)
    .on_press(move |s: &mut State, tx: &mut rune::Tx| close_session(s, session, tx));
    let trailing = row()
        .key("session-end")
        .role("group")
        .label("Ações da sessão")
        .focus_group()
        .size(24., 24.)
        .center()
        .child(close);
    let row = SidebarRow::new(name)
        .selected(current)
        .subtitle(status)
        .subtitle_color(if analysing {
            k.c.success.fg
        } else {
            k.c.text_muted
        })
        .height(46.)
        .on_select(move |s: &mut State, _| s.activate_session(session))
        .trailing(trailing)
        .build(k)
        .key(row_key)
        .hover_group_focus()
        .cursor(if dragging {
            Cursor::Grabbing
        } else {
            Cursor::Grab
        })
        .opacity(if dragging { 0.55 } else { 1.0 })
        .label(accessible)
        .help(format!(
            "{title} — {detail} · {folder_name} · Arraste para mover · Shift+F10 para opções"
        ))
        .on_secondary_press(move |s: &mut State, press, _| s.open_session_menu(session, press))
        .on_drag({
            let drag_item = drag_item.clone();
            move |s: &mut State, drag, tx| drag_session(s, drag_item.clone(), drag, tx)
        })
        .children(reorder_indicator(s, &drag_item, k));
    session_menu(session, row, s, k, layers)
}

fn group_rows(
    s: &State,
    entries: &[SessionKey],
    names: &BTreeMap<SessionKey, String>,
    folder: Option<&SessionFolder>,
    k: &Kit,
    layers: &mut Vec<El>,
) -> Vec<El> {
    entries
        .iter()
        .map(|&key| session_row(s, key, &names[&key], folder, k, layers))
        .collect()
}

/// The muted title over the loose sessions that wait for the same thing.
fn state_title(state: SessionState, k: &Kit) -> El {
    row()
        .key("session-state-title")
        .w_full()
        .h(28.0)
        .px(8.0)
        .pt(8.0)
        .center_y()
        .child(ui::label(state.title(), 12.0, k.c.text_muted))
        .a11y_hidden()
}

/// The sidebar's own menu, opened away from any session.
fn list_menu(list: El, s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let menu = context_menu("sidebar-menu", list, s.sessions.list_menu);
    if s.sessions.list_menu.is_none() {
        return menu.build(k, layers);
    }
    menu.item(
        MenuItem::new("Nova pasta…")
            .icon(&icons::PLUS)
            .on_select(|s: &mut State| s.edit_folder(None, None)),
    )
    .on_close(|s: &mut State| s.sessions.list_menu = None)
    .build(k, layers)
}

fn visible_session(s: &State) -> Option<SessionKey> {
    match s.page {
        Page::Play => s.play.active.map(SessionKey::Play),
        Page::Review => s.workspace.active.map(SessionKey::Review),
        _ => None,
    }
}

// Reveal once per activation, never on progress updates or manual scrolling.
pub(crate) fn reveal_session(s: &mut State, tx: &mut rune::Tx) {
    let current = visible_session(s).filter(|_| s.sidebar.is_open());
    if current == s.sessions.revealed {
        return;
    }
    s.sessions.revealed = current;
    if let Some(session) = current {
        let key = match s.session_folder(session) {
            Some(folder)
                if s.preferences
                    .sessions
                    .collapsed_folders
                    .contains(&folder.id) =>
            {
                format!("folder-toggle-{}", folder.id)
            }
            _ => row_key(session),
        };
        tx.scroll_into_view(key);
    }
}

fn sidebar(s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let mark = mark(s.startup.wake.as_ref());
    let nav = |page: Page, key: &str, title: &str, spot: Spot| {
        let selected = (s.page == page && (page != Page::Play || s.play.game().is_none()))
            || (page == Page::Home && s.page == Page::Configure);
        let r = SidebarRow::new(title)
            .avatar(icon_motion::nav(s, spot, selected, k.text_size(16.0), k))
            .selected(selected)
            .height(ROW)
            .on_select(move |s: &mut State, _| {
                if page == Page::Play {
                    s.open_play_setup();
                } else {
                    s.navigate(page);
                }
            })
            .build(k)
            .key(key);
        icon_motion::feedback(s, r, spot)
    };
    let groups = s.session_groups();
    // Arrows and letters only move focus through these lists. The kit's own
    // list also opens what it passes, which would change the page.
    let list = |key: &str, label: &str| {
        col()
            .key(key)
            .role("list")
            .label(label)
            .focus_group()
            .w_full()
            .gap(2.0)
    };
    let shell = Sidebar::new()
        .header_gap(8.0)
        .header_padding(8.0, 8.0)
        .header(
            row()
                .window_drag()
                .h(ROW)
                .pl(8.0)
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .key("sidebar-logo")
                        .role("img")
                        .label("EngineRoom")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(8.0)
                        .center_y()
                        .child(
                            el().size(MARK, MARK)
                                .pixels_fit(mark.pixels(), rune::SurfaceFit::Fit),
                        )
                        .child(
                            rune::text("EngineRoom")
                                .font(rune::TextStyle::new(14.0, 600.0).lh(20.0))
                                .color(k.c.text_base)
                                .truncate()
                                .a11y_hidden(),
                        ),
                )
                .child(toggle(true, k)),
        );
    let destinations = list("sidebar-nav", "Navegação principal")
        .child(
            SidebarRow::new("Buscar")
                .icon(&icons::SEARCH)
                .height(ROW)
                .on_select(super::palette::open)
                .trailing(
                    ui::label(SEARCH_KEYS, 12.0, k.c.text_muted)
                        .px(5.)
                        .py(2.)
                        .radius(4.)
                        .border(1., k.c.border_base)
                        .a11y_hidden()
                        .inert(),
                )
                .build(k)
                .key("search-nav")
                .radius(8.)
                .border(1., k.c.border_muted),
        )
        .child(el().h(4.).a11y_hidden())
        .child(nav(Page::Start, "start-nav", "Início", Spot::Home))
        .child(nav(Page::Play, "play-nav", "Jogar", Spot::Play))
        .child(nav(Page::Home, "home-nav", "Revisar", Spot::Review))
        .child(nav(Page::Puzzles, "puzzles-nav", "Puzzles", Spot::Puzzle))
        .child(nav(
            Page::History,
            "history-nav",
            "Histórico",
            Spot::History,
        ));
    let mut sessions = list("sidebar-list", "Sessões").px(8.).pb(8.);
    let names = s.session_names();
    let mut loose = Vec::new();
    for group in groups {
        if let Some(folder) = group.folder {
            let collapsed = s
                .preferences
                .sessions
                .collapsed_folders
                .contains(&folder.id);
            let id = folder.id.clone();
            let menu_id = id.clone();
            let drag_item = DragItem::Folder(id.clone());
            let is_source = s
                .sessions
                .drag
                .as_ref()
                .is_some_and(|drag| drag.item == drag_item);
            let drag_source = drag_item.clone();
            let header = row()
                .w_full()
                .h(ROW)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.md)
                .hover_group_focus()
                .child(
                    icon(
                        if collapsed {
                            k.glyph.caret_right
                        } else {
                            k.glyph.chevron_down
                        },
                        12.0,
                    )
                    .color(k.c.icon_faint)
                    .a11y_hidden(),
                )
                .child(session_style::folder_marker(
                    folder.color,
                    if collapsed {
                        FolderState::Collapsed
                    } else {
                        FolderState::Open
                    },
                    k,
                ))
                .child(
                    ui::label(&folder.name, 13.0, k.c.text_base)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .a11y_hidden(),
                )
                .child(
                    ui::label(group.entries.len().to_string(), 11.0, k.c.text_faint).a11y_hidden(),
                );
            let active_folder =
                collapsed && visible_session(s).is_some_and(|id| group.entries.contains(&id));
            let header = k
                .interactive(header)
                .a11y_selected(active_folder)
                .fill(if active_folder {
                    k.c.layer_02
                } else {
                    Color::TRANSPARENT
                })
                .key(format!("folder-toggle-{}", folder.id))
                .label(&folder.name)
                .description(format!("{} sessões", group.entries.len()))
                .help(format!(
                    "{} · Arraste para reordenar · Botão direito ou Shift+F10 para opções da pasta",
                    folder.name
                ))
                .cursor(if is_source {
                    Cursor::Grabbing
                } else {
                    Cursor::Grab
                })
                .opacity(if is_source { 0.55 } else { 1.0 })
                .on_drag(move |s: &mut State, drag, tx| {
                    drag_session(s, drag_source.clone(), drag, tx);
                })
                .expanded(!collapsed)
                .focusable(true)
                .focus_highlight(k.c.layer_02)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.toggle_folder(id.clone());
                    tx.focus(format!("folder-toggle-{id}"), true);
                })
                .on_secondary_press(move |s: &mut State, press, _| {
                    s.open_folder_menu(menu_id.clone(), press);
                })
                .role("button");
            let point = s
                .sessions
                .folder_menu
                .as_ref()
                .filter(|(id, _)| id == &folder.id)
                .map(|(_, point)| *point);
            let menu = context_menu(format!("folder-menu-{}", folder.id), header, point);
            let menu =
                if point.is_some() {
                    let edit_id = folder.id.clone();
                    let delete_id = folder.id.clone();
                    menu.min_width(240.0)
                        .item(MenuItem::new("Editar pasta…").icon(&icons::GEAR).on_select(
                            move |s: &mut State| s.edit_folder(Some(edit_id.clone()), None),
                        ))
                        .separator()
                        .item(
                            MenuItem::new("Excluir pasta")
                                .icon(&icons::TRASH)
                                .danger(true)
                                .description("Mantém as sessões abertas")
                                .on_select(move |s: &mut State| s.delete_folder(&delete_id)),
                        )
                        .on_close(|s: &mut State| s.sessions.folder_menu = None)
                } else {
                    menu
                };
            let header = menu.build(k, layers).focus_group();
            let hovered = s.sessions.drag.as_ref().is_some_and(|drag| {
                matches!(&drag.target, Some(SessionDropTarget::Folder(id)) if id == &folder.id)
            });
            let mut section = col()
                .radius(k.radius.md)
                .fill(if hovered {
                    k.alpha(k.c.bg_accent, 0.10)
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.0,
                    if hovered {
                        k.c.bg_accent
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .key(format!("session-folder-{}", folder.id))
                .role("group")
                .label(&folder.name)
                .w_full()
                .gap(2.0)
                .child(header);
            if !collapsed {
                let mut contents = col().w_full().min_w(0.0).pl(16.0).gap(2.0);
                if group.entries.is_empty() {
                    contents = contents.child(
                        ui::label("Nenhuma sessão", 11.0, k.c.text_faint)
                            .px(8.0)
                            .py(10.0),
                    );
                }
                contents = contents.children(group_rows(
                    s,
                    &group.entries,
                    &names,
                    Some(folder),
                    k,
                    layers,
                ));
                section = section.child(contents);
            }
            sessions = sessions.child(section.children(reorder_indicator(s, &drag_item, k)));
        } else if let Some(state) = group.state {
            loose.push(
                col()
                    .key(format!("session-group-{}", state.slug()))
                    .role("group")
                    .label(state.title())
                    .w_full()
                    .gap(2.0)
                    .child(state_title(state, k))
                    .children(group_rows(s, &group.entries, &names, None, k, layers)),
            );
        }
    }
    // Only a filed session has somewhere new to go outside the folders.
    let filed = s
        .sessions
        .drag
        .as_ref()
        .is_some_and(|drag| match drag.item {
            DragItem::Session(key) => s.session_folder(key).is_some(),
            DragItem::Folder(_) => false,
        });
    let empty = loose.is_empty() && s.preferences.sessions.folders.is_empty();
    if filed || empty || !loose.is_empty() {
        let hovered = s
            .sessions
            .drag
            .as_ref()
            .is_some_and(|drag| drag.target == Some(SessionDropTarget::Unfiled));
        sessions = sessions.child(
            col()
                .key("session-unfiled")
                .role("group")
                .label("Sessões fora de pastas")
                .w_full()
                .gap(2.0)
                .radius(k.radius.md)
                .fill(if hovered {
                    k.alpha(k.c.bg_accent, 0.10)
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.0,
                    if hovered {
                        k.c.bg_accent
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .children(filed.then(|| {
                    ui::label(
                        "Solte aqui para deixar fora de pastas",
                        12.0,
                        k.c.text_muted,
                    )
                    .key("session-unfiled-hint")
                    .wrap()
                    .padding(8.0)
                }))
                .children((empty && !filed).then(|| {
                    ui::label(
                        "Suas partidas e revisões aparecem aqui.",
                        12.0,
                        k.c.text_muted,
                    )
                    .key("sessions-empty")
                    .wrap()
                    .w_full()
                    .padding(8.0)
                }))
                .children(loose),
        );
    }
    let mut settings = SidebarRow::new("Configurações")
        .avatar(icon_motion::nav(
            s,
            Spot::Settings,
            s.page == Page::Settings,
            k.text_size(16.0),
            k,
        ))
        .selected(s.page == Page::Settings)
        .height(ROW)
        .on_select(open_settings_from_sidebar);
    if s.updater.available() {
        settings = settings.trailing(
            el().w(6.0)
                .h(6.0)
                .radius(3.0)
                .fill(k.c.text_base)
                .inert()
                .help("Atualização disponível"),
        );
    }
    let list = shell
        .header(destinations)
        .header(col().px(8.).child(ui::rule(k)).a11y_hidden())
        // Only the sessions scroll: the destinations stay in reach.
        .body(
            col()
                .key("sidebar-scroll")
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                // No deeper than a row's padding, so a revealed row reads whole.
                .scroll_edge_fade(6.0)
                .child(sessions),
        )
        .footer(icon_motion::feedback(
            s,
            settings.build(k).key("settings-nav"),
            Spot::Settings,
        ))
        .build(k)
        .on_secondary_press(|s: &mut State, press, _| s.open_list_menu(press));
    list_menu(list, s, k, layers).w_full().h_full()
}
fn open_settings_from_sidebar(s: &mut State, _: &mut rune::Tx) {
    s.open_settings();
    if s.updater.available() {
        s.section = crate::state::SettingsSection::About;
    }
}
fn rail_button(
    icon: &'static rune::Icon,
    label: &str,
    selected: bool,
    size: ControlSize,
    k: &Kit,
) -> El {
    ui::icon_feedback(
        IconButton::new(icon)
            .variant(if selected {
                IconButtonVariant::Neutral
            } else {
                IconButtonVariant::GhostMuted
            })
            .control_size(size)
            .label(label)
            .help(label)
            .build(k),
        k,
    )
    .checked(selected)
}

fn rail_nav(s: &State, spot: Spot, label: &str, selected: bool, k: &Kit) -> El {
    let button = IconButton::from_el(icon_motion::nav(s, spot, selected, k.text_size(18.0), k))
        .variant(if selected {
            IconButtonVariant::Neutral
        } else {
            IconButtonVariant::GhostMuted
        })
        .control_size(ControlSize::ExtraLarge)
        .label(label)
        .help(label)
        .build(k)
        .checked(selected);
    icon_motion::feedback(s, button, spot)
}

/// Short centered rule separating rail groups (chrome, navigation, sessions, settings).
fn rail_divider(k: &Kit) -> El {
    el().w(20.0)
        .h(1.0)
        .radius(0.5)
        .fill(k.c.border_base)
        .a11y_hidden()
}

fn toggle(open: bool, k: &Kit) -> El {
    let label = if open {
        "Recolher barra lateral"
    } else {
        "Abrir barra lateral"
    };
    ui::icon_feedback(
        IconButton::new(if open {
            &icons::SIDEBAR_COLLAPSE
        } else {
            &icons::SIDEBAR_EXPAND
        })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Large)
        .label(label)
        .help(label)
        .shortcut(if cfg!(target_os = "macos") {
            "⌘B"
        } else {
            "Ctrl+B"
        })
        .expanded(open)
        .build(k),
        k,
    )
    .fill(Color::TRANSPARENT)
    .key("sidebar-toggle")
    .on_press(toggle_sidebar)
}
pub fn view(
    s: &State,
    cx: &mut Cx<State>,
    main: El,
    trailing: Option<El>,
    k: &Kit,
    layers: &mut Vec<El>,
) -> El {
    if let Some(drag) = &s.sessions.drag
        && let Some((title, glyph)) = match &drag.item {
            DragItem::Session(key) => s.session_names().remove(key).map(|name| {
                let glyph = match key {
                    SessionKey::Review(_) => &icons::REVIEW,
                    SessionKey::Play(_) => &icons::GAME,
                };
                (name, glyph)
            }),
            DragItem::Folder(id) => s
                .preferences
                .sessions
                .folders
                .iter()
                .find(|folder| folder.id == *id)
                .map(|folder| (folder.name.clone(), &rune_kit::glyphs::FOLDER)),
        }
    {
        layers.push(
            row()
                .absolute(drag.point[0] + 14.0, drag.point[1] + 14.0)
                .max_w(220.0)
                .px(10.0)
                .py(8.0)
                .gap(6.0)
                .center_y()
                .fill(k.c.layer_02)
                .border(1.0, k.c.border_base)
                .radius(k.radius.md)
                .child(icon(glyph, 14.0).color(k.c.icon_muted))
                .child(ui::label(&title, 12.0, k.c.text_base).min_w(0.0).truncate())
                .key("session-drag-preview")
                .a11y_hidden()
                .inert(),
        );
    }
    folder_dialog(s, k, layers);
    close_dialog(s, k, layers);
    let open = s.sidebar.is_open();
    let mut shell = row().key("shell").w_full().h_full().fill(k.c.bg_deep);
    if open {
        let grip = el()
            .key("sidebar-grip")
            .role("separator")
            .label("Redimensionar barra lateral")
            .range_value(
                s.sidebar.width() as f64,
                s.sidebar.min_width() as f64,
                s.sidebar.max_width() as f64,
            )
            .range_step(8.0)
            .w(10.0)
            .h_full()
            .cursor(Cursor::ResizeColumn)
            .fill(Color::TRANSPARENT)
            .on_drag(|s: &mut State, d: &mut Drag, tx| match d.phase {
                Phase::Down => d.data = s.sidebar.width(),
                Phase::Move => {
                    tx.instant();
                    s.sidebar.set_width(d.data + d.dx);
                }
                Phase::Up => {
                    if d.cancelled() {
                        s.sidebar.set_width(d.data);
                    }
                }
            })
            .on_double_press(|s: &mut State| s.sidebar.reset_width())
            .on_step(|s: &mut State, steps, _| {
                s.sidebar.set_width(s.sidebar.width() + steps as f32 * 8.0)
            })
            .on_step_limit(|s: &mut State, end, _| {
                s.sidebar.set_width(if end {
                    s.sidebar.max_width()
                } else {
                    s.sidebar.min_width()
                })
            });
        shell = shell.child(
            row()
                .key("sidebar-pane")
                .w(s.sidebar.width())
                .h_full()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .h_full()
                        .pt(if cfg!(target_os = "macos") && cx.titlebar_inset() > 0.0 {
                            40.0
                        } else {
                            0.0
                        })
                        .child(sidebar(s, k, layers)),
                )
                .child(grip),
        );
    } else {
        // The compact rail carries commands only: open reviews and games live in
        // the expanded sidebar, never as rail buttons.
        let settings = rail_nav(
            s,
            Spot::Settings,
            "Configurações",
            s.page == Page::Settings,
            k,
        )
        .key("rail-settings")
        .on_press(|s: &mut State| {
            s.open_settings();
            if s.updater.available() {
                s.section = crate::state::SettingsSection::About;
            }
        });
        let settings = if s.updater.available() {
            el().center().child(settings).child(
                el().size(7.0, 7.0)
                    .radius(3.5)
                    .fill(k.c.text_base)
                    .absolute(27.0, 4.0)
                    .a11y_hidden(),
            )
        } else {
            settings
        };
        shell = shell.child(
            col()
                .key("sidebar-rail")
                .pb(12.0)
                .w(52.0)
                .h_full()
                .pt(if cfg!(target_os = "macos") && cx.titlebar_inset() > 0.0 {
                    40.0
                } else {
                    12.0
                })
                .px(6.0)
                .gap(6.0)
                .items_center()
                .child(toggle(false, k))
                .child(rail_divider(k))
                .child(
                    rail_button(&icons::SEARCH, "Buscar", false, ControlSize::ExtraLarge, k)
                        .key("rail-search")
                        .on_press(super::palette::open),
                )
                .child(
                    rail_nav(s, Spot::Home, "Início", s.page == Page::Start, k)
                        .key("rail-start")
                        .on_press(|s: &mut State| s.navigate(Page::Start)),
                )
                .child(
                    rail_nav(
                        s,
                        Spot::Play,
                        "Jogar contra Stockfish",
                        s.page == Page::Play,
                        k,
                    )
                    .key("rail-play")
                    .on_press(|s: &mut State| s.open_play_setup()),
                )
                .child(
                    rail_nav(
                        s,
                        Spot::Review,
                        "Revisar",
                        matches!(s.page, Page::Home | Page::Configure),
                        k,
                    )
                    .key("rail-home")
                    .on_press(|s: &mut State| s.navigate(Page::Home)),
                )
                .child(
                    rail_nav(s, Spot::Puzzle, "Puzzles", s.page == Page::Puzzles, k)
                        .key("rail-puzzles")
                        .on_press(|s: &mut State| s.navigate(Page::Puzzles)),
                )
                .child(
                    rail_nav(s, Spot::History, "Histórico", s.page == Page::History, k)
                        .key("rail-history")
                        .on_press(|s: &mut State| s.navigate(Page::History)),
                )
                .child(el().grow(1.0).min_h(0.0))
                .child(rail_divider(k))
                .child(settings),
        );
    }
    shell.child(
        col()
            .key("main-column")
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .px(8.0)
            .pt(if cfg!(target_os = "macos") && cx.titlebar_inset() > 0.0 {
                40.0
            } else {
                8.0
            })
            .pb(8.0)
            .child(
                row()
                    .key("main-surface")
                    .grow(1.0)
                    .min_h(0.0)
                    .min_w(0.0)
                    .fill(k.c.page)
                    .radius(k.radius.lg)
                    .clip_rounded(k.radius.lg)
                    .child(
                        col()
                            .key("main-pane")
                            .role("main")
                            .grow(1.0)
                            .h_full()
                            .min_w(0.0)
                            .child(main.grow(1.0).min_h(0.0)),
                    )
                    .children(trailing),
            ),
    )
}

fn folder_dialog(s: &State, k: &Kit, layers: &mut Vec<El>) {
    let Some(editor) = &s.sessions.folder_editor else {
        return;
    };
    let trimmed = s.sessions.folder_name.text.trim();
    let length = trimmed.chars().count();
    let long = length > 80;
    let valid = !trimmed.is_empty() && !long;
    let mut content = col()
        .gap(16.0)
        .padding(20.0)
        .child(ui::label("Nome", 12.0, k.c.text_muted))
        .child(
            TextInput::new(&s.sessions.folder_name)
                .label("Nome da pasta")
                .placeholder("Ex.: Aberturas")
                .width(None)
                .invalid(long)
                .autofocus()
                .on_edit(|s: &mut State| &mut s.sessions.folder_name)
                .on_submit(|s: &mut State, _: &mut rune::Tx| s.save_folder())
                .build(&ui::field_kit(k))
                .key("folder-name"),
        )
        .children(long.then(|| {
            ui::label(
                format!("Use até 80 caracteres. O nome tem {length}."),
                12.0,
                k.c.danger.fg,
            )
            .key("folder-name-limit")
            .role("alert")
        }));
    let mut colors = row()
        .gap(8.0)
        .role("radiogroup")
        .label("Cor da pasta")
        .focus_group();
    let ui_theme = crate::theme::kit_theme(k);
    for color in SessionColor::ALL {
        let selected = color == editor.color;
        let swatch = if color == SessionColor::None {
            k.c.layer_03
        } else {
            crate::theme::session_swatch(color.slug(), ui_theme)
        };
        colors = colors.child(
            k.interactive(
                el().size(32.0, 32.0)
                    .center()
                    .radius(16.0)
                    .border(if selected { 1.5 } else { 0.0 }, k.c.text_base)
                    .child(
                        el().size(22.0, 22.0)
                            .radius(11.0)
                            .fill(swatch)
                            .center()
                            .children(
                                (color == SessionColor::None)
                                    .then(|| icon(k.glyph.dash, 12.0).color(k.c.text_muted)),
                            ),
                    ),
            )
            .key(format!("folder-color-{}", color.slug()))
            .label(color.label())
            .help(color.label())
            .focusable(true)
            .on_press(move |s: &mut State| {
                if let Some(editor) = &mut s.sessions.folder_editor {
                    editor.color = color;
                }
            })
            .role("radio")
            .focus_selected(selected)
            .checked(selected),
        );
    }
    content = content.child(
        col()
            .gap(8.0)
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(ui::label("Cor", 12.0, k.c.text_muted))
                    .child(ui::label(editor.color.label(), 11.0, k.c.text_faint)),
            )
            .child(colors),
    );
    content = content.child(
        row()
            .w_full()
            .gap(8.0)
            .child(el().grow(1.0))
            .child(ui::action(
                "cancel-folder",
                ui::escape_button("Cancelar")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.sessions.folder_editor = None),
                k,
            ))
            .child(ui::action(
                "save-folder",
                Button::new("Salvar")
                    .variant(ButtonVariant::Submit)
                    .disabled(!valid)
                    .on_press(|s: &mut State| s.save_folder()),
                k,
            )),
    );
    Dialog::new(
        "folder-editor",
        if editor.id.is_some() {
            "Editar pasta"
        } else {
            "Nova pasta"
        },
    )
    .open(true)
    .width(400.0)
    .fit()
    .on_close(|s: &mut State| s.sessions.folder_editor = None)
    .child(content)
    .build(k, layers);
}

#[cfg(test)]
mod tests {
    use crate::{
        session_style::{DragItem, InsertSide, SessionColor, SessionDropTarget, SessionKey},
        state::{Page, State},
    };
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn embedded_mark_decodes_before_the_first_frame() {
        let [width, height] = super::mark(None).wait().expect("embedded mark must decode");
        assert!(width > 0 && height > 0);
    }

    #[test]
    #[ignore = "opt-in sidebar benchmark"]
    fn benchmark_sidebar_presentation() {
        use crate::session_style::{DragItem, SessionFolder};
        use std::{hint::black_box, time::Instant};

        fn nanos_per_call(iterations: u32, mut run: impl FnMut()) -> u128 {
            run();
            let mut samples = [0; 7];
            for sample in &mut samples {
                let start = Instant::now();
                for _ in 0..iterations {
                    run();
                }
                *sample = start.elapsed().as_nanos() / u128::from(iterations);
            }
            samples.sort_unstable();
            samples[3]
        }

        println!("sessions,folders,group_ns,drop_target_ns,build_sidebar_ns");
        let kit = crate::theme::kit(crate::state::Appearance::Dark);
        for (sessions, folders) in [(12, 4), (128, 16), (512, 64)] {
            let mut state = State::fixture();
            let config = state.workspace.reviews[0].config.clone();
            state.preferences.sessions.folders = (0..folders)
                .map(|i| SessionFolder {
                    id: format!("bench-{i}"),
                    name: format!("Pasta {i}"),
                    color: SessionColor::Blue,
                })
                .collect();
            while state.workspace.reviews.len() < sessions {
                state.register_review(config.clone());
            }
            for i in 0..state.workspace.reviews.len() {
                let entry = &mut state.workspace.reviews[i];
                entry.folder_id = Some(format!("bench-{}", i % folders));
            }
            state.sessions.order = state
                .workspace
                .reviews
                .iter()
                .rev()
                .map(|entry| SessionKey::Review(entry.key))
                .collect();
            let source = DragItem::Session(SessionKey::Review(state.workspace.reviews[0].key));
            let target = format!(
                "session-folder-bench-0/session-{}",
                state.workspace.reviews[folders].key
            );
            assert!(state.session_drop_target(&source, &target).is_some());
            let grouping = nanos_per_call(200, || {
                black_box(black_box(&state).session_groups());
            });
            let pick = nanos_per_call(200, || {
                black_box(black_box(&state).session_drop_target(&source, &target));
            });
            let build = nanos_per_call(8, || {
                black_box(super::sidebar(black_box(&state), &kit, &mut Vec::new()));
            });
            println!("{sessions},{folders},{grouping},{pick},{build}");
        }
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    fn choose_folder_action(rt: &mut Runtime<State>, id: &str, action: &str) {
        let (x, y) = rt
            .find(&format!("folder-toggle-{id}"))
            .expect("folder header");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt);
        let (x, y) = rt
            .elements()
            .into_iter()
            .find(|e| e.label.as_deref() == Some(action))
            .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
            .expect("edit menu item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }
    /// "Nova pasta…" from the sidebar's own menu, opened on its empty space.
    fn open_list_menu(rt: &mut Runtime<State>) {
        rt.secondary_down(40.0, 700.0);
        rt.secondary_up(40.0, 700.0);
        settle(rt);
        let (x, y) = rt
            .elements()
            .into_iter()
            .find(|e| e.label.as_deref() == Some("Nova pasta…"))
            .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
            .expect("new folder item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }
    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    }
    fn key(rt: &mut Runtime<State>, key: Key, shift: bool) {
        rt.key(KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        });
        settle(rt);
    }
    fn focused(rt: &Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    #[test]
    fn sidebar_reveals_the_active_game_after_reopening() {
        let mut rt = crate::tests::runtime();
        rt.set_viewport((720., 560.), 1.);
        rt.state = crate::fixtures::play_scene(15);
        let active = rt.state.play.active.unwrap();
        let target = format!("play-session-{active}");
        for open in [true, false, true] {
            rt.state.sidebar.set_open(open);
            rt.invalidate();
            settle(&mut rt);
            if open {
                let rect = rt.presented(&target).expect("active game").0;
                assert!(rect[1] >= 48. && rect[1] + rect[3] <= 512., "{rect:?}");
            }
        }
    }

    #[test]
    fn settings_keyboard_changes_sections_and_returns_to_trigger() {
        let mut rt = crate::tests::runtime();
        tap(&mut rt, "settings-nav");
        tap(&mut rt, "settings-tabs/segment0");
        key(&mut rt, Key::Down, false);
        assert_eq!(focused(&rt).as_deref(), Some("settings-tabs/segment1"));
        assert!(rt.presented("settings-analysis").is_some());
        key(&mut rt, Key::Escape, false);
        assert_eq!(focused(&rt).as_deref(), Some("settings-nav"));
    }

    #[test]
    fn collapsed_rail_navigates_without_sessions() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (720.0, 560.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        rt.state.sidebar.set_open(false);
        rt.invalidate();
        rt.frame(0.0);
        tap(&mut rt, "rail-history");
        assert_eq!(rt.state.page, Page::History);
        tap(&mut rt, "rail-settings");
        assert_eq!(rt.state.page, Page::Settings);
        tap(&mut rt, "settings-close");
        tap(&mut rt, "rail-home");
        assert_eq!(rt.state.page, Page::Home);
        assert!(
            rt.elements()
                .iter()
                .all(|e| !e.key.as_deref().is_some_and(|key| {
                    key.starts_with("rail-review-") || key.starts_with("rail-play-")
                })),
            "the compact rail carries commands only, never open sessions"
        );
        assert!(!rt.state.sidebar.is_open());
    }

    #[test]
    fn session_context_menu_moves_and_closes_from_the_pointer() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        let key = rt.state.workspace.reviews[0].key;
        rt.state.edit_folder(None, None);
        rt.state.sessions.folder_name.replace_text("Aberturas");
        rt.state.save_folder();
        settle(&mut rt);
        let (x, y) = rt.find(&format!("session-{key}")).expect("session row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        assert_eq!(
            rt.state.sessions.menu.map(|(target, _)| target),
            Some(SessionKey::Review(key))
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(&format!("session-menu-{key}-menu"))),
            "the menu surface is mounted"
        );

        let (x, y) = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.label.as_deref() == Some("Aberturas")
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("session-menu-"))
            })
            .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
            .expect("folder menu item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(key))
                .unwrap()
                .name,
            "Aberturas"
        );
        assert!(
            rt.elements().iter().any(|e| {
                e.key.as_deref() == Some(&format!("session-{key}"))
                    && e.label
                        .as_deref()
                        .is_some_and(|label| label.contains("Pasta: Aberturas"))
            }),
            "the folder is named on the session row"
        );
        assert_eq!(
            rt.state.sessions.menu, None,
            "moving to a folder closes the menu"
        );
    }

    #[test]
    fn session_context_menu_opens_from_the_keyboard_and_returns_focus() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        rt.set_tab_visits_controls(true);
        settle(&mut rt);
        let mut in_sidebar = false;
        for _ in 0..12 {
            key(&mut rt, Key::Tab, false);
            if focused(&rt).as_deref() == Some("home-nav") {
                in_sidebar = true;
                break;
            }
        }
        assert!(in_sidebar, "the sidebar list is reachable with Tab");
        // The sessions are the next list.
        let mut focused_row = false;
        for _ in 0..8 {
            key(&mut rt, Key::Tab, false);
            if focused(&rt).as_deref() == Some("session-1") {
                focused_row = true;
                break;
            }
        }
        assert!(focused_row, "the session row is reachable with Tab");

        key(&mut rt, Key::Function(10), true);
        assert_eq!(
            rt.state.sessions.menu.map(|(target, _)| target),
            Some(SessionKey::Review(1))
        );
        key(&mut rt, Key::Escape, false);
        assert_eq!(rt.state.sessions.menu, None);
        assert_eq!(focused(&rt).as_deref(), Some("session-1"), "focus returns");

        key(&mut rt, Key::ContextMenu, false);
        assert!(
            rt.state.sessions.menu.is_some(),
            "the Menu key opens it too"
        );
        key(&mut rt, Key::Escape, false);
        assert_eq!(rt.state.sessions.menu, None);
    }
    #[test]
    fn folder_editor_creates_renames_collapses_and_deletes_without_closing_sessions() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        settle(&mut rt);
        open_list_menu(&mut rt);
        settle(&mut rt);
        assert!(rt.find("folder-name").is_some());
        rt.state.sessions.folder_name.replace_text("Aberturas");
        rt.invalidate();
        settle(&mut rt);
        tap(&mut rt, "folder-color-green");
        tap(&mut rt, "save-folder");
        settle(&mut rt);
        let id = rt.state.preferences.sessions.folders[0].id.clone();
        let key = rt.state.workspace.reviews[0].key;
        rt.state
            .move_session(SessionKey::Review(key), Some(id.clone()));
        rt.state.toggle_folder(id.clone());
        rt.invalidate();
        settle(&mut rt);
        assert!(rt.find(&format!("session-{key}")).is_none());
        choose_folder_action(&mut rt, &id, "Editar pasta…");
        settle(&mut rt);
        rt.state.sessions.folder_name.replace_text("Estudos");
        rt.invalidate();
        settle(&mut rt);
        tap(&mut rt, "save-folder");
        settle(&mut rt);
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(key))
                .unwrap()
                .name,
            "Estudos"
        );
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(key))
                .unwrap()
                .color,
            crate::session_style::SessionColor::Green
        );
        choose_folder_action(&mut rt, &id, "Excluir pasta");
        settle(&mut rt);
        assert!(rt.state.preferences.sessions.folders.is_empty());
        assert!(rt.find(&format!("session-{key}")).is_some());
    }
    #[test]
    fn folder_context_menu_supports_keyboard_and_returns_focus() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        rt.set_tab_visits_controls(true);
        let session = rt.state.workspace.reviews[0].key;
        crate::fixtures::file_session(
            &mut rt.state,
            session,
            crate::session_style::SessionColor::Blue,
        );
        settle(&mut rt);
        tap(&mut rt, "folder-toggle-fixture-blue");
        settle(&mut rt);
        assert!(
            rt.state
                .preferences
                .sessions
                .collapsed_folders
                .contains("fixture-blue")
        );
        assert_eq!(
            focused(&rt).as_deref(),
            Some("folder-toggle-fixture-blue"),
            "folder keeps keyboard focus after collapsing"
        );
        key(&mut rt, Key::Function(10), true);
        assert_eq!(
            rt.state
                .sessions
                .folder_menu
                .as_ref()
                .map(|(id, _)| id.as_str()),
            Some("fixture-blue")
        );
        key(&mut rt, Key::Escape, false);
        assert!(rt.state.sessions.folder_menu.is_none());
        assert_eq!(focused(&rt).as_deref(), Some("folder-toggle-fixture-blue"));
        key(&mut rt, Key::Enter, false);
        assert!(
            !rt.state
                .preferences
                .sessions
                .collapsed_folders
                .contains("fixture-blue")
        );
        assert!(rt.find(&format!("session-{session}")).is_some());
    }
    fn begin_drag(rt: &mut Runtime<State>, source: &str) {
        let (x, y) = rt
            .find(source)
            .unwrap_or_else(|| panic!("drag source {source} not found"));
        rt.pointer_down(x, y);
        rt.pointer_move(x + 10.0, y);
        settle(rt);
        assert!(rt.state.sessions.drag.is_some());
    }

    fn drop_on(rt: &mut Runtime<State>, target: &str) {
        let (x, y) = rt.find(target).expect("drop target");
        rt.pointer_move(x, y);
        settle(rt);
        assert!(rt.state.sessions.drag.as_ref().unwrap().target.is_some());
        rt.pointer_up(x, y);
        settle(rt);
        assert!(rt.state.sessions.drag.is_none());
    }

    #[test]
    fn dragging_reorders_folders_and_their_sessions_in_both_directions() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::workspace_scene();
        let first = rt.state.workspace.reviews[0].key;
        let second = rt.state.workspace.reviews[1].key;
        crate::fixtures::file_session(&mut rt.state, first, SessionColor::Blue);
        crate::fixtures::file_session(&mut rt.state, second, SessionColor::Amber);
        rt.state
            .move_session(SessionKey::Review(second), Some("fixture-blue".into()));
        rt.state.toggle_folder("fixture-amber".into());
        let active = rt.state.workspace.active;
        let blue = "folder-toggle-fixture-blue";
        let amber = "folder-toggle-fixture-amber";
        let first_row = format!("session-{first}");
        let second_row = format!("session-{second}");
        settle(&mut rt);

        begin_drag(&mut rt, blue);
        let (x, y) = rt.find(amber).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert!(rt.find("session-reorder-indicator").is_some());
        key(&mut rt, Key::Escape, false);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(rt.find(blue).unwrap().1 < rt.find(amber).unwrap().1);

        begin_drag(&mut rt, amber);
        drop_on(&mut rt, blue);
        assert!(rt.find(amber).unwrap().1 < rt.find(blue).unwrap().1);
        let serialized = serde_json::to_string(&rt.state.preferences).unwrap();
        let restored: crate::state::Preferences = serde_json::from_str(&serialized).unwrap();
        assert_eq!(restored.sessions.folders[0].id, "fixture-amber");
        assert!(
            restored
                .sessions
                .collapsed_folders
                .contains("fixture-amber")
        );
        assert!(rt.find(&first_row).is_some());

        begin_drag(&mut rt, amber);
        drop_on(&mut rt, &second_row);
        assert!(rt.find(blue).unwrap().1 < rt.find(amber).unwrap().1);

        begin_drag(&mut rt, &first_row);
        drop_on(&mut rt, &second_row);
        assert!(rt.find(&second_row).unwrap().1 < rt.find(&first_row).unwrap().1);
        assert_eq!(rt.state.workspace.active, active);
        assert_eq!(rt.state.workspace.reviews[0].key, first);
        assert_eq!(rt.state.workspace.reviews[1].key, second);

        begin_drag(&mut rt, &first_row);
        drop_on(&mut rt, &second_row);
        assert!(rt.find(&first_row).unwrap().1 < rt.find(&second_row).unwrap().1);
        assert_eq!(rt.state.workspace.active, active);
    }

    #[test]
    fn dragging_moves_between_folders_and_unfiled_without_switching_reviews() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::workspace_scene();
        let first = rt.state.workspace.reviews[0].key;
        let second = rt.state.workspace.reviews[1].key;
        crate::fixtures::file_session(
            &mut rt.state,
            first,
            crate::session_style::SessionColor::Blue,
        );
        crate::fixtures::file_session(
            &mut rt.state,
            second,
            crate::session_style::SessionColor::Amber,
        );
        rt.state.toggle_folder("fixture-blue".into());
        let original: Vec<_> = rt
            .state
            .workspace
            .reviews
            .iter()
            .map(|entry| entry.key)
            .collect();
        let active = rt.state.workspace.active;
        settle(&mut rt);
        begin_drag(&mut rt, &format!("session-{second}"));
        drop_on(&mut rt, "folder-toggle-fixture-blue");
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(second))
                .unwrap()
                .id,
            "fixture-blue"
        );
        assert!(
            !rt.state
                .preferences
                .sessions
                .collapsed_folders
                .contains("fixture-blue")
        );
        assert_eq!(
            rt.state.workspace.active, active,
            "dragging must not navigate or restart analysis"
        );
        begin_drag(&mut rt, &format!("session-{second}"));
        drop_on(&mut rt, "folder-toggle-fixture-amber");
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(second))
                .unwrap()
                .id,
            "fixture-amber"
        );
        begin_drag(&mut rt, &format!("session-{second}"));
        drop_on(&mut rt, "session-unfiled");
        assert!(
            rt.state
                .session_folder(SessionKey::Review(second))
                .is_none()
        );
        assert_eq!(
            rt.state
                .workspace
                .reviews
                .iter()
                .map(|entry| entry.key)
                .collect::<Vec<_>>(),
            original
        );
    }

    #[test]
    fn dragging_cancels_on_escape_and_outside_drop_and_click_still_navigates() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::workspace_scene();
        let session = rt.state.workspace.reviews[1].key;
        crate::fixtures::file_session(
            &mut rt.state,
            session,
            crate::session_style::SessionColor::Blue,
        );
        settle(&mut rt);
        begin_drag(&mut rt, &format!("session-{session}"));
        key(&mut rt, Key::Escape, false);
        assert!(rt.state.sessions.drag.is_none());
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(session))
                .unwrap()
                .id,
            "fixture-blue"
        );
        begin_drag(&mut rt, &format!("session-{session}"));
        rt.pointer_move(1100.0, 100.0);
        rt.pointer_up(1100.0, 100.0);
        settle(&mut rt);
        assert!(rt.state.sessions.drag.is_none());
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(session))
                .unwrap()
                .id,
            "fixture-blue"
        );
        tap(&mut rt, &format!("session-{session}"));
        settle(&mut rt);
        assert_eq!(rt.state.workspace.active, Some(session));
        assert!(rt.state.sessions.drag.is_none());
    }

    #[test]
    fn dragging_back_near_origin_updates_point_and_clears_previous_target() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::workspace_scene();
        let first = rt.state.workspace.reviews[0].key;
        let second = rt.state.workspace.reviews[1].key;
        crate::fixtures::file_session(&mut rt.state, first, SessionColor::Blue);
        crate::fixtures::file_session(&mut rt.state, second, SessionColor::Amber);
        settle(&mut rt);

        let source = format!("session-{second}");
        let (sx, sy) = rt.find(&source).expect("drag source");
        let (tx, ty) = rt
            .find("folder-toggle-fixture-blue")
            .expect("target folder");
        rt.pointer_down(sx, sy);
        rt.pointer_move(tx, ty);
        settle(&mut rt);
        assert!(rt.state.sessions.drag.as_ref().unwrap().target.is_some());

        // Returning within the 6px start hysteresis must still update the active drag.
        rt.pointer_move(sx + 2.0, sy + 1.0);
        settle(&mut rt);
        let active = rt
            .state
            .sessions
            .drag
            .as_ref()
            .expect("drag remains active");
        assert_eq!(active.point, [sx + 2.0, sy + 1.0]);
        assert_eq!(active.target, None);

        rt.pointer_up(sx + 2.0, sy + 1.0);
        settle(&mut rt);
        assert!(rt.state.sessions.drag.is_none());
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Review(second))
                .unwrap()
                .id,
            "fixture-amber"
        );
    }

    #[test]
    fn game_rows_support_folder_context_menus_from_the_pointer() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::play_scene(2);
        let key = rt.state.play.sessions[1].key;
        crate::fixtures::file_play_session(&mut rt.state, key, SessionColor::Blue);
        settle(&mut rt);

        let row = format!("play-session-{key}");
        assert!(rt.find(&row).is_some(), "the game row is visible");
        assert!(
            rt.elements().iter().any(|e| {
                e.key.as_deref() == Some(&row)
                    && e.label
                        .as_deref()
                        .is_some_and(|label| label.contains("Pasta: Aberturas"))
            }),
            "the game row names its folder"
        );
        let (x, y) = rt.find(&row).expect("game row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        assert_eq!(
            rt.state.sessions.menu.map(|(target, _)| target),
            Some(SessionKey::Play(key))
        );
        let (x, y) = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.label.as_deref() == Some("Sem pasta")
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("play-menu-"))
            })
            .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
            .expect("unfiled menu item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(rt.state.session_folder(SessionKey::Play(key)).is_none());
        assert_eq!(rt.state.sessions.menu, None);
        assert!(rt.find(&row).is_some(), "moving a game keeps it open");

        let (x, y) = rt.find(&row).expect("game row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        let (x, y) = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.label.as_deref() == Some("Fechar sessão")
                    && e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("play-menu-"))
            })
            .map(|e| (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0))
            .expect("close menu item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.sessions.closing, Some(SessionKey::Play(key)));
        tap(&mut rt, "close-session-confirm");
        settle(&mut rt);
        assert!(rt.state.play.sessions.iter().all(|entry| entry.key != key));
        assert!(rt.find(&row).is_none());
    }

    #[test]
    fn dragging_games_between_folders_and_unfiled_does_not_switch_matches() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::play_scene(2);
        let first = rt.state.play.sessions[0].key;
        let key = rt.state.play.sessions[1].key;
        crate::fixtures::file_play_session(&mut rt.state, first, SessionColor::Blue);
        crate::fixtures::file_play_session(&mut rt.state, key, SessionColor::Amber);
        settle(&mut rt);
        let row = format!("play-session-{key}");
        let active = rt.state.play.active;

        begin_drag(&mut rt, &row);
        drop_on(&mut rt, "folder-toggle-fixture-blue");
        assert_eq!(
            rt.state
                .session_folder(SessionKey::Play(key))
                .expect("filed game")
                .id,
            "fixture-blue"
        );
        assert_eq!(rt.state.play.active, active, "drag must not switch matches");

        begin_drag(&mut rt, &row);
        drop_on(&mut rt, "session-unfiled");
        assert!(rt.state.session_folder(SessionKey::Play(key)).is_none());
        assert_eq!(rt.state.play.active, active);
        assert_eq!(rt.state.play.sessions[1].key, key);
    }

    #[test]
    fn expanded_sidebar_follows_the_saved_game_order() {
        let mut rt = rune::App::new(crate::spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::play_scene(2);
        let first = rt.state.play.sessions[0].key;
        let second = rt.state.play.sessions[1].key;
        rt.state.apply_session_drop(
            DragItem::Session(SessionKey::Play(first)),
            SessionDropTarget::Reorder(
                DragItem::Session(SessionKey::Play(second)),
                InsertSide::After,
            ),
        );
        settle(&mut rt);
        let y = |key: u64| {
            rt.find(&format!("play-session-{key}"))
                .unwrap_or_else(|| panic!("sidebar game {key}"))
                .1
        };
        assert!(y(second) < y(first));
    }
}
