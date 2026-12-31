//! Saved reviews: every one of them, found by player, result or date.
use super::{icons, ui};
use crate::{
    features::history::{Period, ResultFilter},
    layout::Layout,
    state::{Page, State},
};
use engineroom_backend::db::games::GameSummary;
use rune::{El, GrowthSpec, ScrollSpec, col, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem, Select};
use std::rc::Rc;

/// Content width from which the date keeps its own column.
const DATE_COLUMN: f32 = 760.0;
/// Content width from which the accuracies keep their own columns.
const ACCURACY_COLUMNS: f32 = 560.0;
/// Height of an entry whose details moved to a second line.
const TWO_LINES: f32 = 56.0;
/// Placeholders shown while the first page is read.
const LOADING_ROWS: usize = 6;
const FILTER_WIDTH: f32 = 176.0;

/// Which details of an entry have a column of their own.
#[derive(Clone, Copy)]
struct Columns {
    accuracy: bool,
    date: bool,
}

impl Columns {
    fn fit(width: f32) -> Self {
        Self {
            accuracy: width >= ACCURACY_COLUMNS,
            date: width >= DATE_COLUMN,
        }
    }

    fn row_height(self) -> f32 {
        if self.accuracy && self.date {
            ui::ROW_HEIGHT
        } else {
            TWO_LINES
        }
    }

    /// Lays out one row: the game takes what the fixed columns leave.
    fn row(self, [game, result, white, black, date, end]: [El; 6]) -> El {
        let cell = |cell: El, width: f32| row().w(width).center_y().child(cell);
        row()
            .center_y()
            .gap(12.0)
            .child(col().key("game").grow(1.0).w(0.0).min_w(0.0).child(game))
            .child(cell(result, 76.0).key("result"))
            .children(self.accuracy.then(|| cell(white, 68.0).key("white")))
            .children(self.accuracy.then(|| cell(black, 68.0).key("black")))
            .children(self.date.then(|| cell(date, 88.0).key("date")))
            .child(cell(end, 28.0).key("end"))
    }
}

pub fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let history = &s.history;
    // The page starts where its bar does.
    let padding = 16.0;
    let columns = Columns::fit(layout.width - padding * 2.0);
    let active = history.query().is_active();
    let failed = history.error.is_some();
    let empty_library = show_empty_library(
        history.shown.as_ref().map(|query| query.is_active()),
        active,
        history.items.is_empty(),
        failed,
    );
    let mut head = col().key("history-head").w_full().gap(12.0);
    if !empty_library {
        head = head.child(filters(s, columns, k, layers));
    }
    if let Some(game) = history
        .confirm_delete
        .and_then(|id| history.items.iter().find(|game| game.id == id))
    {
        head = head.child(confirmation(s, game, k));
    }
    if let Some(error) = &history.error {
        head = head.child(
            ui::failure(
                &format!("{}: {error}", history.error_context()),
                (!history.loading).then(|| {
                    ui::button("history-retry", "Tentar novamente", k)
                        .on_press(State::retry_history)
                }),
                k,
            )
            .key("history-error"),
        );
    }
    let body = if !history.items.is_empty() {
        head = head.child(titles(columns, k));
        list(s, columns, k)
    } else if empty_library {
        ui::empty_state(
            "Nenhuma revisão salva",
            Some("Analise uma partida para começar sua primeira revisão."),
            Some(
                ui::primary_button("history-empty-import", "Revisar partida", k)
                    .on_press(|s: &mut State| s.navigate(Page::Home)),
            ),
            Some(&icons::HISTORY),
            k,
        )
    } else if show_empty_search(
        history.shown.as_ref().map(|query| query.is_active()),
        history.items.is_empty(),
        failed,
    ) {
        ui::empty_state(
            "Nenhuma revisão encontrada",
            Some("Procure outro nome ou mude o resultado e o período."),
            Some(
                row().child(
                    ui::button("history-clear-filters", "Limpar filtros", k)
                        .on_press(|s: &mut State| s.history.clear_filters()),
                ),
            ),
            Some(&icons::HISTORY),
            k,
        )
    } else if history.loading {
        head = head.child(titles(columns, k));
        col()
            .w_full()
            .role("status")
            .label("Carregando revisões salvas…")
            .child(ui::loading_rows(LOADING_ROWS, columns.row_height(), k))
    } else {
        col()
    };
    let status = if history.opening() {
        Some("Abrindo revisão…".to_owned())
    } else {
        (history.total > 0).then(|| {
            let searched = history
                .shown
                .as_ref()
                .is_some_and(|query| query.is_active());
            count_label(searched, history.items.len(), history.total)
        })
    };
    entry_menu(s, k, layers);
    ui::screen(
        ui::bar(
            "Histórico",
            status.map(|status| {
                ui::label(status, 13.0, k.c.text_muted)
                    .key("history-count")
                    .role("status")
            }),
            k,
        ),
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                head.px(padding)
                    .pt(4.0)
                    .pb(if history.items.is_empty() && !history.loading {
                        12.0
                    } else {
                        4.0
                    }),
            )
            .child(
                col()
                    .key("history-page")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        col()
                            .key("history-content")
                            .w_full()
                            .px(padding)
                            .pb(padding)
                            .gap(12.0)
                            .child(body.key("history-body")),
                    ),
            ),
    )
}

