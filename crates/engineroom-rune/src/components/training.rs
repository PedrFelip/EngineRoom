//! Concealed "Find the Best Move" presentation built on the shared review board.

use super::{board, player, review, ui};
use crate::{
    features::training::{Outcome, Phase, eligible_count_for, focus_identity_hint, side_label},
    layout::Layout,
    state::{FrameAnalysis, State},
};
use engineroom_backend::review::types::FocusSide;
use rune::{El, Icon, ScrollSpec, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

// Primer Octicons, MIT; attribution is bundled in assets/OCTICONS-LICENSE.txt.
static TRAINING_SIDEBAR_EXPAND: Icon = Icon {
    name: "sidebar-expand",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../../assets/sidebar-expand-16.svg"),
        "</g>"
    ),
};
static TRAINING_SIDEBAR_COLLAPSE: Icon = Icon {
    name: "sidebar-collapse",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../../assets/sidebar-collapse-16.svg"),
        "</g>"
    ),
};

/// Visible, accessible reopen/toggle for the training panel. Shares the review
/// sidebar's open state but uses a training-prefixed key so the two never clash.
fn panel_toggle(s: &State, k: &Kit) -> El {
    let open = s.review_sidebar.is_open();
    let label = if open {
        "Ocultar painel de treino"
    } else {
        "Mostrar painel de treino"
    };
    ui::icon_feedback(
        IconButton::new(if open {
            &TRAINING_SIDEBAR_COLLAPSE
        } else {
            &TRAINING_SIDEBAR_EXPAND
        })
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::ExtraLarge)
        .label(label)
        .help(label)
        .shortcut("Ctrl+Alt+B")
        .expanded(open)
        .build(k),
        k,
    )
    .key("training-focus-board")
    .on_press(|s: &mut State| s.review_sidebar.toggle())
}

/// Training's right-docked pane, built on the shared review pane frame.
///
/// Uses the same width and resize grip as Analysis, with training-prefixed keys,
/// so both modes share one resizable right slot and its open state.
pub fn docked_sidebar(s: &State, k: &Kit, top_inset: f32) -> El {
    review::docked_pane(
        s,
        "training-sidebar-pane",
        "training-sidebar-grip",
        "Redimensionar painel de treino",
        "training-focus-board",
        docked_inspector(s, k),
        top_inset,
    )
}

fn labelled_size(key: &str, title: &str, k: &Kit, size: ControlSize) -> El {
    Button::new(title)
        .control_size(size)
        .build(k)
        .key(key)
        .label(key)
        .min_h(36.0)
}

fn labelled_variant(key: &str, title: &str, k: &Kit, size: ControlSize, primary: bool) -> El {
    Button::new(title)
        .variant(if primary {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Ghost
        })
        .control_size(size)
        .build(k)
        .key(key)
        .label(key)
        .min_h(36.0)
}

fn labelled(key: &str, title: &str, k: &Kit) -> El {
    labelled_size(key, title, k, ControlSize::ExtraLarge)
}

/// Explicit White/Black selector showing the actual player names. A flip never
/// changes the player once identity is inferred or explicitly chosen.
fn side_filter(s: &State, k: &Kit) -> El {
    player::selector(s, k, "training-side-filter", "Escolher jogador")
}

