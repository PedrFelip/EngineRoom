//! Games use the review workspace, move list, player rows, and inspector sizing.
use super::{review, ui};
use crate::{
    layout::Layout,
    play::{MAX_ELO, MIN_ELO, Match, PlaySetup, Side},
    state::State,
};
use rune::{El, ScrollSpec, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl, Switch};
use shakmaty::Position;

/// Quick strength choices for the normal game; the slider stays available for fine tuning.
const LEVELS: [(u32, &str); 4] = [
    (1400, "Fácil"),
    (1900, "Médio"),
    (2500, "Difícil"),
    (3190, "Máximo"),
];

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
    // Medium-height windows still need the whole form above the fold.
    let dense = compact || layout.height < 820.0;
    let padding = if compact {
        16.0
    } else if dense {
        20.0
    } else {
        32.0
    };
    let width = (layout.width - layout.padding() * 2.0).min(520.0);
    let slider_width = (width - padding * 2.0).max(180.0);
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
    .build(k)
    .key("play-color");
    let level_names = LEVELS.map(|(_, label)| label);
    let levels = SegmentedControl::new(&level_names, Some(level_index(s.play.rating)))
        .label("Nível do adversário")
        .width(None)
        .on_pick(|s: &mut State, i, _| {
            s.play.rating = LEVELS[i.min(LEVELS.len() - 1)].0;
        })
        .build(k)
        .key("play-level");
    col()
        .key("play-setup-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .px(layout.padding())
        .py(if compact { 12.0 } else if dense { 20.0 } else { 48.0 })
        .items_center()
        .child(
            col()
                .key("play-setup-card")
                .w_full()
                .max_w(520.0)
                .gap(if compact { 10.0 } else if dense { 14.0 } else { 26.0 })
                .padding(padding)
                .radius(k.radius.lg)
                .border(1.0, k.c.border_base)
                .fill(k.c.bg_deep)
                .child(
                    col()
                        .gap(8.0)
                        .child(ui::label(if draw_mode { "Busca pelo empate" } else { "Nova partida" }, 26.0, k.c.text_base))
                        .child(
                            ui::label(
                                if draw_mode { "Tente vencer um adversário que busca manter a posição equilibrada." } else { "Uma partida sem relógio, no seu ritmo." },
                                14.0,
                                k.c.text_muted,
                            )
                            .wrap()
                            .w_full(),
                        ),
                )
                .child(if draw_mode {
                    col().gap(8.0)
                        .child(ui::label("Objetivo do adversário", 13.0, k.c.text_base).wrap().w_full())
                        .child(ui::label("Regras normais de xadrez. O adversário avalia os lances legais e busca a avaliação mais próxima de 0,00, mesmo abrindo mão de vantagem. Isso não garante empate.", 13.0, k.c.text_muted).wrap().w_full())
                } else {
                    Button::new("Modos especiais").build(k).key("play-special-modes")
                        .on_press(|s: &mut State| s.play.setup = PlaySetup::SpecialModes)
                })
                .child(ui::rule(k))
                .children((!draw_mode).then(|| {
                    col()
                        .gap(if dense { 8.0 } else { 12.0 })
                        .child(ui::label(
                            if dense {
                                "Força do adversário · estimativa do Stockfish"
                            } else {
                                "Força do adversário"
                            },
                            12.0,
                            k.c.text_muted,
                        ))
                        .child(
                            ui::label(format!("{} Elo", s.play.rating), 24.0, k.c.text_base)
                                .key("play-rating-label"),
                        )
                        .child(levels)
                        .child(rating)
                        .children((!dense).then(|| {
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
                        .gap(12.0)
                        .child(ui::label("Ajudas durante a partida", 12.0, k.c.text_muted))
                        .child(
                            row()
                                .w_full()
                                .min_h(28.0)
                                .center_y()
                                .child(
                                    ui::label("Barra de avaliação", 13.0, k.c.text_base).grow(1.0),
                                )
                                .child(
                                    Switch::new(show_eval)
                                        .label("Barra de avaliação")
                                        .hide_label()
                                        .on_toggle(move |s: &mut State| {
                                            if draw_mode {
                                                s.play.draw_show_eval =
                                                    !s.play.draw_show_eval;
                                            } else {
                                                s.play.show_eval = !s.play.show_eval;
                                            }
                                        })
                                        .build(k)
                                        .key("play-show-eval"),
                                ),
                        )
                        .child(
                            row()
                                .w_full()
                                .min_h(28.0)
                                .center_y()
                                .child(
                                    ui::label("Feedback dos lances", 13.0, k.c.text_base).grow(1.0),
                                )
                                .child(
                                    Switch::new(show_feedback)
                                        .label("Feedback dos lances")
                                        .hide_label()
                                        .on_toggle(move |s: &mut State| {
                                            if draw_mode {
                                                s.play.draw_show_feedback =
                                                    !s.play.draw_show_feedback;
                                            } else {
                                                s.play.show_feedback = !s.play.show_feedback;
                                            }
                                        })
                                        .build(k)
                                        .key("play-show-feedback"),
                                ),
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
                )
                .children(draw_mode.then(|| Button::new("Voltar aos modos especiais").build(k).key("play-special-back").on_press(|s: &mut State| s.play.setup = PlaySetup::SpecialModes)))
                .child(
                    Button::new("Iniciar partida")
                        .variant(ButtonVariant::Contrast)
                        .control_size(ControlSize::Large)
                        .build(k)
                        .key("play-start")
                        .on_press_tx(|s: &mut State, tx| {
                            s.start_play();
                            if let Some(key) = s.play.active {
                                tx.scroll_into_view(format!("play-session-{key}"));
                            }
                        })
                ),
        )
}
fn special_modes(k: &Kit, layout: Layout) -> El {
    col()
        .key("play-special-scroll")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .padding(layout.padding())
        .items_center()
        .child(
            col()
                .key("play-special-card")
                .w_full()
                .max_w(520.0)
                .padding(24.0)
                .gap(20.0)
                .radius(k.radius.lg)
                .border(1.0, k.c.border_base)
                .fill(k.c.bg_deep)
                .child(ui::label("Modos especiais", 26.0, k.c.text_base))
                .child(
                    ui::label(
                        "Outra forma de desafiar seu xadrez, com as regras de sempre.",
                        14.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(ui::rule(k))
                .child(
                    col()
                        .gap(10.0)
                        .child(ui::label("Busca pelo empate", 20.0, k.c.text_base))
                        .child(
                            ui::label(
                                "Tente vencer um adversário que busca manter a posição equilibrada",
                                14.0,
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
                        )
                        .child(
                            Button::new("Configurar modo")
                                .variant(ButtonVariant::Contrast)
                                .build(k)
                                .key("play-draw-preview")
                                .on_press(|s: &mut State| {
                                    s.play.setup = PlaySetup::Draw;
                                    s.play.draw_side = Side::White;
                                    s.play.draw_show_eval = false;
                                    s.play.draw_show_feedback = false;
                                }),
                        ),
                )
                .child(
                    Button::new("Voltar à partida normal")
                        .build(k)
                        .key("play-normal-back")
                        .on_press(|s: &mut State| s.play.setup = PlaySetup::Normal),
                ),
        )
}
fn status(s: &State) -> String {
    let Some(game) = &s.play.game else {
        return String::new();
    };
    if let Some(result) = game.result {
        format!("{} · {result}", game.reason.unwrap_or("Partida encerrada"))
    } else if s.play.thinking {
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
    let color = match s.play.game.as_ref() {
        Some(game) if game.result.is_some() => k.c.text_faint,
        Some(_) if s.play.thinking => k.c.bg_accent,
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

fn actions(s: &State, k: &Kit) -> El {
    let mut actions = col().gap(8.0).w_full();
    if let Some(game) = &s.play.game {
        if let Some(error) = &s.play.error
            && game.result.is_none()
        {
            actions = actions
                .child(ui::label(error, 13.0, k.c.text_muted).wrap().w_full())
                .child(
                    Button::new("Tentar novamente")
                        .build(k)
                        .key("play-retry")
                        .on_press(|s: &mut State| s.retry_play()),
                );
        }
        if game.aid_error.is_some() && (game.show_eval || game.show_feedback) {
            actions = actions
                .child(
                    ui::label(
                        "As ajudas estão indisponíveis. Tente novamente.",
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    Button::new("Tentar novamente as ajudas")
                        .build(k)
                        .key("play-retry-aids")
                        .on_press(|s: &mut State| s.retry_play_aids()),
                );
        }
        if game.result.is_some() {
            if !game.moves.is_empty() {
                actions = actions.child(
                    Button::new("Analisar partida")
                        .variant(ButtonVariant::Contrast)
                        .build(k)
                        .key("play-analyze")
                        .on_press(|s: &mut State| s.analyze_play()),
                );
            }
            actions = actions.child(
                Button::new("Nova partida")
                    .build(k)
                    .key("play-new")
                    .on_press(|s: &mut State| s.open_play_setup()),
            );
        } else {
            if s.play.cursor < game.moves.len() {
                actions = actions.child(
                    Button::new("Voltar à posição atual")
                        .build(k)
                        .key("play-current")
                        .on_press(|s: &mut State| s.last()),
                );
            }
            actions = actions.child(
                Button::new("Desistir")
                    .build(k)
                    .key("play-resign")
                    .on_press(|s: &mut State| s.resign_play()),
            );
        }
    }
    actions
}
pub(super) fn inspector(s: &State, k: &Kit) -> El {
    col()
        .key("review-inspector")
        .role("region")
        .label("Lances da partida")
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .fill(k.c.bg_deep)
        .child(
            row()
                .center_y()
                .min_h(36.0)
                .child(ui::label("Partida", 16.0, k.c.text_base).grow(1.0))
                .child(review::panel_toggle(s, k)),
        )
        .child(
            row()
                .key("play-status-row")
                .gap(8.0)
                .center_y()
                .min_h(20.0)
                .child(turn_dot(s, k))
                .child(
                    ui::label(status(s), 13.0, k.c.text_muted)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0)
                        .key("play-status"),
                ),
        )
        .children(s.play.game.as_ref().and_then(|game| {
            game.result.map(|result| {
                col()
                    .key("play-result-banner")
                    .gap(4.0)
                    .padding(12.0)
                    .radius(k.radius.md)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.layer_01)
                    .child(ui::label("Partida encerrada", 12.0, k.c.text_muted))
                    .child(ui::label(
                        format!("{} · {result}", outcome(game)),
                        18.0,
                        k.c.text_base,
                    ))
                    .children(
                        game.reason
                            .map(|reason| ui::label(reason, 12.0, k.c.text_muted).wrap()),
                    )
            })
        }))
        .children(
            (s.play
                .game
                .as_ref()
                .is_some_and(|game| game.result.is_none() && s.play.cursor < game.moves.len()))
            .then(|| {
                col()
                    .key("play-history-banner")
                    .gap(8.0)
                    .padding(10.0)
                    .radius(k.radius.md)
                    .border(1.0, k.c.border_base)
                    .fill(k.c.layer_01)
                    .child(ui::label("Consultando um lance anterior.", 12.0, k.c.text_muted).wrap())
                    .child(
                        Button::new("Voltar ao lance atual")
                            .build(k)
                            .key("play-return-live")
                            .on_press(|s: &mut State| s.last()),
                    )
            }),
        )
        .children(
            s.play
                .game
                .as_ref()
                .and_then(|g| g.rating_notice())
                .map(|notice| {
                    ui::label(notice, 12.0, k.c.text_muted)
                        .wrap()
                        .w_full()
                        .key("play-rating-notice")
                }),
        )
        .children(s.play.game.as_ref().filter(|g| g.show_feedback).map(|g| {
            if let Some(class) = g.training_classification(s.play.cursor) {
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
                                    .get(s.play.cursor.saturating_sub(1))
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
                        ui::label("Preliminar", 11.0, k.c.text_muted)
                            .key("play-feedback-preliminary"),
                    )
            } else {
                ui::label(
                    if g.aid_error.is_some() {
                        "Feedback indisponível."
                    } else if s.play.cursor == 0 {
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
        .child(ui::rule(k))
        .child(actions(s, k))
}
pub fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    if s.play.game.is_none() {
        return setup(s, k, layout);
    }
    review::promotion_dialog(s, k, layers);
    let game = s.displayed_game();
    let compact = layout.stacked_review();
    let header = row()
        .min_h(layout.header_height())
        .px(16.0)
        .gap(8.0)
        .center_y()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .min_w(0.0)
                        .child(icon(&super::icons::GAME, 16.0).color(k.c.bg_accent))
                        .child(
                            ui::label(
                                format!("{} × {}", game.white, game.black),
                                18.0,
                                k.c.text_base,
                            )
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0),
                        ),
                )
                .child(
                    ui::label(status(s), 12.0, k.c.text_muted)
                        .truncate()
                        .w_full(),
                ),
        )
        .child(
            Button::new("Nova partida")
                .build(k)
                .key("play-add")
                .on_press(|s: &mut State| s.open_play_setup()),
        )
        .children((!s.review_sidebar.is_open()).then(|| review::panel_toggle(s, k)));
    let size = if s.review_sidebar.is_open() {
        layout.board_size()
    } else {
        layout.focus_board_size()
    };
    let size = if compact {
        (size - 32.0).max(240.0)
    } else {
        size
    };
    let board = col()
        .key("board-scroll")
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(review::workspace(s, k, size, layout.compact_height()));
    let board = if compact || !s.review_sidebar.is_open() {
        col()
            .grow(1.0)
            .min_h(0.0)
            .child(board)
            .child(actions(s, k).padding(8.0))
    } else {
        board
    };
    col()
        .key("play-page")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(header)
        .children((compact && s.review_sidebar.is_open()).then(|| {
            SegmentedControl::new(&["Tabuleiro", "Lances"], Some(usize::from(s.compact_panel)))
                .label("Painéis da partida")
                .width(None)
                .on_pick(|s: &mut State, i, _| s.compact_panel = i == 1)
                .build(k)
                .key("play-panels")
        }))
        .child(ui::rule(k))
        .child(
            if compact && s.compact_panel && s.review_sidebar.is_open() {
                inspector(s, k).grow(1.0).min_h(0.0)
            } else {
                board
            },
        )
}