fn filters(s: &State, columns: Columns, k: &Kit, layers: &mut Vec<El>) -> El {
    let result = Select::new(
        "history-result",
        &ResultFilter::ALL.map(ResultFilter::label),
    )
    .label("Resultado")
    .width(FILTER_WIDTH)
    .current(Some(s.history.result.label()))
    .open(s.history.result_open)
    .on_toggle(|s: &mut State| s.history.result_open = !s.history.result_open)
    .on_close(|s: &mut State| s.history.result_open = false)
    .on_choose(|s: &mut State, label, _| {
        s.history.result_open = false;
        if let Some(result) = ResultFilter::ALL.into_iter().find(|r| r.label() == label) {
            s.history.result = result;
        }
    })
    .build(k, layers);
    let period = Select::new("history-period", &Period::ALL.map(Period::label))
        .label("Período")
        .width(FILTER_WIDTH)
        .current(Some(s.history.period.label()))
        .open(s.history.period_open)
        .on_toggle(|s: &mut State| s.history.period_open = !s.history.period_open)
        .on_close(|s: &mut State| s.history.period_open = false)
        .on_choose(|s: &mut State, label, _| {
            s.history.period_open = false;
            if let Some(period) = Period::ALL.into_iter().find(|p| p.label() == label) {
                s.history.period = period;
            }
        })
        .build(k, layers);
    let name = ui::search_field(
        &s.history.filter,
        "Buscar jogador",
        "Nome do jogador",
        |s: &mut State| &mut s.history.filter,
        |_| {},
    )
    .build(&ui::field_kit(k))
    .key("history-search");
    let name = col().key("history-name").min_w(0.0).child(name);
    let choices = row()
        .key("history-choices")
        .gap(8.0)
        .child(result)
        .child(period);
    if columns.accuracy {
        row().center_y().child(name.w(0.0).grow(1.0)).child(choices)
    } else {
        col().child(name.w_full()).child(choices)
    }
    .key("history-filters")
    .w_full()
    .gap(8.0)
}

fn confirmation(s: &State, game: &GameSummary, k: &Kit) -> El {
    let id = game.id;
    let mut confirmation = col()
        .role("alertdialog")
        .gap(10.0)
        .child(ui::label(
            "Excluir esta revisão salva?",
            16.0,
            k.c.text_base,
        ))
        .child(ui::label(players(game), 14.0, k.c.text_base).wrap())
        .child(ui::label("Ela será removida do histórico.", 12.0, k.c.text_muted).wrap());
    if let Some(error) = &s.history.delete_error {
        confirmation =
            confirmation.child(ui::label(error, 12.0, k.c.danger.fg).role("alert").wrap());
    }
    let pending = s.history.delete_pending;
    let confirmation = confirmation.child(
        row()
            .flex_wrap()
            .gap(8.0)
            .child(
                ui::action(
                    "history-delete-cancel",
                    ui::escape_button("Cancelar").control_size(ControlSize::ExtraLarge),
                    k,
                )
                .autofocus()
                .disabled(pending)
                .on_press(cancel_delete),
            )
            .child(
                ui::danger_button(
                    "history-delete-confirm",
                    if pending {
                        "Excluindo…"
                    } else {
                        "Excluir revisão"
                    },
                    k,
                )
                .disabled(pending)
                .on_press(State::confirm_history_delete),
            ),
    );
    ui::group(confirmation, k)
        .key(format!("history-confirm-{id}"))
        .max_w(520.0)
}

