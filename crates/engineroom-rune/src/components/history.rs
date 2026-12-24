//! Saved reviews.
#[path = "history_search.rs"]
mod history_search;

use super::ui;
use crate::{
    features::history::HistoryProjection,
    layout::Layout,
    state::{Page, State},
};
use engineroom_backend::db::games::GameSummary;
use rune::{El, GrowthSpec, col, el, row};
use std::rc::Rc;

/// Estimated height of an unvisited entry; measured rows keep their own.
const ENTRY_HEIGHT: f32 = 100.0;
use rune_kit::{
    Badge, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, TextInput,
};

pub fn view(s: &State, k: &Kit, layout: Layout) -> El {
    let empty_library = show_empty_history(
        s.bridge.is_some(),
        s.history.items.is_empty(),
        s.history.loading,
        s.history.error.is_some(),
    );
    let mut content = col()
        .gap(ui::PAGE_GAP)
        .child(ui::page_header("Histórico", Some(if empty_library {
                "Revisões salvas, da mais recente para a mais antiga."
            } else {
                "Revisões salvas, da mais recente para a mais antiga. A busca filtra apenas as partidas carregadas."
            }), None, k));
    if !empty_library {
        content = content.child(
            TextInput::new(&s.history.filter)
                .label("Buscar jogador nas partidas carregadas")
                .placeholder("Nome de jogador")
                .height(36.0)
                .width(None)
                .on_edit(|s: &mut State| &mut s.history.filter)
                .build(&ui::field_kit(k))
                .key("history-search"),
        );
    }
    let HistoryProjection {
        rows: filtered,
        version,
    } = s.history.filtered(|query, games| {
        let mut search = history_search::HistorySearch::new(query);
        games
            .iter()
            .enumerate()
            .filter(|(_, game)| search.matches(&game.white, &game.black))
            .map(|(index, _)| index)
            .collect()
    });
    if let Some(game) = s
        .history
        .confirm_delete
        .and_then(|id| s.history.items.iter().find(|game| game.id == id))
    {
        let id = game.id;
        let mut confirmation = col()
            .key(format!("history-confirm-{id}"))
            .focus_return(format!("delete-{id}"))
            .role("alertdialog")
            .gap(10.0)
            .child(ui::label(
                "Excluir esta revisão salva?",
                16.0,
                k.c.text_base,
            ))
            .child(
                ui::label(
                    format!("{} × {}", game.white, game.black),
                    14.0,
                    k.c.text_base,
                )
                .wrap(),
            )
            .child(ui::label("Ela será removida do histórico.", 12.0, k.c.text_muted).wrap());
        if let Some(error) = &s.history.delete_error {
            confirmation =
                confirmation.child(ui::label(error, 12.0, k.c.danger.fg).role("alert").wrap());
        }
        confirmation = confirmation.child(
            row()
                .flex_wrap()
                .gap(8.0)
                .child(
                    Button::new("Cancelar")
                        .control_size(ControlSize::ExtraLarge)
                        .build(k)
                        .key("history-delete-cancel")
                        .autofocus()
                        .disabled(s.history.delete_pending)
                        .on_press(cancel_delete),
                )
                .child(
                    ui::danger_button(
                        "history-delete-confirm",
                        if s.history.delete_pending {
                            "Excluindo…"
                        } else {
                            "Excluir revisão"
                        },
                        k,
                    )
                    .disabled(s.history.delete_pending)
                    .on_press(State::confirm_history_delete),
                ),
        );
        content = content.child(ui::group(confirmation, k).max_w(520.0));
    }
    if s.history.loading {
        content = content.child(ui::label(
            "Carregando revisões salvas…",
            12.0,
            k.c.text_muted,
        ));
    }
    if let Some(error) = &s.history.error {
        content = content.child(
            ui::error_callout(&format!("{}: {error}", s.history.error_context()), k).w_full(),
        );
    }
    if empty_library {
        content = content.child(ui::empty_state(
            "Nenhuma revisão salva",
            Some("Importe uma partida para começar sua primeira revisão."),
            Some(
                ui::primary_button("history-empty-import", "Importar partida", k)
                    .on_press(|s: &mut State| s.navigate(Page::Home)),
            ),
            Some(&super::icons::HISTORY),
            k,
        ));
    }
    if show_empty_search(
        &s.history.filter.text,
        s.history.items.is_empty(),
        filtered.is_empty(),
        s.history.loading,
        s.history.error.is_some(),
    ) {
        let message = if s.history.cursor.is_some() {
            "Nenhuma partida carregada corresponde à busca. Carregue mais para continuar buscando."
        } else {
            "Nenhuma partida corresponde à busca."
        };
        content = content.child(ui::empty_state(
            "Nenhum resultado para a busca",
            Some(message),
            None,
            Some(&super::icons::HISTORY),
            k,
        ));
    }
    if s.history.error.is_some() && !s.history.loading {
        content = content.child(
            ui::button("history-retry", "Tentar novamente", k).on_press(State::retry_history),
        );
    }
    if s.history.total > 0 {
        content = content.child(
            ui::label(
                count_label(
                    &s.history.filter.text,
                    filtered.len(),
                    s.history.items.len(),
                    s.history.total,
                ),
                12.0,
                k.c.text_muted,
            )
            .key("history-count"),
        );
    }
    if !filtered.is_empty() {
        // Only the rows near the viewport are built and laid out: a loaded
        // history grows by pages of 100, and every entry is ~28 elements.
        let kit = Rc::new(k.clone());
        let keys = filtered.clone();
        content = content.child(
            ui::list(k).child(
                col()
                    .key("history-list")
                    .w_full()
                    .gap(2.0)
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        filtered.len(),
                        ENTRY_HEIGHT,
                        move |s: &State, i| {
                            keys.get(i)
                                .and_then(|&index| s.history.items.get(index))
                                .map_or_else(
                                    || format!("history-entry-stale-{i}"),
                                    |game| format!("history-entry-{}", game.id),
                                )
                                .into()
                        },
                        move |s: &State, i| {
                            filtered
                                .get(i)
                                .and_then(|&index| s.history.items.get(index))
                                .map_or_else(el, |game| entry(s, game, &kit))
                        },
                    )
                    // Row keys are read again only when the matching games change.
                    .virtual_rows_version(version)
                    .virtual_overscan(ui::LIST_OVERSCAN.0, ui::LIST_OVERSCAN.1),
            ),
        );
    }
    if s.history.cursor.is_some() {
        content = content.child(
            ui::button("history-more", "Carregar mais", k)
                .disabled(s.history.loading)
                .on_press(State::next_history),
        );
    }
    ui::page("history-page", content, layout.padding(), ui::PAGE_WIDTH)
}

