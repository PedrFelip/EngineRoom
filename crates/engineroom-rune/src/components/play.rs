//! Games use the review workspace, move list, player rows, and inspector sizing.
use super::{
    icon_motion::{self, Spot},
    position_preview,
    position_preview::Setup,
    review, ui,
};
use crate::{
    layout::Layout,
    play::{MAX_ELO, MIN_ELO, Match, PlaySetup, Side},
    state::State,
};
use rune::{El, ScrollSpec, col, el, row};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Callout, ControlSize, Dialog, Kit, SegmentedControl,
};
use shakmaty::Position;

/// Quick strength choices for the normal game; the slider stays available for fine tuning.
const LEVELS: [(u32, &str); 4] = [
    (1400, "Fácil"),
    (1900, "Médio"),
    (2500, "Difícil"),
    (3190, "Máximo"),
];

/// A persisted play-aid switch flip for the active setup form.
type Toggle = fn(&mut State);

fn toggle_eval(s: &mut State) {
    s.play.show_eval = !s.play.show_eval;
}
fn toggle_draw_eval(s: &mut State) {
    s.play.draw_show_eval = !s.play.draw_show_eval;
}
fn toggle_feedback(s: &mut State) {
    s.play.show_feedback = !s.play.show_feedback;
}
fn toggle_draw_feedback(s: &mut State) {
    s.play.draw_show_feedback = !s.play.draw_show_feedback;
}

fn level_index(rating: u32) -> usize {
    if rating < 1650 {
        0
    } else if rating < 2200 {
        1
    } else if rating < 2850 {
        2
    } else {
        3
    }
}