fn titles(columns: Columns, k: &Kit) -> El {
    let title = |title: &str| ui::label(title, 12.0, k.c.text_muted);
    columns
        .row([
            title("Partida"),
            title("Resultado"),
            title("Brancas"),
            title("Pretas"),
            title("Data"),
            rune::el(),
        ])
        .key("history-titles")
        .w_full()
        .h(24.0)
        .px(10.0)
        .a11y_hidden()
}

fn list(s: &State, columns: Columns, k: &Kit) -> El {
    // Only the rows near the viewport are built and laid out: a loaded
    // history grows by pages of 100.
    let kit = Rc::new(k.clone());
    let rows = col()
        .key("history-list")
        .w_full()
        .gap(2.0)
        .growth(GrowthSpec::default())
        .virtual_rows(
            s.history.items.len(),
            columns.row_height(),
            |s: &State, i| {
                s.history
                    .items
                    .get(i)
                    .map_or_else(
                        || format!("history-entry-stale-{i}"),
                        |game| format!("history-entry-{}", game.id),
                    )
                    .into()
            },
            move |s: &State, i| {
                s.history.items.get(i).map_or_else(rune::el, |game| {
                    // The list keys this wrapper, and the row keeps its own key.
                    col().w_full().child(entry(s, game, columns, &kit))
                })
            },
        )
        // Row keys are read again only when the games change.
        .virtual_rows_version(s.history.items.revision())
        .virtual_overscan(ui::LIST_OVERSCAN.0, ui::LIST_OVERSCAN.1);
    let more = s.history.cursor.is_some().then(|| {
        let paging = s.history.loading && !s.history.opening();
        ui::button(
            "history-more",
            if paging {
                "Carregando…"
            } else {
                "Carregar mais"
            },
            k,
        )
        .disabled(s.history.loading)
        .on_press(State::next_history)
    });
    col()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(rows)
        .children(more)
}

/// One saved review. Built only while its row is in the virtual window.
fn entry(s: &State, game: &GameSummary, columns: Columns, k: &Kit) -> El {
    let id = game.id;
    let date = display_date(&game.created_at);
    let day = date.split(' ').next().unwrap_or_default().to_owned();
    let white = format!("{:.1}%", game.accuracy_white);
    let black = format!("{:.1}%", game.accuracy_black);
    let mut second = Vec::new();
    if !columns.accuracy {
        second.push(format!("Brancas {white} · Pretas {black}"));
    }
    if !columns.date {
        second.push(day.clone());
    }
    let muted = |value: &str| ui::label(value, 13.0, k.c.text_muted);
    let name = col()
        .gap(2.0)
        .child(ui::label(players(game), 14.0, k.c.text_base).truncate())
        .children(
            (!second.is_empty())
                .then(|| ui::label(second.join(" · "), 12.0, k.c.text_muted).truncate()),
        );
    let open = matches!(s.history.menu, Some((menu, _)) if menu == id);
    let more = ui::icon_feedback(
        IconButton::new(&icons::MORE)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(format!("Mais ações para {}", players(game)))
            .disabled(s.history.delete_pending)
            .build(k),
        k,
    )
    .key(format!("more-{id}"))
    .on_press(move |s: &mut State| s.history.menu = Some((id, None)));
    // Quiet until the row is pointed at or focused; its menu also opens from
    // the row itself, by the secondary button or Shift+F10.
    let more = if open {
        more
    } else {
        more.group_opacity(0.0, 1.0)
    };
    let more = Menu::new(menu_key(id))
        .trigger(more)
        .open(open)
        .build_trigger(k);
    ui::line(
        columns.row([
            name,
            muted(&game.result),
            muted(&white),
            muted(&black),
            muted(&day),
            more,
        ]),
        open,
        k,
    )
    .h(columns.row_height())
    .key(format!("open-{id}"))
    .hover_group_focus()
    .focusable(true)
    .press_on_return()
    .role("button")
    .label(format!(
        "Abrir {}, {}, brancas {white}, pretas {black}, {day}",
        players(game),
        game.result
    ))
    .help(format!("{} · {date} · {}", players(game), details(game)))
    .hover_fill(k.c.layer_01)
    .on_press(move |s: &mut State| s.history_open(id, false))
    .on_secondary_press(move |s: &mut State, press, _| s.history.menu = Some((id, Some(press))))
}