/// One saved review. Built only while its row is in the virtual window.
fn entry(s: &State, game: &GameSummary, k: &Kit) -> El {
    let id = game.id;
    let analysis = match game.analysis_kind.as_str() {
        "auto-fast" => "Automático · Rápido".to_string(),
        "auto-deep" => "Automático · Profundo".to_string(),
        _ if game.mode == engineroom_backend::db::mode::Mode::Time => {
            format!("Tempo · {:.1} s/lance", game.depth as f64 / 1000.0)
        }
        _ => format!("Profundidade · {}", game.depth),
    };
    let summary = col()
        .grow(1.0)
        .min_w(240.0)
        .gap(6.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(10.0)
                .child(
                    ui::label(
                        format!("{} × {}", game.white, game.black),
                        16.0,
                        k.c.text_base,
                    )
                    .truncate()
                    .min_w(0.0),
                )
                .child(
                    Badge::new(&game.result)
                        .mono()
                        .build(k)
                        .radius(ui::RADIUS_DETAIL),
                ),
        )
        .child(
            ui::label(
                format!(
                    "{} · {} meios-lances",
                    display_date(&game.created_at),
                    game.plies
                ),
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full(),
        )
        .child(
            ui::label(
                format!("{analysis} · {} linhas", game.multipv),
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full(),
        );
    let accuracies = col()
        .role("group")
        .label("Acurácia")
        .w(132.0)
        .gap(6.0)
        .child(accuracy("Brancas", game.accuracy_white, true, k))
        .child(accuracy("Pretas", game.accuracy_black, false, k));
    let actions = row()
        .gap(4.0)
        .center_y()
        .child(
            Button::new("Abrir")
                .control_size(ControlSize::ExtraLarge)
                .build(k)
                .key(format!("open-{id}"))
                .label("Abrir revisão")
                .on_press(move |s: &mut State| s.history_open(id, false)),
        )
        .child(
            Button::new("Reanalisar")
                .control_size(ControlSize::ExtraLarge)
                .variant(ButtonVariant::Ghost)
                .build(k)
                .key(format!("reanalyze-{id}"))
                .on_press(move |s: &mut State| s.history_open(id, true)),
        )
        .child(
            ui::icon_feedback(
                IconButton::new(&super::icons::TRASH)
                    .variant(IconButtonVariant::GhostMuted)
                    .control_size(ControlSize::ExtraLarge)
                    .label("Excluir")
                    .help("Excluir revisão")
                    .disabled(s.history.delete_pending)
                    .build(k),
                k,
            )
            .key(format!("delete-{id}"))
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                s.request_history_delete(id);
                tx.scroll_into_view("history-delete-confirm");
            }),
        );
    ui::list_row(
        row()
            .padding(12.0)
            .flex_wrap()
            .center_y()
            .gap(16.0)
            .child(summary)
            .child(accuracies)
            .child(actions),
        false,
        k,
    )
}