fn setup(s: &State, k: &Kit, layout: Layout) -> El {
    if s.play.setup == PlaySetup::SpecialModes {
        return special_modes(k, layout);
    }
    let draw_mode = s.play.setup == PlaySetup::Draw;
    let compact = layout.compact_height();
    let preview_size = position_preview::board_size(layout);
    let width = position_preview::form_width(layout);
    // The shared card pads its content by 16 on each side.
    let slider_width = (width - 32.0).max(180.0);
    let (eval_change, feedback_change): (Toggle, Toggle) = if draw_mode {
        (toggle_draw_eval, toggle_draw_feedback)
    } else {
        (toggle_eval, toggle_feedback)
    };
    // Keep the two setup forms independent.
    let (side, show_eval, show_feedback) = if draw_mode {
        (
            s.play.draw_side,
            s.play.draw_show_eval,
            s.play.draw_show_feedback,
        )
    } else {
        (s.play.side, s.play.show_eval, s.play.show_feedback)
    };
    let rating = ui::sized_slider::<State>(
        "play-rating",
        "Rating do Stockfish",
        (s.play.rating.saturating_sub(MIN_ELO)) as f32 / (MAX_ELO - MIN_ELO) as f32,
        |s| (s.play.rating.saturating_sub(MIN_ELO)) as f32 / (MAX_ELO - MIN_ELO) as f32,
        |s, value| {
            s.play.rating = (MIN_ELO
                + (((MAX_ELO - MIN_ELO) as f32 * value.clamp(0.0, 1.0)) / 10.0).round() as u32 * 10)
                .clamp(MIN_ELO, MAX_ELO)
        },
        slider_width,
        k,
    )
    .range_value(
        f64::from(s.play.rating),
        f64::from(MIN_ELO),
        f64::from(MAX_ELO),
    )
    .range_step(10.0)
    .a11y_value(format!("{} Elo", s.play.rating))
    .on_step(|s: &mut State, steps, _| {
        s.play.rating = (i64::from(s.play.rating) + i64::from(steps) * 10)
            .clamp(i64::from(MIN_ELO), i64::from(MAX_ELO)) as u32;
    });
    let colors = SegmentedControl::new(
        &["Brancas", "Pretas", "Aleatório"],
        Some(match side {
            Side::White => 0,
            Side::Black => 1,
            Side::Random => 2,
        }),
    )
    .label("Sua cor")
    .width(None)
    .on_pick(move |s: &mut State, i, _| {
        let picked = match i {
            0 => Side::White,
            1 => Side::Black,
            _ => Side::Random,
        };
        if draw_mode {
            s.play.draw_side = picked;
        } else {
            s.play.side = picked;
        }
    })
    .build(&ui::segmented_kit(k))
    .key("play-color");
    let level_names = LEVELS.map(|(_, label)| label);
    let levels = SegmentedControl::new(&level_names, Some(level_index(s.play.rating)))
        .label("Nível do adversário")
        .width(None)
        .on_pick(|s: &mut State, i, _| {
            s.play.rating = LEVELS[i.min(LEVELS.len() - 1)].0;
        })
        .build(&ui::segmented_kit(k))
        .key("play-level");
    let preview = preview_size.map(|size| (size, setup_preview(s, side, draw_mode, size, k)));
    let form = ui::group(
                    col()
                        .gap(if compact { 10.0 } else { 16.0 })
                        .children(draw_mode.then(|| {
                            col().gap(8.0)
                                .child(ui::label("Objetivo do adversário", 13.0, k.c.text_base).wrap().w_full())
                                .child(ui::label("Regras normais de xadrez. O adversário avalia os lances legais e busca a avaliação mais próxima de 0,00, mesmo abrindo mão de vantagem. Isso não garante empate.", 13.0, k.c.text_muted).wrap().w_full())
                                .child(ui::rule(k))
                        }))
                .children((!draw_mode).then(|| {
                    col()
                        .gap(12.0)
                        .child(ui::label(
                            if compact {
                                "Força do adversário · estimativa do Stockfish"
                            } else {
                                "Força do adversário"
                            },
                            12.0,
                            k.c.text_muted,
                        ))
                        .child(
                            ui::heading(&format!("{} Elo", s.play.rating), k)
                                .key("play-rating-label"),
                        )
                        .child(levels)
                        .child(rating)
                        .children((!compact).then(|| {
                            ui::label(
                                format!("{MIN_ELO}–{MAX_ELO} Elo · estimativa do Stockfish"),
                                12.0,
                                k.c.text_muted,
                            )
                            .wrap()
                            .w_full()
                        }))
                }))
                .child(
                    col()
                        .gap(10.0)
                        .child(ui::label("Sua cor", 12.0, k.c.text_muted))
                        .child(colors),
                )
                .child(
                    col()
                        .gap(if compact { 8.0 } else { 12.0 })
                        .child(ui::label("Ajudas durante a partida", 12.0, k.c.text_muted))
                        .child(
                            row()
                                .w_full()
                                .min_h(28.0)
                                .center_y()
                                .child(
                                    ui::label("Barra de avaliação", 13.0, k.c.text_base).grow(1.0),
                                )
                                .child(ui::switch::<State>(
                                    "play-show-eval",
                                    "Barra de avaliação",
                                    show_eval,
                                    eval_change,
                                    k,
                                )),
                        )
                        .child(
                            row()
                                .w_full()
                                .min_h(28.0)
                                .center_y()
                                .child(
                                    ui::label("Feedback dos lances", 13.0, k.c.text_base).grow(1.0),
                                )
                                .child(ui::switch::<State>(
                                    "play-show-feedback",
                                    "Feedback dos lances",
                                    show_feedback,
                                    feedback_change,
                                    k,
                                )),
                        )
                        .child(
                            ui::label(
                                "Ajudas fixas até o fim. Revisão disponível ao terminar.",
                                12.0,
                                k.c.text_muted,
                            )
                            .wrap()
                            .w_full(),
                        ),
                ),
                    k,
                )
                .key("play-setup-card");
    let (title, other) = if draw_mode {
        (
            "Busca pelo empate",
            ui::action(
                "play-special-back",
                ui::escape_button("Voltar aos modos especiais")
                    .variant(rune_kit::ButtonVariant::Ghost)
                    .control_size(ControlSize::Large),
                k,
            ),
        )
    } else {
        (
            "Nova partida",
            ui::ghost_button(
                "play-special-modes",
                "Modos especiais",
                ControlSize::Large,
                k,
            ),
        )
    };
    let other = other.on_press(|s: &mut State| {
        s.icon_hover.page_changed();
        s.play.setup = PlaySetup::SpecialModes;
    });
    let start = engineroom_ui::button_trailing_icon(
        "play-start",
        "Iniciar partida",
        ButtonVariant::Submit,
        k,
        engineroom_ui::icons::engine::LAUNCH,
        s.icon_hover
            .playback(Spot::StartGame, !s.preferences.reduced_motion),
    );
    let action =
        icon_motion::bind(start, Spot::StartGame).on_press(|s: &mut State, tx: &mut rune::Tx| {
            s.start_play();
            if let Some(key) = s.play.active {
                tx.scroll_into_view(format!("play-session-{key}"));
            }
        });
    ui::screen(
        ui::bar(title, Some(other), k),
        Setup {
            key: "play-setup-page",
            form,
            preview,
            action,
            tail: None,
        }
        .build(layout),
    )
}
/// The starting position as the player will see it from the chosen side.
fn setup_preview(s: &State, side: Side, draw_mode: bool, size: f32, k: &Kit) -> El {
    let mut game = crate::game::Game::empty();
    let opponent = if draw_mode {
        "Stockfish".to_owned()
    } else {
        format!("Stockfish {}", s.play.rating)
    };
    let black = side == Side::Black;
    let caption = match side {
        Side::White => "Você joga de brancas e faz o primeiro lance.",
        Side::Black => "Você joga de pretas. O Stockfish faz o primeiro lance.",
        Side::Random => "Sua cor será sorteada ao iniciar a partida.",
    };
    (game.white, game.black) = if black {
        (opponent, "Você".to_owned())
    } else {
        ("Você".to_owned(), opponent)
    };
    position_preview::game(&game, black, size, caption, k)
}
fn special_modes(k: &Kit, layout: Layout) -> El {
    let back = ui::action(
        "play-normal-back",
        ui::escape_button("Voltar à partida normal")
            .variant(rune_kit::ButtonVariant::Ghost)
            .control_size(ControlSize::Large),
        k,
    )
    .on_press(|s: &mut State| s.play.setup = PlaySetup::Normal);
    ui::screen(ui::bar("Modos especiais", Some(back), k), ui::page(
        "special-modes-page",
        col()
            .w_full()
            .gap(ui::PAGE_GAP)
            .child(
                ui::group(
                    col()
                        .gap(10.0)
                        .child(ui::label("Busca pelo empate", 16.0, k.c.text_base))
                        .child(
                            ui::label(
                                "Tente vencer um adversário que busca manter a posição equilibrada",
                                13.0,
                                k.c.text_muted,
                            )
                            .wrap()
                            .w_full(),
                        )
                        .child(
                            ui::label(
                                "Regras normais · objetivo de equilíbrio",
                                12.0,
                                k.c.text_muted,
                            )
                            .wrap()
                            .w_full(),
                        ),
                    k,
                )
                .key("play-special-card"),
            )
            .child(ui::page_actions(
                None,
                ui::primary_button("play-draw-preview", "Configurar modo", k).on_press(
                    |s: &mut State| {
                        s.play.setup = PlaySetup::Draw;
                        s.play.draw_side = Side::White;
                        s.play.draw_show_eval = false;
                        s.play.draw_show_feedback = false;
                    },
                ),
            )),
        layout.padding(),
        ui::COLUMN,
    ))
}
fn status(s: &State) -> String {
    let Some(game) = s.play.game() else {
        return String::new();
    };
    if let Some(result) = game.result {
        format!("{} · {result}", game.reason.unwrap_or("Partida encerrada"))
    } else if s.play.thinking() {
        "Stockfish está pensando…".into()
    } else if game.human_turn() {
        if game.position().is_check() {
            "Sua vez · xeque".into()
        } else {
            "Sua vez".into()
        }
    } else {
        "Vez do Stockfish".into()
    }
}
fn turn_dot(s: &State, k: &Kit) -> El {
    let color = match s.play.game() {
        Some(game) if game.result.is_some() => k.c.text_faint,
        Some(_) if s.play.thinking() => k.c.bg_accent,
        Some(game) if game.human_turn() => k.c.success.fg,
        _ => k.c.text_faint,
    };
    el().key("play-turn-dot")
        .size(8.0, 8.0)
        .radius(4.0)
        .fill(color)
        .a11y_hidden()
}

