//! Concealed "Find the Best Move" presentation built on the shared review board.

use super::{board, icons, player, review, ui};
use crate::{
    features::training::{Outcome, Phase, focus_identity_hint, side_label},
    layout::Layout,
    shortcuts::{ESC, SKIP, SOLUTION},
    state::{FrameAnalysis, State},
};
use engineroom_backend::review::{training::Grade, types::FocusSide};
use rune::{El, Icon, ScrollSpec, col, el, row};
use rune_kit::{
    Badge, BadgeVariant, Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit,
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
pub fn docked_sidebar(s: &State, k: &Kit) -> El {
    review::docked_pane(
        s,
        k,
        "training-sidebar-pane",
        "training-sidebar-grip",
        "Redimensionar painel de treino",
        "training-focus-board",
        docked_inspector(s, k),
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

/// What the header adds to the players: how the challenge goes while no panel
/// says it, and which challenge it is while the compact one does.
fn header_status(s: &State, docked: bool) -> String {
    if s.training.is_full_page() || docked {
        return "Treino".into();
    }
    if s.review_sidebar.is_open() {
        return position_in_run(s);
    }
    match s.training.phase {
        Phase::Concealed => format!("{SOLUTION} revela · {SKIP} pula · {ESC} sai"),
        Phase::Evaluating => "Avaliando seu lance…".into(),
        Phase::Feedback => feedback_title(s).into(),
        Phase::Revealed => best_move(s),
        Phase::Gate | Phase::Inactive | Phase::Summary => "Treino".into(),
    }
}

fn position_in_run(s: &State) -> String {
    format!(
        "Desafio {} de {}",
        s.training.index + 1,
        s.training.challenges.len()
    )
}

fn best_move(s: &State) -> String {
    format!(
        "Melhor lance: {}",
        s.training.best_san.as_deref().unwrap_or("—")
    )
}

fn labelled_size(key: &str, title: &str, k: &Kit, size: ControlSize) -> El {
    ui::action(key, Button::new(title).control_size(size), k)
        .label(title)
        .min_h(36.0)
}

fn exit_button(title: &str, size: ControlSize, variant: ButtonVariant, k: &Kit) -> El {
    ui::action(
        "training-exit",
        ui::escape_button(title).variant(variant).control_size(size),
        k,
    )
    .label(title)
    .min_h(36.)
    .on_press(State::exit_training)
}

fn labelled(key: &str, title: &str, k: &Kit) -> El {
    labelled_size(key, title, k, ControlSize::ExtraLarge)
}

/// Explicit White/Black selector showing the actual player names. A flip never
/// changes the player once identity is inferred or explicitly chosen.
fn side_filter(s: &State, k: &Kit) -> El {
    player::selector(s.data(), k, "training-side-filter", "Escolher jogador")
}

fn gate(s: &State, k: &Kit) -> El {
    let focus = s.focus();
    let selected = side_label(focus.side);
    let other = side_label(focus.side.opposite());
    let alternate = s.data().training_count(focus.side.opposite());
    // An incomplete review has no training for either side. Only offer the
    // opposite side when it actually has eligible challenges.
    let opposite = (alternate > 0).then(|| {
        labelled(
            "training-opposite-side",
            &format!("Treinar lances das {other} ({alternate})"),
            k,
        )
        .on_press(State::start_training_opposite)
    });
    ui::card(
        col()
            .w_full()
            .gap(12.0)
            .child(ui::card_title("Treino indisponível", k))
            .child(ui::note(
                s.training
                    .message
                    .as_deref()
                    .unwrap_or("Não foi possível iniciar o treino."),
                k,
            ))
            .child(ui::note(
                format!(
                    "Jogador selecionado: {selected}{}.",
                    focus_identity_hint(&focus)
                ),
                k,
            ))
            .child(
                row()
                    .flex_wrap()
                    .gap(8.0)
                    .children(opposite)
                    .child(exit_button(
                        "Voltar à revisão",
                        ControlSize::ExtraLarge,
                        ButtonVariant::Neutral,
                        k,
                    )),
            ),
        k,
    )
    .key("training-gate")
    .role("alert")
}

/// Side to move in a challenge, from its FEN letter.
fn challenge_side(side: &str) -> FocusSide {
    if side == "b" {
        FocusSide::Black
    } else {
        FocusSide::White
    }
}

/// `status` names the position under the board, where no panel does it.
fn board_area(
    s: &State,
    k: &Kit,
    size: f32,
    compact: bool,
    status: bool,
    frame: &FrameAnalysis<'_>,
) -> El {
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
            size,
        ))
        .child(board::view(s, k, size, frame))
        .child(board::player(
            bottom.0,
            bottom.1,
            s.avatar(if flipped { 1 } else { 0 }),
            &game.ratings[if flipped { 1 } else { 0 }],
            k,
            size,
        ))
        .children(status.then(|| {
            ui::label(
                format!("{} · lance {move_number} das {side}", position_in_run(s)),
                12.0,
                k.c.text_muted,
            )
            .key("training-status")
            .role("status")
        }))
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

fn solved(s: &State) -> usize {
    (0..s.training.challenges.len())
        .filter(|&i| s.training.outcome(i) == Some(Outcome::Solved))
        .count()
}

/// One segment per challenge, coloured by its recorded outcome, so progress
/// and past results stay visible during the whole run.
fn progress_bar(s: &State, k: &Kit) -> El {
    let current = s.training.index;
    let segments = (0..s.training.challenges.len()).map(|index| {
        let fill = match s.training.outcome(index).unwrap_or_default() {
            Outcome::Solved => k.c.success.fg,
            Outcome::Revealed => k.c.warning.fg,
            Outcome::Skipped => k.c.text_faint,
            Outcome::Pending if index == current => k.c.text_base,
            Outcome::Pending => k.c.layer_03,
        };
        el().key(format!("training-progress-{index}"))
            .h(4.0)
            .grow(1.0)
            .radius(2.0)
            .fill(fill)
            .a11y_hidden()
    });
    row()
        .key("training-progress")
        .role("group")
        .label(format!(
            "{}, {}",
            position_in_run(s),
            counted(solved(s), "resolvido")
        ))
        .gap(4.0)
        .w_full()
        .children(segments)
}

fn progress(s: &State, k: &Kit) -> El {
    col()
        .gap(6.0)
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(ui::label(position_in_run(s), 13.0, k.c.text_base).grow(1.0))
                .child(ui::label(
                    counted(solved(s), "resolvido"),
                    12.0,
                    k.c.text_muted,
                )),
        )
        .child(progress_bar(s, k))
}

/// How the challenge goes, in one glance. The compact layout pins it over the
/// controls, so an answer never waits for a scroll.
fn verdict(s: &State, k: &Kit) -> El {
    let challenge = s.training.challenge();
    let side = challenge.map_or(s.focus().side, |c| challenge_side(&c.side));
    let title = |text: &str| ui::notice_title(text, k);
    let mark =
        |glyph: &'static Icon, tone: ui::Tone| rune::icon(glyph, 18.0).color(tone.ink(k)).inert();
    let notice = |tone, mark, title, detail: Option<String>| {
        ui::notice(
            tone,
            mark,
            title,
            detail.map(|text| ui::note(text, k).key("training-verdict-detail")),
            k,
        )
    };
    match s.training.phase {
        Phase::Concealed => notice(
            ui::Tone::Neutral,
            side_swatch(side, k),
            title("Encontre o melhor lance"),
            Some(format!("Sua vez · {}", side_label(side))),
        )
        .key("training-prompt"),
        Phase::Evaluating => notice(
            ui::Tone::Neutral,
            side_swatch(side, k),
            ui::analysis_label(
                "Avaliando seu lance…",
                rune::TextStyle::new(14.0, 600.0),
                s,
                k,
            ),
            Some(s.training.attempt_san.as_deref().map_or_else(
                || "Aguardando o motor.".to_owned(),
                |san| format!("Sua tentativa: {san}"),
            )),
        )
        .key("training-evaluating")
        .role("status"),
        Phase::Feedback => {
            let feedback = s.training.feedback.as_ref();
            let success = feedback.is_some_and(|f| f.success);
            let close = feedback.is_some_and(|f| f.grade == Grade::Improvement);
            let (tone, glyph) = if success {
                (ui::Tone::Success, &icons::CHECK)
            } else if s.training.engine_error || close {
                (ui::Tone::Warning, &icons::RETURN)
            } else {
                (ui::Tone::Danger, &icons::CLOSE)
            };
            notice(
                tone,
                mark(glyph, tone),
                title(feedback_title(s)),
                Some(feedback.map_or_else(
                    || "Sem resposta do motor.".to_owned(),
                    |f| f.message.clone(),
                )),
            )
            .key("training-feedback")
            .role(if success { "status" } else { "alert" })
        }
        Phase::Revealed => notice(
            ui::Tone::Success,
            mark(&icons::STAR, ui::Tone::Success),
            title(&best_move(s)),
            Some(format!(
                "Linha: {}",
                s.training.pv_san.as_deref().unwrap_or("—")
            )),
        )
        .key("training-revealed")
        .role("status")
        .label("Solução revelada"),
        Phase::Gate | Phase::Inactive | Phase::Summary => el(),
    }
}

/// What stands behind the verdict: the game's move, the attempt and the line.
/// `stacked` leaves the line stepper to the pinned controls.
fn details(s: &State, k: &Kit, stacked: bool) -> El {
    let challenge = s.training.challenge();
    let list = col().gap(8.0).w_full();
    let fact = |caption: &str, value: String, color| {
        row()
            .gap(12.0)
            .center_y()
            .child(ui::label(caption, 13.0, k.c.text_muted).grow(1.0))
            .child(ui::mono(value, 13.0, color))
    };
    let attempt = s.training.attempt_san.as_deref();
    match s.training.phase {
        Phase::Concealed => list
            .key("training-context")
            .children(challenge.map(|c| {
                ui::note(
                    format!(
                        "Na partida, {} {} custou {:.0}% de chance de vitória.",
                        ply_prefix(c.ply),
                        c.played_san,
                        c.win_pct_loss.clamp(0.0, 100.0)
                    ),
                    k,
                )
                .key("training-mistake")
            }))
            .children(
                s.training
                    .preceding_san
                    .as_deref()
                    .zip(challenge)
                    .map(|(san, c)| {
                        ui::note(
                            format!(
                                "Lance anterior: {} {san}",
                                ply_prefix(c.ply.saturating_sub(1).max(1))
                            ),
                            k,
                        )
                    }),
            )
            .child(ui::note(
                format!("Clique na peça e depois na casa de destino. {SOLUTION} revela, {SKIP} pula e {ESC} sai."),
                k,
            )),
        Phase::Feedback => list
            .key("training-attempt")
            .child(ui::note(
                attempt.map_or_else(
                    || "Tentativa".to_owned(),
                    |san| format!("Sua tentativa: {san}"),
                ),
                k,
            ))
            .children(s.training.engine_error.then(|| {
                ui::note(
                    "Seu lance continua no tabuleiro. Você pode avaliar o mesmo lance novamente.",
                    k,
                )
            })),
        Phase::Revealed => {
            let strong = s.training.feedback.as_ref().is_some_and(|f| f.success);
            list.key("training-comparison")
                .children((!stacked).then(|| row().child(line_navigation(s, k))))
                .child(fact(
                    "Na partida",
                    challenge.map_or_else(|| "—".to_owned(), |c| c.played_san.clone()),
                    k.c.text_base,
                ))
                .child(fact(
                    "Sua tentativa",
                    attempt.unwrap_or("—").to_owned(),
                    if strong {
                        k.c.success.fg
                    } else {
                        k.c.text_muted
                    },
                ))
                .children(strong.then(|| {
                    ui::note(
                        "Você encontrou uma alternativa tão forte quanto a melhor.",
                        k,
                    )
                }))
        }
        Phase::Evaluating | Phase::Gate | Phase::Inactive | Phase::Summary => list,
    }
}

/// Stepper over the revealed line, shaped like the review's move navigation.
fn line_navigation(s: &State, k: &Kit) -> El {
    let cursor = s.training.pv_cursor;
    let last = s.training.pv_positions.len().saturating_sub(1);
    let step = |key: &str, name: &str, shortcut, glyph, disabled, action: fn(&mut State)| {
        ui::step_button(key, name, Some(shortcut), glyph, disabled, k).on_press(action)
    };
    ui::stepper("training-pv-controls", "Navegar pela linha recomendada", k)
        .child(step(
            "training-pv-reset",
            "Início da linha",
            "Home",
            &review::FIRST,
            cursor == 0,
            State::training_pv_reset,
        ))
        .child(step(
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
        .child(step(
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
    let button = Button::new(if stacked { action.short } else { action.long });
    let button = match action.key {
        "training-next" => button.shortcut(crate::shortcuts::NEXT),
        "training-reveal" => button.shortcut(SOLUTION),
        "training-skip" => button.shortcut(SKIP),
        _ => button,
    }
    .variant(match action.weight {
        Weight::Primary => ButtonVariant::Submit,
        Weight::Secondary => ButtonVariant::Neutral,
        Weight::Quiet => ButtonVariant::Ghost,
    })
    .control_size(if stacked {
        ControlSize::Large
    } else {
        ControlSize::ExtraLarge
    });
    ui::action(action.key, button, k)
        .label(action.long)
        .help(action.long)
        .min_h(36.0)
        .on_press(action.press)
}

fn controls(s: &State, k: &Kit, stacked: bool) -> El {
    let list = actions(s);
    if stacked {
        // Short labels keep every control on a single row at 720x560, under
        // the verdict and clear of what the shared viewport scrolls.
        let buttons = list.iter().fold(
            row().key("training-controls").gap(8.0).flex_wrap(),
            |row_, action| row_.child(action_button(action, k, true)),
        );
        return ui::foot(k)
            .key("training-foot")
            .px(16.0)
            .pt(4.0)
            .child(verdict(s, k))
            .child(
                buttons
                    .children((s.training.phase == Phase::Revealed).then(|| line_navigation(s, k))),
            );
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
            ui::label("Trocar o jogador reinicia o treino.", 12.0, k.c.text_muted)
                .wrap()
                .w_full(),
        )
}

fn panel_body(s: &State, k: &Kit, stacked: bool) -> El {
    col()
        .gap(14.0)
        .children((!stacked).then(|| progress(s, k)))
        .children((!stacked).then(|| verdict(s, k)))
        .child(details(s, k, stacked))
        .child(ui::rule(k))
        .child(player_choice(s, k))
}

/// The compact panel shares the board's scroll viewport, so it must not open a
/// nested one. Its verdict and controls stand below that viewport.
fn panel(s: &State, k: &Kit) -> El {
    review::inspector_surface(
        "training-panel",
        "Desafio de treino",
        "training-focus-board",
    )
    .child(panel_body(s, k, true))
}

/// Docked panel: independent scroll, a toggle row at the top and pinned controls.
fn docked_inspector(s: &State, k: &Kit) -> El {
    review::inspector_surface(
        "training-panel",
        "Desafio de treino",
        "training-focus-board",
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
        // The run is over: what was never answered counts as skipped.
        Outcome::Pending | Outcome::Skipped => ("Pulado", BadgeVariant::Neutral),
        Outcome::Revealed => ("Revelado", BadgeVariant::Warning),
        Outcome::Solved => ("Resolvido", BadgeVariant::Success),
    };
    Badge::new(label)
        .variant(variant)
        .build(k)
        .radius(ui::RADIUS_DETAIL)
}

/// `1 resolvido`, `2 resolvidos`: Portuguese also takes the plural for zero.
fn counted(count: usize, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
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
            ui::note(
                format!(
                    "{name}: {} · {} · {}",
                    counted(counts[side][3], "resolvido"),
                    counted(counts[side][2], "revelado"),
                    counted(counts[side][1] + counts[side][0], "pulado")
                ),
                k,
            )
        });
    let mut list = ui::list(k);
    for (index, challenge) in s.training.challenges.iter().enumerate() {
        let outcome = s.training.outcome(index).unwrap_or_default();
        let side = side_label(challenge_side(&challenge.side));
        list = list.child(
            ui::list_row(row(), false, k)
                .key(format!("training-summary-row-{index}"))
                .gap(12.0)
                .center_y()
                .px(12.0)
                .py(8.0)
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
                        .child(ui::note(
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
    let controls_row = row()
        .key("training-controls")
        .gap(8.0)
        .flex_wrap()
        .child(exit_button(
            "Concluir treino",
            ControlSize::ExtraLarge,
            ButtonVariant::Submit,
            k,
        ))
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
                .child(ui::heading("Resultado do treino", k).role("heading"))
                .child(ui::label(headline, 14.0, k.c.text_muted).wrap().w_full())
                .children(sides),
        )
        .child(
            row().gap(8.0).w_full().children(
                [
                    ("Resolvidos", solved, k.c.success.fg),
                    ("Revelados", sum(2), k.c.warning.fg),
                    ("Pulados", sum(1) + sum(0), k.c.text_base),
                ]
                .map(|(name, value, color)| {
                    // A color says something happened; none did at zero.
                    let color = if value == 0 { k.c.text_muted } else { color };
                    ui::group(ui::metric(name, value.to_string(), color, k), k)
                        .key(format!("training-summary-tally-{name}"))
                        .grow(1.0)
                        .w(0.0)
                        .padding(12.0)
                }),
            ),
        )
        .child(list)
        .child(if stacked {
            ui::foot(k).sticky_bottom(0.0).child(controls_row)
        } else {
            controls_row
        });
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
    let actions = row()
        .key("header-actions")
        .gap(8.0)
        .center_y()
        .children((!docked && !s.training.is_full_page()).then(|| panel_toggle(s, k)))
        .child(exit_button(
            "Sair do treino",
            ControlSize::Large,
            ButtonVariant::Neutral,
            k,
        ));
    let header = ui::bar_with(
        review::players_title(
            s,
            ui::label(header_status(s, docked), 12.0, k.c.text_muted)
                .key("training-header-status")
                .role("status"),
            None,
            k,
        ),
        Some(actions),
    )
    .key("training-header");
    if s.training.is_full_page() {
        let body = if s.training.phase == Phase::Gate {
            col()
                .w_full()
                .items_center()
                .padding(layout.padding())
                .child(gate(s, k).max_w(ui::COLUMN))
        } else {
            summary(s, k, layout.stacked_review())
        };
        return col().grow(1.0).min_h(0.0).w_full().child(header).child(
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
    let stacked = layout.stacked_review();
    // One step smaller where the verdict may need two lines under the board.
    let size = layout.board_size()
        - if stacked && layout.compact_height() {
            8.0
        } else {
            0.0
        };
    let compact = stacked && s.review_sidebar.is_open();
    let board = board_area(s, k, size, layout.compact_height(), !compact, frame);
    let body = if compact {
        // Compact: one shared scroll, no nested viewport, pinned controls.
        col()
            .key("training-scroll")
            .scroll_edge_fade(20.0)
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(board)
            .child(panel(s, k))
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
        // Kept while the panel is hidden, so the board never moves.
        .children(stacked.then(|| row().px(16.0).pb(6.0).child(progress_bar(s, k))))
        .child(body)
        .children(compact.then(|| controls(s, k, true)))
}