/// `2026-11-10 14:32:08` (UTC, as stored) as `10/11/2026 14:32 UTC`.
/// Anything else is shown as it came.
pub(super) fn display_date(stored: &str) -> String {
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

/// Cancels the pending delete confirmation and returns focus to its entry's
/// delete button. The virtual list may have released the entry while the page
/// showed the confirmation, so it is scrolled back and focused once it mounts
/// again. Nothing moves while a deletion is in flight (cancel is refused).
pub(crate) fn cancel_delete(s: &mut State, tx: &mut rune::Tx) {
    let target = s.history.confirm_delete;
    s.cancel_history_delete();
    if let Some(id) = target.filter(|_| s.history.confirm_delete.is_none()) {
        tx.scroll_into_view(format!("history-entry-{id}"));
        tx.focus_when_shown(format!("delete-{id}"), true);
    }
}

fn accuracy(label: &str, value: f64, white: bool, k: &Kit) -> El {
    row()
        .center_y()
        .gap(6.0)
        .child(
            el().size(12.0, 12.0)
                .radius(6.0)
                .fill(if white { k.c.white } else { k.c.black })
                .border(1.0, k.c.border_strong)
                .a11y_hidden(),
        )
        .child(ui::label(
            format!("{label} {value:.1}%"),
            13.0,
            k.c.text_base,
        ))
}

/// How many reviews are listed, out of what is loaded and saved.
fn count_label(query: &str, matching: usize, loaded: usize, total: i64) -> String {
    let reviews = |one: bool| if one { "revisão" } else { "revisões" };
    if !query.trim().is_empty() {
        format!("{matching} de {loaded} {} na busca", reviews(loaded == 1))
    } else if (loaded as i64) < total {
        format!("{loaded} de {total} revisões carregadas")
    } else {
        format!("{total} {}", reviews(total == 1))
    }
}

fn show_empty_history(connected: bool, empty: bool, loading: bool, error: bool) -> bool {
    connected && empty && !loading && !error
}

fn show_empty_search(
    query: &str,
    history_empty: bool,
    filtered_empty: bool,
    loading: bool,
    error: bool,
) -> bool {
    !query.trim().is_empty() && !history_empty && filtered_empty && !loading && !error
}

#[cfg(test)]
mod tests {
    use super::{show_empty_history, show_empty_search};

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
            if visible(&rt, "delete-300") {
                break;
            }
            rt.wheel(600.0, 500.0, -400.0);
            for _ in 0..4 {
                rt.frame(1.0 / 60.0);
            }
        }
        assert!(
            visible(&rt, "delete-300"),
            "the last entry scrolls into view"
        );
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
        tap(&mut rt, "delete-300");
        assert_eq!(rt.state.history.confirm_delete, Some(300));
        tap(&mut rt, "history-delete-cancel");
        assert_eq!(rt.state.history.confirm_delete, None);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some("delete-300")),
            "focus returns to the entry's delete button"
        );
        assert!(visible(&rt, "delete-300"), "the focused entry is on screen");
        tap(&mut rt, "delete-300");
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
                .any(|e| e.focused && e.key.as_deref() == Some("delete-300")),
            "escape also returns focus to the entry"
        );
        assert!(visible(&rt, "delete-300"));
        // Filtering keeps the window over the matching entries only.
        rt.state.history.filter.replace_text("branco 150");
        rt.invalidate();
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("open-150").is_some(), "the only match is built");
        assert_eq!(built(&rt), 1);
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
        rt.state.history.filter.replace_text("branco");
        assert_eq!(shown(&mut rt), [3, 2, 1]);
        rt.state.history.items[1].white = "Outro".into();
        assert_eq!(shown(&mut rt), [3, 1]);
        // One match replaced by another at the same position in the list.
        rt.state.history.filter.replace_text("branco 3");
        assert_eq!(shown(&mut rt), [3]);
        rt.state.history.filter.replace_text("outro");
        assert_eq!(shown(&mut rt), [2]);
        rt.state.history.filter.replace_text("");
        rt.state.history.apply_deleted(3, Ok(()));
        assert_eq!(shown(&mut rt), [2, 1]);
    }

    #[test]
    fn count_describes_search_and_partial_pages() {
        use super::count_label;
        assert_eq!(count_label("", 1, 1, 1), "1 revisão");
        assert_eq!(
            count_label(" ", 100, 100, 400),
            "100 de 400 revisões carregadas"
        );
        assert_eq!(
            count_label("ana", 2, 100, 400),
            "2 de 100 revisões na busca"
        );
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
    fn empty_messages_do_not_mask_loading_or_errors() {
        assert!(show_empty_history(true, true, false, false));
        assert!(!show_empty_history(true, true, false, true));
        assert!(!show_empty_history(true, true, true, false));
        assert!(!show_empty_search("ana", true, true, false, false));
        assert!(!show_empty_search("ana", false, true, false, true));
        assert!(show_empty_search("ana", false, true, false, false));
    }
}