fn outcome(game: &Match) -> &'static str {
    match game.result {
        Some("1/2-1/2") => "Empate",
        Some("1-0") if game.human.is_white() => "Vitória",
        Some("0-1") if !game.human.is_white() => "Vitória",
        Some(_) | None => "Derrota",
    }
}

/// Asks before a match ends by resignation. It opens on the answer that keeps
/// the match, so neither Enter nor Escape can end it by accident.
fn resign_dialog(s: &State, k: &Kit, layers: &mut Vec<El>) {
    let answers = row()
        .flex_wrap()
        .justify_end()
        .w_full()
        .gap(8.0)
        .child(
            ui::action(
                "play-resign-cancel",
                ui::escape_button("Continuar jogando").control_size(ControlSize::ExtraLarge),
                k,
            )
            .autofocus()
            .press_on_return()
            .on_press(State::cancel_resign),
        )
        .child(
            ui::danger_button("play-resign-confirm", "Desistir", k)
                .press_on_return()
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.resign_play();
                    // The button that opened the dialog leaves with the match.
                    let reviewable = s.play.game().is_some_and(|game| !game.moves.is_empty());
                    tx.focus(
                        if reviewable {
                            "play-analyze"
                        } else {
                            "play-new"
                        },
                        false,
                    );
                }),
        );
    Dialog::new("play-resign-dialog", "Desistir da partida?")
        .description("A partida termina agora e conta como derrota.")
        .open(s.resign_pending())
        .width(420.0)
        .fit()
        .body_padded(true)
        .close_label("Fechar")
        .on_close(State::cancel_resign)
        .child(answers)
        .build(k, layers);
}

