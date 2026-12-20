//! Concealed "Find the Best Move" presentation built on the shared review board.

use super::{board, player, review, ui};
use crate::{
    features::training::{Outcome, Phase, eligible_count_for, focus_identity_hint, side_label},
    layout::Layout,
    state::{FrameAnalysis, State},
};
use engineroom_backend::review::{training::Grade, types::FocusSide};
use rune::{El, Icon, ScrollSpec, col, el, row};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, Callout, ControlSize, IconButton,
    IconButtonVariant, Kit,
};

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

fn feedback_title(s: &State) -> &'static str {
    if s.training.engine_error {
        "Não foi possível avaliar"
    } else {
        match &s.training.feedback {
            Some(f) if f.success => "Acertou!",
            Some(f) if f.grade == Grade::Improvement => "Quase lá",
            _ => "Não foi desta vez",
        }
    }
}

fn header_status(s: &State, docked: bool) -> String {
    if !docked {
        match s.training.phase {
            Phase::Concealed => return "R revela · S pula · Esc sai".into(),
            Phase::Evaluating => return "Avaliando seu lance…".into(),
            Phase::Feedback => return feedback_title(s).into(),
            Phase::Revealed => {
                return format!(
                    "Melhor lance: {}",
                    s.training.best_san.as_deref().unwrap_or("—")
                );
            }
            _ => {}
        }
    }
    "Treino · encontre o melhor lance".into()
}

fn labelled_size(key: &str, title: &str, k: &Kit, size: ControlSize) -> El {
    Button::new(title)
        .control_size(size)
        .build(k)
        .key(key)
        .label(title)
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
        .label(title)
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
        .max_w(640.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_muted)
        .child(ui::label("Treino indisponível", 18.0, k.c.text_base))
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
                row().child(
                    labelled(
                        "training-opposite-side",
                        &format!("Treinar lances das {}", side_label(focus.side.opposite())),
                        k,
                    )
                    .on_press(State::start_training_opposite),
                ),
            );
    }
    body.child(
        row()
            .child(labelled("training-exit", "Voltar à revisão", k).on_press(State::exit_training)),
    )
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

/// Move number and dot notation for a mainline ply (`6.` for White, `6…` for Black).
fn ply_prefix(ply: usize) -> String {
    format!(
        "{}{}",
        ply.div_ceil(2),
        if ply % 2 == 1 { "." } else { "…" }
    )
}

/// Small disc in the colour of the side to move.
fn side_swatch(side: FocusSide, k: &Kit) -> El {
    el().size(12.0, 12.0)
        .radius(6.0)
        .fill(match side {
            FocusSide::White => k.c.white,
            FocusSide::Black => k.c.black,
        })
        .border(1.0, k.c.border_strong)
        .a11y_hidden()
}

fn muted(text: impl Into<String>, k: &Kit) -> El {
    ui::label(text.into(), 12.0, k.c.text_muted).wrap().w_full()
}

/// One segment per challenge, coloured by its recorded outcome, so progress
/// and past results stay visible during the whole run.
fn progress(s: &State, k: &Kit) -> El {
    let total = s.training.challenges.len();
    let current = s.training.index;
    let solved = (0..total)
        .filter(|&i| s.training.outcome(i) == Some(Outcome::Solved))
        .count();
    let mut bar = row()
        .key("training-progress")
        .role("group")
        .label(format!(
            "Desafio {} de {total}, {solved} resolvidos",
            current + 1
        ))
        .gap(4.0)
        .w_full();
    for index in 0..total {
        let outcome = s.training.outcome(index).unwrap_or_default();
        let fill = match outcome {
            Outcome::Solved => k.c.success.fg,
            Outcome::Revealed => k.c.warning.fg,
            Outcome::Skipped => k.c.text_faint,
            Outcome::Pending if index == current => k.c.text_base,
            Outcome::Pending => k.c.layer_03,
        };
        bar = bar.child(
            el().key(format!("training-progress-{index}"))
                .h(4.0)
                .grow(1.0)
                .radius(2.0)
                .fill(fill)
                .a11y_hidden(),
        );
    }
    col()
        .gap(6.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    ui::label(
                        format!("Desafio {} de {total}", current + 1),
                        13.0,
                        k.c.text_base,
                    )
                    .grow(1.0),
                )
                .child(ui::label(
                    format!("{solved} resolvidos"),
                    12.0,
                    k.c.text_muted,
                )),
        )
        .child(bar)
}