fn menu_key(id: i64) -> String {
    format!("history-menu-{id}")
}

/// The menu of the entry it was opened for, outside the virtual list.
fn entry_menu(s: &State, k: &Kit, layers: &mut Vec<El>) {
    let Some((id, press)) = s.history.menu else {
        return;
    };
    let Some(game) = s.history.items.iter().find(|game| game.id == id) else {
        return;
    };
    let menu = Menu::new(menu_key(id)).open(true).min_width(220.0);
    let menu = match press {
        Some(press) => menu.at(press.x, press.y),
        None => menu,
    };
    menu.group_label(details(game))
        .item(
            MenuItem::new("Abrir revisão")
                .key("history-menu-open")
                .icon(&icons::REVIEW)
                .on_select(move |s: &mut State| s.history_open(id, false)),
        )
        .item(
            MenuItem::new("Reanalisar")
                .key("history-menu-reanalyze")
                .icon(&icons::RETURN)
                .on_select(move |s: &mut State| s.history_open(id, true)),
        )
        .separator()
        .item(
            MenuItem::new("Excluir…")
                .key("history-menu-delete")
                .icon(&icons::TRASH)
                .danger(true)
                .on_select_tx(move |s: &mut State, tx: &mut rune::Tx| {
                    s.request_history_delete(id);
                    // The closing menu hands focus back to its button.
                    tx.focus_when_shown("history-delete-cancel", true);
                }),
        )
        .on_close(|s: &mut State| s.history.menu = None)
        .build_overlay(k, layers);
}

fn players(game: &GameSummary) -> String {
    format!("{} × {}", game.white, game.black)
}

/// How long the game was and how it was analysed.
fn details(game: &GameSummary) -> String {
    let analysis = match game.analysis_kind.as_str() {
        "auto-fast" => "Rápida".to_string(),
        "auto-deep" => "Profunda".to_string(),
        _ if game.mode == engineroom_backend::db::mode::Mode::Time => {
            format!("{:.1} s/lance", game.depth as f64 / 1000.0)
        }
        _ => format!("Profundidade {}", game.depth),
    };
    let lines = if game.multipv == 1 { "linha" } else { "linhas" };
    format!(
        "{} lances · {analysis} · {} {lines}",
        game.plies.div_ceil(2),
        game.multipv
    )
}

/// `2026-11-10 14:32:08` (UTC, as stored) as `10/11/2026 14:32 UTC`.
/// Anything else is shown as it came.
pub(crate) fn display_date(stored: &str) -> String {
    let date = stored.get(..10).and_then(|date| {
        let mut parts = date.split('-');
        let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
        (year.len() == 4 && parts.next().is_none()).then(|| format!("{day}/{month}/{year}"))
    });
    match (date, stored.get(11..16)) {
        (Some(date), Some(time)) => format!("{date} {time} UTC"),
        (Some(date), None) => date,
        (None, _) => stored.to_owned(),
    }
}

/// Cancels the pending delete confirmation and returns focus to the menu
/// button of its entry. The virtual list may have released the entry while the page
/// showed the confirmation, so it is scrolled back and focused once it mounts
/// again. Nothing moves while a deletion is in flight (cancel is refused).
pub(crate) fn cancel_delete(s: &mut State, tx: &mut rune::Tx) {
    let target = s.history.confirm_delete;
    s.cancel_history_delete();
    if let Some(id) = target.filter(|_| s.history.confirm_delete.is_none()) {
        tx.scroll_into_view(format!("history-entry-{id}"));
        tx.focus_when_shown(format!("more-{id}"), true);
    }
}