/// The match's actions: stacked in the panel, side by side under the board.
fn actions(s: &State, k: &Kit, docked: bool) -> El {
    let mut actions = if docked {
        col().gap(8.0).w_full()
    } else {
        row().gap(8.0).w_full().flex_wrap().justify_center()
    };
    if let Some(game) = s.play.game() {
        if let Some(error) = s.play.error()
            && game.result.is_none()
        {
            actions = actions.child(
                Callout::danger()
                    .description(error.as_str())
                    .action(
                        ui::action("play-retry", Button::new("Tentar novamente"), k)
                            .on_press(|s: &mut State| s.retry_play()),
                    )
                    .role("alert")
                    .build(k)
                    .w_full(),
            );
        }
        if game.aid_error.is_some() && (game.show_eval || game.show_feedback) {
            actions = actions.child(
                Callout::warning()
                    .description("As ajudas estão indisponíveis.")
                    .action(
                        ui::action(
                            "play-retry-aids",
                            Button::new("Tentar novamente as ajudas"),
                            k,
                        )
                        .on_press(|s: &mut State| s.retry_play_aids()),
                    )
                    .role("status")
                    .build(k)
                    .w_full(),
            );
        }
        if game.result.is_some() {
            if !game.moves.is_empty() {
                actions = actions.child(
                    ui::action(
                        "play-analyze",
                        Button::new("Revisar partida").variant(ButtonVariant::Submit),
                        k,
                    )
                    .on_press(|s: &mut State| s.analyze_play()),
                );
            }
            actions = actions.child(
                ui::action("play-new", Button::new("Nova partida"), k)
                    .on_press(|s: &mut State| s.open_play_setup()),
            );
        } else {
            if s.play.cursor() < game.moves.len() {
                actions = actions.child(
                    ui::action(
                        "play-current",
                        ui::escape_button("Voltar à posição atual"),
                        k,
                    )
                    .on_press(|s: &mut State| s.last()),
                );
            }
            actions = actions.child(
                ui::action("play-resign", Button::new("Desistir"), k).on_press(State::ask_resign),
            );
        }
    }
    actions
}
pub(super) fn inspector(s: &State, k: &Kit, docked: bool) -> El {
    review::inspector_surface("review-inspector", "Lances da partida", "focus-board")
        .child(
            row()
                .key("play-status-row")
                .gap(8.0)
                .center_y()
                .min_h(36.0)
                .child(turn_dot(s, k))
                .child(
                    ui::label(status(s), 13.0, k.c.text_muted)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0)
                        .key("play-status"),
                )
                .children(docked.then(|| review::panel_toggle(s, k))),
        )
        .children(s.play.game().and_then(|game| {
            game.result.map(|result| {
                let mut banner = match outcome(game) {
                    "Vitória" => Callout::success(),
                    "Empate" => Callout::warning(),
                    _ => Callout::danger(),
                }
                .title(format!("{} · {result}", outcome(game)));
                if let Some(reason) = game.reason {
                    banner = banner.description(reason);
                }
                banner.build(k).key("play-result-banner").w_full()
            })
        }))
        .children(
            (s.play
                .game()
                .is_some_and(|game| game.result.is_none() && s.play.cursor() < game.moves.len()))
            .then(|| {
                Callout::neutral()
                    .description("Consultando um lance anterior.")
                    .action(
                        ui::action(
                            "play-return-live",
                            ui::escape_button("Voltar ao lance atual"),
                            k,
                        )
                        .on_press(|s: &mut State| s.last()),
                    )
                    .build(k)
                    .key("play-history-banner")
                    .w_full()
            }),
        )
        .children(s.play.game().and_then(|g| g.rating_notice()).map(|notice| {
            ui::label(notice, 12.0, k.c.text_muted)
                .wrap()
                .w_full()
                .key("play-rating-notice")
        }))
        .children(s.play.game().filter(|g| g.show_feedback).map(|g| {
            if let Some(class) = g.training_classification(s.play.cursor()) {
                row()
                    .gap(8.0)
                    .center_y()
                    .key("play-move-feedback")
                    .child(super::review_feedback::badge(class))
                    .child(
                        ui::label(
                            format!(
                                "{} · {}",
                                g.game
                                    .moves
                                    .get(s.play.cursor().saturating_sub(1))
                                    .map_or("—", String::as_str),
                                class.label()
                            ),
                            13.0,
                            k.c.text_base,
                        )
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                    )
                    .child(
                        Badge::new("Preliminar")
                            .variant(BadgeVariant::Subtle)
                            .build(k)
                            .radius(ui::RADIUS_DETAIL)
                            .key("play-feedback-preliminary"),
                    )
            } else {
                ui::label(
                    if g.aid_error.is_some() {
                        "Feedback indisponível."
                    } else if s.play.cursor() == 0 {
                        "Jogue um lance para ver o feedback."
                    } else {
                        "Analisando o lance…"
                    },
                    12.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full()
            }
        }))
        .child(ui::rule(k))
        .child(
            col()
                .key("review-panel-scroll")
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: true })
                .child(if s.displayed_game().moves.is_empty() {
                    ui::label(
                        "Os lances da partida aparecerão aqui.",
                        13.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full()
                } else {
                    review::move_list(s, k)
                }),
        )
        .children(docked.then(|| review::foot(s, k)))
        .child(actions(s, k, true))
}
pub fn view(
    s: &State,
    k: &Kit,
    layout: Layout,
    layers: &mut Vec<El>,
    frame: &crate::state::FrameAnalysis<'_>,
) -> El {
    if s.play.game().is_none() {
        return setup(s, k, layout);
    }
    review::promotion_dialog(s, k, layers);
    resign_dialog(s, k, layers);
    let compact = layout.stacked_review();
    let open = s.review_sidebar.is_open();
    let docked = open && !compact;
    // The panel says it when it is beside the board.
    let detail = if docked { String::new() } else { status(s) };
    let bar = row()
        .key("play-actions")
        .gap(4.0)
        .center_y()
        .child(review::flip_button(s, k))
        .child(
            ui::ghost_button("play-add", "Nova partida", ControlSize::Large, k)
                .on_press(|s: &mut State| s.open_play_setup()),
        )
        .children((!docked).then(|| review::panel_toggle(s, k)));
    let header = ui::bar_with(
        review::players_title(s, ui::label(detail, 12.0, k.c.text_muted), None, k),
        Some(bar),
    );
    let size = layout.play_board_size(docked, compact);
    let board = col()
        .key("board-scroll")
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(review::workspace(
            s,
            k,
            size,
            layout.compact_height(),
            !docked,
            frame,
        ));
    let board = if !docked {
        col()
            .grow(1.0)
            .min_h(0.0)
            .child(board)
            .child(actions(s, k, false).padding(8.0))
    } else {
        board
    };
    let page = col()
        .key("play-page")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(header)
        .children((compact && s.review_sidebar.is_open()).then(|| {
            row().key("play-toolbar").px(12.0).child(
                SegmentedControl::new(
                    &["Tabuleiro", "Lances"],
                    Some(usize::from(s.compact_panel())),
                )
                .label("Painéis da partida")
                .width(None)
                .on_pick(|s: &mut State, i, _| s.set_compact_panel(i == 1))
                .build(&ui::segmented_kit(k))
                .key("play-panels")
                .grow(1.0)
                .min_w(0.0),
            )
        }))
        .child(
            if compact && s.compact_panel() && s.review_sidebar.is_open() {
                inspector(s, k, false).grow(1.0).min_h(0.0)
            } else {
                board
            },
        );
    // The caller keys this wrapper `page-body`; keeping `play-page` on the
    // child preserves the page's own identity next to the other page roots.
    col().grow(1.0).min_h(0.0).w_full().child(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Runtime};

    fn runtime(size: (f32, f32)) -> Runtime<State> {
        let mut rt = crate::app().headless_runtime(
            size,
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = crate::fixtures::play_scene(1);
        rt.invalidate();
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Default::default(),
        });
        settle(rt);
    }

    fn result(rt: &Runtime<State>) -> Option<&'static str> {
        rt.state.play.game().expect("match").result
    }

    fn focused(rt: &Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    #[test]
    fn resigning_asks_first_and_escape_keeps_the_match_and_the_place_in_it() {
        for size in [(720.0, 560.0), (1440.0, 1080.0)] {
            // At the live position, then while reading an earlier move.
            for cursor in [8, 5] {
                let mut rt = runtime(size);
                rt.state.play_go_to(cursor);
                rt.invalidate();
                settle(&mut rt);
                tap(&mut rt, "play-resign");
                assert!(rt.state.resign_pending());
                assert!(rt.presented("play-resign-confirm").is_some());
                assert_eq!(result(&rt), None, "one click never ends the match");
                assert_eq!(focused(&rt).as_deref(), Some("play-resign-cancel"));
                // The board's shortcuts wait for the answer.
                press(&mut rt, Key::Left);
                press(&mut rt, Key::Text("f".into()));
                assert_eq!(rt.state.play.cursor(), cursor);
                assert!(!rt.state.flipped());
                press(&mut rt, Key::Escape);
                assert!(!rt.state.resign_pending());
                assert!(rt.presented("play-resign-confirm").is_none());
                assert_eq!(result(&rt), None);
                assert_eq!(rt.state.play.cursor(), cursor, "only the dialog closed");
                assert_eq!(focused(&rt).as_deref(), Some("play-resign"));
                // Enter answers with the focused, harmless button.
                tap(&mut rt, "play-resign");
                press(&mut rt, Key::Enter);
                assert!(!rt.state.resign_pending());
                assert_eq!(result(&rt), None);
                tap(&mut rt, "play-resign");
                tap(&mut rt, "play-resign-confirm");
                assert_eq!(result(&rt), Some("0-1"));
                assert!(rt.presented("play-resign-confirm").is_none());
                assert_eq!(focused(&rt).as_deref(), Some("play-analyze"));
            }
        }
    }

    #[test]
    fn a_pending_resignation_belongs_to_the_visible_match() {
        let mut state = crate::fixtures::play_scene(2);
        let key = state.play.active.expect("match");
        let other = state.play.sessions[0].key;
        assert_ne!(key, other);
        state.ask_resign();
        assert!(state.resign_pending());
        state.activate_play(other);
        assert!(!state.resign_pending());
        state.activate_play(key);
        assert!(
            !state.resign_pending(),
            "leaving the match drops the question"
        );
        state.ask_resign();
        state.play.game_mut().expect("match").resign();
        assert!(!state.resign_pending(), "a finished match asks nothing");
        state.cancel_resign();
        state.ask_resign();
        assert_eq!(state.play.confirm_resign, None);
    }
}