/// `stacked` moves the line stepper into the pinned controls, so it stays
/// reachable when the compact panel scrolls below the board.
fn attempt_view(s: &State, k: &Kit, stacked: bool) -> El {
    let challenge = s.training.challenge();
    match s.training.phase {
        Phase::Concealed => {
            let side = challenge.map_or(s.focus().side, |c| challenge_side(&c.side));
            col()
                .key("training-prompt")
                .gap(8.0)
                .child(ui::label("Encontre o melhor lance", 16.0, k.c.text_base))
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(side_swatch(side, k))
                        .child(ui::label(
                            format!("Sua vez · {}", side_label(side)),
                            13.0,
                            k.c.text_base,
                        )),
                )
                .children(
                    s.training
                        .preceding_san
                        .as_deref()
                        .zip(challenge)
                        .map(|(san, c)| {
                            muted(
                                format!(
                                    "Lance anterior: {} {san}",
                                    ply_prefix(c.ply.saturating_sub(1).max(1))
                                ),
                                k,
                            )
                        }),
                )
                .children(challenge.map(|c| {
                    col()
                        .key("training-mistake")
                        .gap(4.0)
                        .padding(10.0)
                        .radius(k.radius.md)
                        .fill(k.c.layer_01)
                        .border(1.0, k.c.border_muted)
                        .child(ui::label("Na partida", 12.0, k.c.text_muted))
                        .child(
                            ui::label(
                                format!(
                                    "{} {} custou {:.0}% de chance de vitória.",
                                    ply_prefix(c.ply),
                                    c.played_san,
                                    c.win_pct_loss.clamp(0.0, 100.0)
                                ),
                                13.0,
                                k.c.text_base,
                            )
                            .wrap()
                            .w_full(),
                        )
                }))
                .child(muted(
                    "Clique na peça e depois na casa de destino. R revela, S pula e Esc sai.",
                    k,
                ))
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
            .child(muted(
                s.training.attempt_san.as_deref().map_or_else(
                    || "Aguardando o motor.".to_owned(),
                    |san| format!("Sua tentativa: {san}"),
                ),
                k,
            )),
        Phase::Feedback => {
            let feedback = s.training.feedback.as_ref();
            let success = feedback.is_some_and(|f| f.success);
            let message = feedback.map_or_else(
                || "Sem resposta do motor.".to_owned(),
                |f| f.message.clone(),
            );
            let close = feedback.is_some_and(|f| f.grade == Grade::Improvement);
            let callout = if success {
                Callout::success()
            } else if s.training.engine_error || close {
                Callout::warning()
            } else {
                Callout::danger()
            }
            .title(feedback_title(s));
            col()
                .key("training-feedback")
                .role(if success { "status" } else { "alert" })
                .gap(8.0)
                .child(callout.description(message).build(k).w_full())
                .child(muted(
                    s.training
                        .attempt_san
                        .as_deref()
                        .map_or_else(|| "Tentativa".to_owned(), |san| {
                            format!("Sua tentativa: {san}")
                        }),
                    k,
                ))
                .children(s.training.engine_error.then(|| {
                    muted(
                        "Seu lance continua no tabuleiro. Você pode avaliar o mesmo lance novamente.",
                        k,
                    )
                }))
        }
        Phase::Revealed => {
            let attempt = s.training.attempt_san.as_deref();
            let strong = s.training.feedback.as_ref().is_some_and(|f| f.success);
            let comparison = |caption: &str, value: String, color| {
                row()
                    .gap(8.0)
                    .center_y()
                    .child(ui::label(caption, 12.0, k.c.text_muted).grow(1.0))
                    .child(ui::mono(value, 12.0, color))
            };
            col()
                .key("training-revealed")
                .gap(8.0)
                .child(ui::label("Solução revelada", 14.0, k.c.text_muted))
                .child(
                    ui::label(
                        format!(
                            "Melhor lance: {}",
                            s.training.best_san.as_deref().unwrap_or("—")
                        ),
                        18.0,
                        k.c.success.fg,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    ui::mono(
                        format!("Linha: {}", s.training.pv_san.as_deref().unwrap_or("—")),
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
                .children((!stacked).then(|| row().child(line_navigation(s, k))))
                .child(ui::rule(k))
                .child(comparison(
                    "Na partida",
                    challenge.map_or_else(|| "—".to_owned(), |c| c.played_san.clone()),
                    k.c.text_base,
                ))
                .child(comparison(
                    "Sua tentativa",
                    attempt.unwrap_or("—").to_owned(),
                    if strong {
                        k.c.success.fg
                    } else {
                        k.c.text_muted
                    },
                ))
                .children(strong.then(|| {
                    ui::label(
                        "Você encontrou uma alternativa tão forte quanto a melhor.",
                        12.0,
                        k.c.success.fg,
                    )
                    .wrap()
                    .w_full()
                }))
        }
        Phase::Gate | Phase::Inactive | Phase::Summary => el(),
    }
}

/// Stepper over the revealed line, shaped like the review's move navigation.
fn line_navigation(s: &State, k: &Kit) -> El {
    let cursor = s.training.pv_cursor;
    let last = s.training.pv_positions.len().saturating_sub(1);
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
                .on_press(action)
                .build(k),
            k,
        )
        .key(key)
        .size(32.0, 32.0)
    };
    row()
        .key("training-pv-controls")
        .role("group")
        .label("Navegar pela linha recomendada")
        .gap(0.0)
        .padding(1.0)
        .center_y()
        .radius(k.radius.md)
        .border(1.0, k.c.border_base)
        .fill(k.c.bg_deep)
        .child(nav(
            "training-pv-reset",
            "Início da linha",
            "Home",
            &review::FIRST,
            cursor == 0,
            State::training_pv_reset,
        ))
        .child(nav(
            "training-pv-previous",
            "Lance anterior da linha",
            "←",
            &review::PREVIOUS,
            cursor == 0,
            State::training_pv_previous,
        ))
        .child(
            ui::mono(format!("{cursor} / {last}"), 12.0, k.c.text_muted)
                .key("training-pv-counter")
                .role("status")
                .label(format!("Linha recomendada: passo {cursor} de {last}"))
                .w(56.0)
                .center(),
        )
        .child(nav(
            "training-pv-next",
            "Próximo lance da linha",
            "→",
            &review::NEXT,
            cursor >= last,
            State::training_pv_next,
        ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Weight {
    Primary,
    Secondary,
    Quiet,
}

struct Action {
    key: &'static str,
    long: &'static str,
    short: &'static str,
    weight: Weight,
    press: fn(&mut State),
}

/// The actions that make sense in the current phase, most important first.
/// A solved or revealed challenge only moves on; a miss offers a retry first.
fn actions(s: &State) -> Vec<Action> {
    let next = Action {
        key: "training-next",
        long: if s.training.is_last() {
            "Ver resultado"
        } else {
            "Próximo desafio"
        },
        short: if s.training.is_last() {
            "Concluir"
        } else {
            "Próximo"
        },
        weight: Weight::Primary,
        press: State::training_next,
    };
    let reveal = |long| Action {
        key: "training-reveal",
        long,
        short: "Revelar",
        weight: Weight::Secondary,
        press: State::training_reveal,
    };
    let skip = Action {
        key: "training-skip",
        long: "Pular desafio",
        short: "Pular",
        weight: Weight::Quiet,
        press: State::training_skip,
    };
    let success = s.training.feedback.as_ref().is_some_and(|f| f.success);
    match s.training.phase {
        Phase::Concealed | Phase::Evaluating => {
            vec![reveal("Revelar melhor lance"), skip]
        }
        Phase::Feedback if s.training.engine_error => vec![
            Action {
                key: "training-reevaluate",
                long: "Avaliar o mesmo lance novamente",
                short: "Reavaliar",
                weight: Weight::Primary,
                press: State::training_reevaluate,
            },
            reveal("Revelar melhor lance"),
            skip,
        ],
        Phase::Feedback if success => vec![next, reveal("Ver a linha do motor")],
        Phase::Feedback => {
            let mut list = Vec::with_capacity(3);
            if !s.training.terminal {
                list.push(Action {
                    key: "training-retry",
                    long: "Tentar de novo",
                    short: "Tentar",
                    weight: Weight::Primary,
                    press: State::training_retry,
                });
            }
            list.push(reveal("Revelar melhor lance"));
            list.push(skip);
            list
        }
        Phase::Revealed => vec![
            next,
            Action {
                key: "training-open-review",
                long: "Abrir na revisão",
                short: "Abrir",
                weight: Weight::Secondary,
                press: |s: &mut State| {
                    let index = s.training.index;
                    s.open_challenge_in_review(index);
                },
            },
        ],
        Phase::Gate | Phase::Inactive | Phase::Summary => Vec::new(),
    }
}

fn action_button(action: &Action, k: &Kit, stacked: bool) -> El {
    Button::new(if stacked { action.short } else { action.long })
        .variant(match action.weight {
            Weight::Primary => ButtonVariant::Submit,
            Weight::Secondary => ButtonVariant::Neutral,
            Weight::Quiet => ButtonVariant::Ghost,
        })
        .control_size(if stacked {
            ControlSize::Large
        } else {
            ControlSize::ExtraLarge
        })
        .build(k)
        .key(action.key)
        .label(action.long)
        .help(action.long)
        .min_h(36.0)
        .on_press(action.press)
}

fn controls(s: &State, k: &Kit, stacked: bool) -> El {
    let list = actions(s);
    if stacked {
        // In the stacked layout the board and panel share one short scroll
        // viewport. Short labels keep every control on a single pinned row at
        // 720x560, so the primary action and exit stay visible.
        return list
            .iter()
            .fold(
                row()
                    .key("training-controls")
                    .gap(8.0)
                    .flex_wrap()
                    .sticky_bottom(0.0)
                    .fill(k.c.bg_deep)
                    .px(8.0)
                    .py(4.0),
                |row_, action| row_.child(action_button(action, k, true)),
            )
            .children((s.training.phase == Phase::Revealed).then(|| line_navigation(s, k)));
    }
    // Docked: the primary action spans the pane; the rest share one row below.
    let (primary, rest): (Vec<_>, Vec<_>) = list.iter().partition(|a| a.weight == Weight::Primary);
    col()
        .key("training-controls")
        .gap(8.0)
        .w_full()
        .children(
            primary
                .into_iter()
                .map(|action| action_button(action, k, false).w_full()),
        )
        .children((!rest.is_empty()).then(|| {
            rest.into_iter()
                .fold(row().gap(8.0).w_full(), |row_, action| {
                    row_.child(action_button(action, k, false).grow(1.0).min_w(0.0))
                })
        }))
}

/// Player choice sits below the challenge: switching restarts the run, so it
/// is a setting rather than part of solving the position.
fn player_choice(s: &State, k: &Kit) -> El {
    col()
        .gap(6.0)
        .child(ui::label("Jogador treinado", 12.0, k.c.text_muted))
        .child(side_filter(s, k))
        .child(
            ui::label("Trocar o jogador reinicia o treino.", 11.0, k.c.text_faint)
                .wrap()
                .w_full(),
        )
}

fn panel_body(s: &State, k: &Kit, stacked: bool) -> El {
    col()
        .gap(14.0)
        .child(progress(s, k))
        .child(attempt_view(s, k, stacked))
        .child(ui::rule(k))
        .child(player_choice(s, k))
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
    .child(panel_body(s, k, stacked))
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
            .child(ui::label("Treino", 16.0, k.c.text_base).grow(1.0))
            .child(panel_toggle(s, k)),
    )
    .child(
        col()
            .key("training-panel-scroll")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(panel_body(s, k, false)),
    )
    .child(controls(s, k, false))
}

fn outcome_badge(outcome: Outcome, k: &Kit) -> El {
    let (label, variant) = match outcome {
        Outcome::Pending => ("Pendente", BadgeVariant::Subtle),
        Outcome::Skipped => ("Pulado", BadgeVariant::Neutral),
        Outcome::Revealed => ("Revelado", BadgeVariant::Warning),
        Outcome::Solved => ("Resolvido", BadgeVariant::Success),
    };
    Badge::new(label).variant(variant).build(k)
}

fn stat(label: &str, value: usize, color: rune::Color, k: &Kit) -> El {
    col()
        .gap(2.0)
        .grow(1.0)
        .min_w(0.0)
        .padding(12.0)
        .radius(k.radius.md)
        .fill(k.c.layer_01)
        .border(1.0, k.c.border_muted)
        .child(ui::label(value.to_string(), 22.0, color))
        .child(ui::label(label, 12.0, k.c.text_muted))
}

fn summary(s: &State, k: &Kit, stacked: bool) -> El {
    let counts = s.side_counts();
    let total = s.training.challenges.len();
    let sum = |slot: usize| counts[0][slot] + counts[1][slot];
    let solved = sum(3);
    let headline = match (solved, total) {
        (_, 0) => "Nenhum desafio neste treino.".to_owned(),
        (s, t) if s == t => format!("Você resolveu todos os {t} desafios."),
        (0, t) => format!("Nenhum dos {t} desafios foi resolvido desta vez."),
        (s, t) => format!("Você resolveu {s} de {t} desafios."),
    };
    // Per-side lines only for the sides that were actually trained.
    let sides = [("Brancas", 0), ("Pretas", 1)]
        .into_iter()
        .filter(|&(_, side)| counts[side].iter().sum::<usize>() > 0)
        .map(|(name, side)| {
            muted(
                format!(
                    "{name}: {} resolvidos · {} revelados · {} pulados",
                    counts[side][3], counts[side][2], counts[side][1]
                ),
                k,
            )
        });
    let mut list = col().gap(0.0).w_full();
    for (index, challenge) in s.training.challenges.iter().enumerate() {
        let outcome = s.training.outcome(index).unwrap_or_default();
        let side = side_label(challenge_side(&challenge.side));
        list = list.child(
            row()
                .key(format!("training-summary-row-{index}"))
                .gap(12.0)
                .center_y()
                .py(8.0)
                .w_full()
                .child(
                    col()
                        .gap(2.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(ui::label(
                            format!(
                                "{} {} · lance das {side}",
                                ply_prefix(challenge.ply),
                                challenge.played_san
                            ),
                            13.0,
                            k.c.text_base,
                        ))
                        .child(muted(
                            format!(
                                "Custou {:.0}% de chance de vitória",
                                challenge.win_pct_loss.clamp(0.0, 100.0)
                            ),
                            k,
                        )),
                )
                .child(outcome_badge(outcome, k))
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
    controls_row = controls_row
        .child(
            labelled_variant(
                "training-exit",
                "Concluir treino",
                k,
                ControlSize::ExtraLarge,
                true,
            )
            .on_press(State::exit_training),
        )
        .child(
            labelled_size(
                "training-restart",
                "Treinar de novo",
                k,
                ControlSize::ExtraLarge,
            )
            .on_press(State::start_training),
        );
    let card = col()
        .key("training-summary")
        .role("region")
        .label("Resultado do treino")
        .w_full()
        .max_w(720.0)
        .padding(20.0)
        .gap(16.0)
        .child(
            col()
                .gap(4.0)
                .child(ui::label("Resultado do treino", 20.0, k.c.text_base))
                .child(ui::label(headline, 14.0, k.c.text_muted).wrap().w_full())
                .children(sides),
        )
        .child(
            row()
                .gap(8.0)
                .w_full()
                .child(stat("Resolvidos", solved, k.c.success.fg, k))
                .child(stat("Revelados", sum(2), k.c.warning.fg, k))
                .child(stat("Pulados", sum(1) + sum(0), k.c.text_base, k)),
        )
        .child(ui::rule(k))
        .child(list)
        .child(controls_row);
    col().w_full().items_center().child(card)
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
                    ui::label(header_status(s, docked), 13.0, k.c.text_base)
                        .key("training-header-status")
                        .role("status")
                        .truncate()
                        .w_full(),
                ),
        )
        .children((!docked && !s.training.is_full_page()).then(|| panel_toggle(s, k)))
        .child(labelled("training-exit", "Sair do treino", k).on_press(State::exit_training));
    if s.training.is_full_page() {
        let body = if s.training.phase == Phase::Gate {
            col().padding(16.0).child(gate(s, k))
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