/// How many reviews the filters found, or how many of them are loaded.
fn count_label(searched: bool, loaded: usize, total: i64) -> String {
    let partial = (loaded as i64) < total;
    match (searched, partial, total) {
        (true, false, 1) => "1 encontrada".into(),
        (true, false, _) => format!("{total} encontradas"),
        (true, true, _) => format!("{loaded} de {total} encontradas"),
        (false, false, 1) => "1 revisão".into(),
        (false, false, _) => format!("{total} revisões"),
        (false, true, _) => format!("{loaded} de {total} revisões"),
    }
}

/// `searched` tells whether the answer on screen used a filter, and is `None`
/// before the first one. `active` tells whether the person has one set now.
fn show_empty_library(searched: Option<bool>, active: bool, empty: bool, error: bool) -> bool {
    searched == Some(false) && !active && empty && !error
}

fn show_empty_search(searched: Option<bool>, empty: bool, error: bool) -> bool {
    searched == Some(true) && empty && !error
}

#[cfg(test)]
mod tests {
    use super::{show_empty_library, show_empty_search};

    #[test]
    fn confirmation_actions_remain_usable_at_supported_sizes() {
        use crate::{spec, state::Page};
        use rune::{Env, Key, KeyEvent};

        for size in [(1920.0, 1080.0), (900.0, 700.0), (720.0, 560.0)] {
            let mut rt = rune::App::new(spec()).headless_runtime(
                size,
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.state.page = Page::History;
            rt.state
                .history
                .items
                .push(engineroom_backend::db::games::GameSummary {
                    id: 1,
                    white: "José Silva".into(),
                    black: "Ana Costa".into(),
                    result: "1-0".into(),
                    plies: 40,
                    engine_tier: "custom".into(),
                    mode: engineroom_backend::db::mode::Mode::Depth,
                    analysis_kind: "manual".into(),
                    depth: 20,
                    multipv: 2,
                    accuracy_white: 80.0,
                    accuracy_black: 70.0,
                    created_at: "2026-11-10".into(),
                });
            rt.state.history.total = 1;
            rt.state.request_history_delete(1);
            rt.invalidate();
            rt.frame(0.0);
            for name in ["history-delete-cancel", "history-delete-confirm"] {
                let (x, y) = rt.find(name).expect("confirmation action exists");
                assert!(
                    x > 0.0 && x < size.0 && y > 0.0 && y < size.1,
                    "{name} is visible at {size:?}: {x}, {y}"
                );
            }
            rt.set_tab_visits_controls(true);
            for _ in 0..100 {
                if rt
                    .elements()
                    .iter()
                    .any(|e| e.focused && e.key.as_deref() == Some("history-delete-confirm"))
                {
                    break;
                }
                rt.key(KeyEvent {
                    key: Key::Tab,
                    mods: Default::default(),
                });
                rt.frame(1.0 / 60.0);
            }
            assert!(
                rt.elements()
                    .iter()
                    .any(|e| e.focused && e.key.as_deref() == Some("history-delete-confirm"))
            );
            rt.key(KeyEvent {
                key: Key::Text(" ".into()),
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert!(
                rt.state.history.delete_error.is_some(),
                "unavailable bridge reports an error"
            );
            rt.key(KeyEvent {
                key: Key::Text(" ".into()),
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert!(
                rt.state.history.delete_error.is_some(),
                "retry remains available"
            );
            rt.state.history.delete_pending = true;
            rt.invalidate();
            rt.frame(0.0);
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert_eq!(
                rt.state.history.confirm_delete,
                Some(1),
                "pending deletion cannot be cancelled"
            );
            rt.state.history.delete_pending = false;
            rt.invalidate();
            rt.frame(0.0);
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Default::default(),
            });
            rt.frame(0.0);
            assert_eq!(
                rt.state.history.confirm_delete, None,
                "escape cancels after failure"
            );
        }
    }

    #[test]
    fn long_history_builds_a_window_and_scrolls_to_every_entry() {
        use crate::{spec, state::Page};
        use rune::{Env, Key, KeyEvent};

        let mut rt = rune::App::new(spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state.page = Page::History;
        for id in 1..=300 {
            rt.state
                .history
                .items
                .push(engineroom_backend::db::games::GameSummary {
                    id,
                    white: format!("Branco {id}"),
                    black: "Preta".into(),
                    result: "1-0".into(),
                    plies: 40,
                    engine_tier: "custom".into(),
                    mode: engineroom_backend::db::mode::Mode::Depth,
                    analysis_kind: "manual".into(),
                    depth: 20,
                    multipv: 2,
                    accuracy_white: 80.0,
                    accuracy_black: 70.0,
                    created_at: "2026-11-10".into(),
                });
        }
        rt.state.history.total = 400;
        rt.state.history.cursor = Some(engineroom_backend::db::games::GameCursor {
            created_at: "2026-11-10".into(),
            id: 300,
        });
        rt.invalidate();
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        let built = |rt: &rune::Runtime<crate::state::State>| {
            rt.elements()
                .iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("open-")))
                .count()
        };
        assert!(rt.find("open-1").is_some(), "the first entry is built");
        assert!(
            built(&rt) < 40,
            "only the window around the viewport is built, not 300 entries: {}",
            built(&rt)
        );
        // Scrolling reaches the last loaded entry and the next-page button.
        for _ in 0..400 {
            if rt.find("history-more").is_some() && rt.find("open-300").is_some() {
                break;
            }
            rt.wheel(600.0, 500.0, -2000.0);
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        }
        assert!(rt.find("open-300").is_some(), "the last entry is reachable");
        assert!(
            rt.find("history-more").is_some(),
            "loading more stays reachable"
        );
        assert!(
            rt.find("open-1").is_none(),
            "scrolled-out entries are released"
        );
        assert!(built(&rt) < 40);
        // The last entry is on screen, not only built in the overscan.
        let visible = |rt: &rune::Runtime<crate::state::State>, key: &str| {
            rt.presented(key)
                .is_some_and(|(r, ..)| r[1] >= 0.0 && r[1] + r[3] <= 900.0)
        };
        for _ in 0..40 {
            if visible(&rt, "more-300") {
                break;
            }
            rt.wheel(600.0, 500.0, -400.0);
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        }
        assert!(visible(&rt, "more-300"), "the last entry scrolls into view");
        // Cancelling a delete returns focus to its entry, even though the
        // confirmation scrolled the page away from the virtual window.
        let tap = |rt: &mut rune::Runtime<crate::state::State>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is built"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
        };
        tap(&mut rt, "more-300");
        tap(&mut rt, "history-menu-delete");
        assert_eq!(rt.state.history.confirm_delete, Some(300));
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some("history-delete-cancel")),
            "the confirmation takes the focus from the closing menu"
        );
        tap(&mut rt, "history-delete-cancel");
        assert_eq!(rt.state.history.confirm_delete, None);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some("more-300")),
            "focus returns to the entry's menu button"
        );
        assert!(visible(&rt, "more-300"), "the focused entry is on screen");
        tap(&mut rt, "more-300");
        tap(&mut rt, "history-menu-delete");
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Default::default(),
        });
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.history.confirm_delete, None);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some("more-300")),
            "escape also returns focus to the entry"
        );
        assert!(visible(&rt, "more-300"));
    }

    #[test]
    fn reused_rows_follow_renames_reorders_and_deletes() {
        use crate::{spec, state::Page};
        use rune::Env;

        let mut rt = rune::App::new(spec()).headless_runtime(
            (1220.0, 1400.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state.page = Page::History;
        rt.state.history.items = (1..=3)
            .map(|id| engineroom_backend::db::games::GameSummary {
                id,
                white: format!("Branco {id}"),
                black: "Preta".into(),
                result: "1-0".into(),
                plies: 40,
                engine_tier: "custom".into(),
                mode: engineroom_backend::db::mode::Mode::Depth,
                analysis_kind: "manual".into(),
                depth: 20,
                multipv: 2,
                accuracy_white: 80.0,
                accuracy_black: 70.0,
                created_at: "2026-11-10".into(),
            })
            .collect();
        rt.state.history.total = 3;
        // Entry IDs from top to bottom once the change settles.
        let shown = |rt: &mut rune::Runtime<crate::state::State>| {
            rt.invalidate();
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
            let mut rows: Vec<_> = (1..=3)
                .filter_map(|id| rt.find(&format!("open-{id}")).map(|(_, y)| (y, id)))
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            rows.into_iter().map(|(_, id)| id).collect::<Vec<i64>>()
        };
        assert_eq!(shown(&mut rt), [1, 2, 3]);
        // Same number of rows: only the version tells the list to read keys.
        rt.state.history.items.reverse();
        assert_eq!(shown(&mut rt), [3, 2, 1]);
        rt.state.history.items.swap(0, 2);
        assert_eq!(shown(&mut rt), [1, 2, 3]);
        rt.state.history.apply_deleted(3, Ok(()));
        assert_eq!(shown(&mut rt), [1, 2]);
    }

    #[test]
    fn count_describes_search_and_partial_pages() {
        use super::count_label;
        assert_eq!(count_label(false, 1, 1), "1 revisão");
        assert_eq!(count_label(false, 100, 400), "100 de 400 revisões");
        assert_eq!(count_label(true, 1, 1), "1 encontrada");
        assert_eq!(count_label(true, 2, 2), "2 encontradas");
        assert_eq!(count_label(true, 100, 140), "100 de 140 encontradas");
    }

    #[test]
    fn a_row_opens_from_the_keyboard_and_its_menu_from_the_pointer() {
        use crate::{features::history::HistoryOperation, spec, state::Page};
        use rune::{Env, Key, KeyEvent};

        let mut rt = rune::App::new(spec()).headless_runtime(
            (1220.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state.page = Page::History;
        rt.state.history.items = crate::fixtures::saved_reviews().into();
        rt.state.history.total = 3;
        let id = rt.state.history.items[1].id;
        let settle = |rt: &mut rune::Runtime<crate::state::State>| {
            rt.invalidate();
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
        };
        settle(&mut rt);
        rt.set_tab_visits_controls(true);
        let row = format!("open-{id}");
        for _ in 0..100 {
            if rt
                .elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(row.as_str()))
            {
                break;
            }
            rt.key(KeyEvent {
                key: Key::Tab,
                mods: Default::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(row.as_str())),
            "the row takes the keyboard focus"
        );
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Default::default(),
        });
        rt.frame(0.0);
        let open = |reanalyze| Some(HistoryOperation::Open { id, reanalyze });
        assert_eq!(rt.state.history.operation, open(false));

        let (x, y) = rt.find(&row).expect("row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        let (x, y) = rt.find("history-menu-reanalyze").expect("menu item");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(rt.state.history.operation, open(true));
        assert!(rt.state.history.menu.is_none());
        assert!(rt.find("history-menu-reanalyze").is_none());
    }

    #[test]
    fn narrow_windows_move_details_to_a_second_line() {
        use super::Columns;
        for (width, accuracy, date) in [
            (900.0, true, true),
            (700.0, true, false),
            (480.0, false, false),
        ] {
            let columns = Columns::fit(width);
            assert_eq!((columns.accuracy, columns.date), (accuracy, date));
            assert_eq!(
                columns.row_height() > crate::components::ui::ROW_HEIGHT,
                !date
            );
        }
    }

    #[test]
    fn stored_dates_read_in_local_order() {
        use super::display_date;
        assert_eq!(display_date("2026-11-10 14:32:08"), "10/11/2026 14:32 UTC");
        assert_eq!(display_date("2026-11-10T14:32:08Z"), "10/11/2026 14:32 UTC");
        assert_eq!(display_date("2026-11-10"), "10/11/2026");
        assert_eq!(display_date("sem data"), "sem data");
    }

    #[test]
    fn empty_messages_wait_for_an_answer_and_do_not_mask_errors() {
        assert!(show_empty_library(Some(false), false, true, false));
        assert!(!show_empty_library(None, false, true, false));
        assert!(!show_empty_library(Some(false), false, true, true));
        assert!(!show_empty_library(Some(false), true, true, false));
        assert!(!show_empty_library(Some(true), false, true, false));
        assert!(show_empty_search(Some(true), true, false));
        assert!(!show_empty_search(Some(true), true, true));
        assert!(!show_empty_search(Some(true), false, false));
        assert!(!show_empty_search(None, true, false));
    }
}
