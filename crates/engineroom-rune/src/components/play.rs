//! Games use the review workspace, move list, player rows, and inspector sizing.
use super::{position_preview, review, ui};
use crate::{
    layout::Layout,
    play::{MAX_ELO, MIN_ELO, Match, PlaySetup, Side},
    state::State,
};
use rune::{El, ScrollSpec, col, el, icon, row};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Callout, ControlSize, Kit, SegmentedControl,
};
use shakmaty::Position;

/// Quick strength choices for the normal game; the slider stays available for fine tuning.
const LEVELS: [(u32, &str); 4] = [
    (1400, "Fácil"),
    (1900, "Médio"),
    (2500, "Difícil"),
    (3190, "Máximo"),
];

/// Widest setup card; the strength slider derives its geometry from it.
const CARD_WIDTH: f32 = 536.0;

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
    let width = (layout.width - layout.padding() * 2.0).min(CARD_WIDTH);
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
    position_preview::page(
        "play-setup-page",
        col()
            .w_full()
            .gap(if compact { 12.0 } else { ui::PAGE_GAP })
            .child(ui::page_header(
                if draw_mode {
                    "Busca pelo empate"
                } else {
                    "Nova partida"
                },
                Some(if draw_mode {
                    "Tente vencer um adversário que busca manter a posição equilibrada."
                } else {
                    "Uma partida sem relógio, no seu ritmo."
                }),
                None,
                k,
            ))
            .child(
                ui::group(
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
                .key("play-setup-card"),
            )
            .child(ui::page_actions(
                Some(if draw_mode {
                    ui::secondary_button(
                        "play-special-back",
                        "Voltar aos modos especiais",
                        k,
                    )
                    .on_press(|s: &mut State| s.play.setup = PlaySetup::SpecialModes)
                } else {
                    ui::ghost_button(
                        "play-special-modes",
                        "Modos especiais",
                        ControlSize::ExtraLarge,
                        k,
                    )
                    .on_press(|s: &mut State| s.play.setup = PlaySetup::SpecialModes)
                }),
                ui::primary_button("play-start", "Iniciar partida", k).on_press(
                    |s: &mut State, tx: &mut rune::Tx| {
                        s.start_play();
                        if let Some(key) = s.play.active {
                            tx.scroll_into_view(format!("play-session-{key}"));
                        }
                    },
                ),
            )),
        CARD_WIDTH,
        preview,
        layout,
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
    ui::page(
        "special-modes-page",
        col()
            .w_full()
            .gap(ui::PAGE_GAP)
            .child(ui::page_header(
                "Modos especiais",
                Some("Outra forma de desafiar seu xadrez, com as regras de sempre."),
                None,
                k,
            ))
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
                Some(
                    ui::secondary_button("play-normal-back", "Voltar à partida normal", k)
                        .on_press(|s: &mut State| s.play.setup = PlaySetup::Normal),
                ),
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
        520.0,
    )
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

fn actions(s: &State, k: &Kit) -> El {
    let mut actions = col().gap(8.0).w_full();
    if let Some(game) = s.play.game() {
        if let Some(error) = s.play.error()
            && game.result.is_none()
        {
            actions = actions.child(
                Callout::danger()
                    .description(error.as_str())
                    .action(
                        Button::new("Tentar novamente")
                            .build(k)
                            .key("play-retry")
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
                        Button::new("Tentar novamente as ajudas")
                            .build(k)
                            .key("play-retry-aids")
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
                    Button::new("Analisar partida")
                        .variant(ButtonVariant::Submit)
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
            if s.play.cursor() < game.moves.len() {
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
                        Button::new("Voltar ao lance atual")
                            .build(k)
                            .key("play-return-live")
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
        .child(ui::rule(k))
        .child(actions(s, k))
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
        .child(review::workspace(
            s,
            k,
            size,
            layout.compact_height(),
            false,
            frame,
        ));
    let board = if compact || !s.review_sidebar.is_open() {
        col()
            .grow(1.0)
            .min_h(0.0)
            .child(board)
            .child(actions(s, k).padding(8.0))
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
            SegmentedControl::new(
                &["Tabuleiro", "Lances"],
                Some(usize::from(s.compact_panel())),
            )
            .label("Painéis da partida")
            .width(None)
            .on_pick(|s: &mut State, i, _| s.set_compact_panel(i == 1))
            .build(&ui::segmented_kit(k))
            .key("play-panels")
        }))
        .child(ui::rule(k))
        .child(
            if compact && s.compact_panel() && s.review_sidebar.is_open() {
                inspector(s, k).grow(1.0).min_h(0.0)
            } else {
                board
            },
        );
    // The caller keys this wrapper `page-body`; keeping `play-page` on the
    // child preserves the page's own identity next to the other page roots.
    col().grow(1.0).min_h(0.0).w_full().child(page)
}