fn gate(s: &State, k: &Kit) -> El {
    let focus = s.focus();
    let selected = side_label(focus.side);
    let alternate = eligible_count_for(s.data().real_result.as_ref(), focus.side.opposite());
    let mut body = col()
        .key("training-gate")
        .role("alert")
        .gap(12.0)
        .padding(20.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .child(ui::label("Treino indisponível", 16.0, k.c.text_base))
        .child(
            ui::label(
                s.training
                    .message
                    .as_deref()
                    .unwrap_or("Não foi possível iniciar o treino."),
                13.0,
                k.c.danger.fg,
            )
            .wrap()
            .w_full(),
        )
        .child(
            ui::label(
                format!(
                    "Jogador selecionado: {selected}{}.",
                    focus_identity_hint(&focus)
                ),
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full(),
        );
    // An incomplete review has no training for either side. Only offer the
    // opposite side when it actually has eligible challenges.
    if alternate > 0 {
        body = body
            .child(
                ui::label(
                    format!(
                        "Você pode treinar as {} ({alternate}).",
                        side_label(focus.side.opposite())
                    ),
                    12.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            )
            .child(
                labelled(
                    "training-opposite-side",
                    &format!("Treinar lances das {}", side_label(focus.side.opposite())),
                    k,
                )
                .on_press(State::start_training_opposite),
            );
    }
    body.child(labelled("training-exit", "Voltar à revisão", k).on_press(State::exit_training))
}

/// Side to move in a challenge, from its FEN letter.
fn challenge_side(side: &str) -> FocusSide {
    if side == "b" {
        FocusSide::Black
    } else {
        FocusSide::White
    }
}

fn board_area(s: &State, k: &Kit, size: f32, compact: bool, frame: &FrameAnalysis<'_>) -> El {
    let game = s.game();
    let flipped = s.flipped();
    let (top, bottom) = if flipped {
        ((&game.white, "Brancas"), (&game.black, "Pretas"))
    } else {
        ((&game.black, "Pretas"), (&game.white, "Brancas"))
    };
    let challenge = s.training.challenge();
    let ply = challenge.map_or(0, |c| c.ply);
    let move_number = ply / 2 + usize::from(ply % 2 == 1);
    let side = side_label(challenge.map_or(s.focus().side, |c| challenge_side(&c.side)));
    col()
        .key("training-board")
        .w_full()
        .items_center()
        .gap(4.0)
        .py(if compact { 2.0 } else { 8.0 })
        .child(board::player(
            top.0,
            top.1,
            s.avatar(if flipped { 0 } else { 1 }),
            &game.ratings[if flipped { 0 } else { 1 }],
            k,
            size + 24.0,
            compact,
        ))
        .child(board::view(s, k, size, frame))
        .child(board::player(
            bottom.0,
            bottom.1,
            s.avatar(if flipped { 1 } else { 0 }),
            &game.ratings[if flipped { 1 } else { 0 }],
            k,
            size + 24.0,
            compact,
        ))
        .child(
            row()
                .key("training-status")
                .role("status")
                .gap(8.0)
                .center()
                .child(ui::label(
                    format!(
                        "Desafio {} de {} · lance {} das {}",
                        s.training.index + 1,
                        s.training.challenges.len(),
                        move_number,
                        side
                    ),
                    12.0,
                    k.c.text_muted,
                )),
        )
}

fn attempt_view(s: &State, k: &Kit) -> El {
    match s.training.phase {
        Phase::Concealed => {
            let side = side_label(
                s.training
                    .challenge()
                    .map_or(s.focus().side, |c| challenge_side(&c.side)),
            );
            col()
                .key("training-prompt")
                .gap(6.0)
                .child(ui::label("Encontre o melhor lance", 14.0, k.c.text_base))
                .children(s.training.preceding_san.as_deref().map(|san| {
                    ui::label(format!("Lance anterior: {san}"), 12.0, k.c.text_muted)
                        .wrap()
                        .w_full()
                }))
                .child(
                    ui::label(format!("Sua vez · {side}"), 13.0, k.c.success.fg)
                        .wrap()
                        .w_full(),
                )
                .child(
                    ui::label(
                        "Jogue na casa de origem e depois na casa de destino. Promoções são escolhidas no diálogo.",
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
        }
        Phase::Evaluating => col()
            .key("training-evaluating")
            .gap(6.0)
            .child(ui::analysis_label(
                "Avaliando seu lance…",
                rune::TextStyle::new(14.0, 400.0),
                s,
                k,
            ))
            .child(
                ui::label(
                    s.training.attempt_san.as_deref().map_or_else(
                        || "Aguardando o motor.".to_owned(),
                        |san| format!("Sua tentativa: {san}"),
                    ),
                    12.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            ),
        Phase::Feedback => {
            let feedback = s.training.feedback.as_ref();
            let success = feedback.is_some_and(|f| f.success);
            let color = if success {
                k.c.success.fg
            } else {
                k.c.danger.fg
            };
            col()
                .key("training-feedback")
                .role(if success { "status" } else { "alert" })
                .gap(6.0)
                .child(
                    ui::label(
                        s.training
                            .attempt_san
                            .as_deref()
                            .map_or_else(|| "Tentativa".to_owned(), |san| {
                                format!("Sua tentativa: {san}")
                            }),
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    ui::label(
                        feedback.map_or_else(
                            || "Sem resposta do motor.".to_owned(),
                            |f| f.message.clone(),
                        ),
                        13.0,
                        color,
                    )
                    .wrap()
                    .w_full(),
                )
                .children(s.training.engine_error.then(|| {
                    ui::label(
                        "Seu lance continua no tabuleiro. Você pode avaliar o mesmo lance novamente.",
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full()
                }))
        }
        Phase::Revealed => {
            let attempt = s.training.attempt_san.as_deref();
            let strong = s.training.feedback.as_ref().is_some_and(|f| f.success);
            col()
                .key("training-revealed")
                .gap(6.0)
                .child(ui::label("Solução revelada", 14.0, k.c.text_base))
                .child(
                    ui::label(
                        format!(
                            "Melhor lance: {}",
                            s.training.best_san.as_deref().unwrap_or("—")
                        ),
                        13.0,
                        k.c.success.fg,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    ui::mono(
                        format!("PV: {}", s.training.pv_san.as_deref().unwrap_or("—")),
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(ui::rule(k))
                .child(
                    ui::label(
                        s.training.challenge().map_or_else(
                            || "Lance da partida: —".to_owned(),
                            |c| format!("Lance da partida: {}", c.played_san),
                        ),
                        12.0,
                        k.c.text_base,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    ui::label(
                        attempt.map_or_else(
                            || "Sua tentativa: nenhuma".to_owned(),
                            |san| format!("Sua tentativa: {san}"),
                        ),
                        12.0,
                        if strong {
                            k.c.success.fg
                        } else {
                            k.c.text_muted
                        },
                    )
                    .wrap()
                    .w_full(),
                )
                .children(strong.then(|| {
                    ui::label(
                        "Você encontrou uma alternativa tão forte quanto a melhor.",
                        12.0,
                        k.c.success.fg,
                    )
                    .wrap()
                    .w_full()
                }))
                .child(ui::label(
                    format!(
                        "Linha recomendada: passo {} de {}",
                        s.training.pv_cursor,
                        s.training.pv_positions.len().saturating_sub(1)
                    ),
                    12.0,
                    k.c.text_muted,
                ))
        }
        Phase::Gate | Phase::Inactive | Phase::Summary => el(),
    }
}

fn title<'a>(stacked: bool, long: &'a str, short: &'a str) -> &'a str {
    if stacked { short } else { long }
}

fn controls(s: &State, k: &Kit, stacked: bool) -> El {
    let mut row_ = row().key("training-controls").gap(8.0).flex_wrap();
    if stacked {
        // In the stacked layout the board and panel share one short scroll viewport.
        // Short labels keep every control on a single row at 720x560, so reveal and
        // exit stay visible without pushing the row past the viewport.
        row_ = row_.sticky_bottom(0.0).fill(k.c.bg_deep).px(8.0).py(4.0);
    }
    let size = if stacked {
        ControlSize::Large
    } else {
        ControlSize::ExtraLarge
    };
    if s.training.phase == Phase::Feedback && s.training.engine_error {
        row_ = row_.child(
            labelled_variant(
                "training-reevaluate",
                title(stacked, "Avaliar o mesmo lance novamente", "Reavaliar"),
                k,
                size,
                true,
            )
            .on_press(State::training_reevaluate),
        );
    }
    if s.training.phase == Phase::Feedback && !s.training.terminal && !s.training.engine_error {
        row_ = row_.child(
            labelled_variant(
                "training-retry",
                title(stacked, "Tentar de novo", "Tentar"),
                k,
                size,
                s.training.feedback.as_ref().is_none_or(|f| !f.success),
            )
            .on_press(State::training_retry),
        );
    }
    if s.concealed() {
        row_ = row_.child(
            labelled_size(
                "training-reveal",
                title(stacked, "Revelar melhor lance", "Revelar"),
                k,
                size,
            )
            .on_press(State::training_reveal),
        );
    }
    if s.training.phase != Phase::Summary {
        row_ = row_.child(
            labelled_size(
                "training-skip",
                title(stacked, "Pular desafio", "Pular"),
                k,
                size,
            )
            .on_press(State::training_skip),
        );
    }
    if s.training.can_skip() {
        let label = title(
            stacked,
            if s.training.is_last() {
                "Ver resultado"
            } else {
                "Próximo desafio"
            },
            if s.training.is_last() {
                "Concluir"
            } else {
                "Próximo"
            },
        );
        row_ = row_.child(
            labelled_variant(
                "training-next",
                label,
                k,
                size,
                s.training.feedback.as_ref().is_some_and(|f| f.success)
                    || s.training.phase == Phase::Revealed,
            )
            .on_press(State::training_next),
        );
    }
    if s.training.phase == Phase::Revealed {
        // A stable grouping key for headless checks; the buttons themselves are
        // direct children so the parent flex-wrap can size them to the panel.
        row_ = row_.child(el().key("training-pv-controls").a11y_hidden());
        row_ = row_
            .child(
                labelled_size(
                    "training-pv-reset",
                    title(stacked, "Início da linha", "↺"),
                    k,
                    size,
                )
                .on_press(State::training_pv_reset),
            )
            .child(
                labelled_size(
                    "training-pv-previous",
                    title(stacked, "Lance anterior da linha", "←"),
                    k,
                    size,
                )
                .on_press(State::training_pv_previous),
            )
            .child(
                labelled_size(
                    "training-pv-next",
                    title(stacked, "Próximo lance da linha", "→"),
                    k,
                    size,
                )
                .on_press(State::training_pv_next),
            )
            .child(
                labelled_size(
                    "training-open-review",
                    title(stacked, "Abrir na revisão", "Abrir"),
                    k,
                    size,
                )
                .on_press(|s: &mut State| {
                    let index = s.training.index;
                    s.open_challenge_in_review(index);
                }),
            );
    }
    row_
}

fn panel_body(s: &State, k: &Kit) -> El {
    col()
        .gap(12.0)
        .child(ui::label("Encontrar melhor lance", 16.0, k.c.text_base))
        .child(side_filter(s, k))
        .child(ui::rule(k))
        .child(attempt_view(s, k))
}

/// Compact panel shares the board's scroll viewport, so it must not open a
/// nested scroll; its controls stay pinned to the bottom of that viewport.
fn panel(s: &State, k: &Kit, stacked: bool) -> El {
    review::inspector_surface(
        "training-panel",
        "Desafio de treino",
        "training-focus-board",
        k,
    )
    .child(panel_body(s, k))
    .child(el().grow(1.0).min_h(0.0))
    .child(controls(s, k, stacked))
}

/// Docked panel: independent scroll, a toggle row at the top and pinned controls.
fn docked_inspector(s: &State, k: &Kit) -> El {
    review::inspector_surface(
        "training-panel",
        "Desafio de treino",
        "training-focus-board",
        k,
    )
    .child(
        row()
            .center_y()
            .gap(8.0)
            .min_h(36.0)
            .child(ui::label("Treino", 13.0, k.c.text_muted).grow(1.0))
            .child(panel_toggle(s, k)),
    )
    .child(ui::rule(k))
    .child(
        col()
            .key("training-panel-scroll")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(panel_body(s, k)),
    )
    .child(controls(s, k, false))
}

fn outcome_label(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Pending => "Pendente",
        Outcome::Skipped => "Pulado",
        Outcome::Revealed => "Revelado",
        Outcome::Solved => "Resolvido",
    }
}

fn summary(s: &State, k: &Kit, stacked: bool) -> El {
    let counts = s.side_counts();
    let totals = |side: usize| {
        format!(
            "{} resolvidos · {} revelados · {} pulados",
            counts[side][3], counts[side][2], counts[side][1]
        )
    };
    let mut body = col().gap(8.0);
    body = body
        .child(
            ui::label(format!("Brancas — {}", totals(0)), 13.0, k.c.text_base)
                .wrap()
                .w_full(),
        )
        .child(
            ui::label(format!("Pretas — {}", totals(1)), 13.0, k.c.text_base)
                .wrap()
                .w_full(),
        );
    for (index, challenge) in s.training.challenges.iter().enumerate() {
        let label = format!(
            "Lance {} das {} · {}",
            challenge.ply / 2 + usize::from(challenge.ply % 2 == 1),
            side_label(challenge_side(&challenge.side)),
            outcome_label(s.training.outcome(index).unwrap_or_default())
        );
        body = body.child(
            row()
                .key(format!("training-summary-row-{index}"))
                .gap(8.0)
                .center_y()
                .child(ui::label(&label, 12.0, k.c.text_muted).grow(1.0))
                .child(
                    labelled_size(
                        &format!("training-open-{index}"),
                        "Abrir na revisão",
                        k,
                        ControlSize::Large,
                    )
                    .on_press(move |s: &mut State| s.open_challenge_in_review(index)),
                ),
        );
    }
    let mut controls_row = row().key("training-controls").gap(8.0).flex_wrap();
    if stacked {
        controls_row = controls_row
            .sticky_bottom(0.0)
            .fill(k.c.bg_deep)
            .px(8.0)
            .py(4.0);
    }
    controls_row = controls_row.child(
        labelled_size(
            "training-exit",
            "Concluir treino",
            k,
            ControlSize::ExtraLarge,
        )
        .on_press(State::exit_training),
    );
    col()
        .key("training-summary")
        .role("region")
        .label("Resultado do treino")
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .fill(k.c.bg_deep)
        .child(ui::label("Resultado do treino", 16.0, k.c.text_base))
        .child(ui::rule(k))
        .child(body)
        .child(el().grow(1.0).min_h(0.0))
        .child(controls_row)
}

pub fn view(
    s: &State,
    k: &Kit,
    layout: Layout,
    layers: &mut Vec<El>,
    frame: &FrameAnalysis<'_>,
) -> El {
    review::promotion_dialog(s, k, layers);
    // Wide and open means the panel is docked in the shell's trailing slot;
    // the page header then needs no toggle because the pane carries its own.
    let docked = s.review_sidebar.is_open() && !layout.stacked_review();
    let header = row()
        .key("training-header")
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
                    ui::label(
                        format!("{} × {}", s.game().white, s.game().black),
                        18.0,
                        k.c.text_base,
                    )
                    .truncate()
                    .w_full(),
                )
                .child(
                    ui::label("Treino · encontre o melhor lance", 12.0, k.c.text_muted)
                        .truncate()
                        .w_full(),
                ),
        )
        .children((!docked && !s.training.is_full_page()).then(|| panel_toggle(s, k)))
        .child(labelled("training-exit", "Sair do treino", k).on_press(State::exit_training));
    if s.training.is_full_page() {
        let body = if s.training.phase == Phase::Gate {
            gate(s, k)
        } else {
            summary(s, k, layout.stacked_review())
        };
        return col()
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .child(header)
            .child(ui::rule(k))
            .child(
                col()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(body),
            );
    }
    // Kept identical across hide/reopen so the board and its animation overlay
    // never change geometry, and square input keeps mapping to the same cells.
    let size = layout.board_size();
    let board = board_area(s, k, size, layout.compact_height(), frame);
    let body = if layout.stacked_review() && s.review_sidebar.is_open() {
        // Compact: one shared scroll, no nested viewport, pinned controls.
        col()
            .key("training-scroll")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(board)
            .child(panel(s, k, true))
    } else {
        // Wide (docked or hidden): only the board lives in the main column.
        col()
            .key("training-workspace")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(board)
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(header)
        .child(ui::rule(k))
        .child(body)
}
