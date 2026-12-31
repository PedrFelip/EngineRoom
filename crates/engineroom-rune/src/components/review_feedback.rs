//! Classification badges and the verdict on the visible move.
use super::{review_graph, ui};
use crate::{
    features::training::side_label,
    review_data::Classification,
    state::{FrameAnalysis, ReviewTab, State},
};
use rune::{Color, El, col, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};
pub fn badge(class: Classification) -> El {
    // One glyph size for every classification: the star/check icons and the
    // textual grades must read as peers inside the same compact badge.
    let glyph = match class {
        Classification::Best => {
            icon(&super::icons::STAR, ui::icon_size::INLINE).color(Color::BLACK)
        }
        Classification::Good => {
            icon(&super::icons::CHECK, ui::icon_size::INLINE).color(Color::BLACK)
        }
        _ => ui::mono(class.glyph(), ui::icon_size::INLINE, Color::BLACK),
    };
    row()
        .role("img")
        .label_static(class.label())
        .help(class.label())
        .size(22.0, 22.0)
        .radius(ui::RADIUS_DETAIL)
        .center()
        .fill(class.color())
        .child(glyph.a11y_hidden())
}

/// What the visible move was, in words.
fn verdict(name: &str, class: Classification) -> String {
    match class {
        Classification::Book => format!("{name} é lance de livro"),
        Classification::Best => format!("{name} é o melhor lance"),
        Classification::Excellent => format!("{name} é excelente"),
        Classification::Good => format!("{name} é um bom lance"),
        Classification::Inaccuracy => format!("{name} é uma imprecisão"),
        Classification::Mistake => format!("{name} é um erro"),
        Classification::Blunder => format!("{name} é um blunder"),
    }
}

/// SAN of the move that led to the visible position.
fn move_name(s: &State) -> Option<&str> {
    let mainline = |ply: usize| s.game().moves.get(ply.checked_sub(1)?).map(String::as_str);
    match s.active_variation() {
        Some(i) => match s.variations()[i].cursor {
            0 => mainline(s.variations()[i].root_ply),
            cursor => Some(s.variations().node(i, cursor).san.as_str()),
        },
        None => mainline(s.ply()),
    }
}

/// Why the visible move has no verdict yet.
fn pending(s: &State) -> &'static str {
    if s.displayed_ply() == 0 {
        "Escolha um lance ou explore uma alternativa."
    } else if !s.preferences.feedback {
        "O feedback dos lances está desligado."
    } else if s.live_error().is_some() {
        "Feedback indisponível para esta posição."
    } else if s.active_variation().is_some() && !s.preferences.live_engine {
        "Ligue a análise no menu para avaliar este lance."
    } else if s.active_variation().is_some() && s.review.playing {
        "O feedback aparece quando a linha para."
    } else if s.active_variation().is_some() && s.live_running() {
        "Analisando o lance…"
    } else {
        "Feedback ainda não disponível."
    }
}

struct Verdict {
    class: Option<Classification>,
    title: String,
    detail: String,
    /// The visible move has a better alternative to show.
    better: Option<String>,
}

fn read(s: &State, frame: &FrameAnalysis<'_>) -> Verdict {
    let name = move_name(s);
    let class = frame.classification().filter(|_| name.is_some());
    let Some((name, class)) = name.zip(class) else {
        return Verdict {
            class: None,
            title: name.map_or_else(|| "Posição inicial".into(), str::to_owned),
            detail: pending(s).into(),
            better: None,
        };
    };
    let better = (s.active_variation().is_none()
        && !matches!(class, Classification::Book | Classification::Best))
    .then(|| s.better_move(s.ply()))
    .flatten()
    .map(|(_, san)| san);
    let detail = match &better {
        Some(best) => {
            let loss = s
                .ply()
                .checked_sub(1)
                .and_then(|index| s.real_result().as_ref()?.moves.get(index))
                .map_or(0.0, |m| m.cp_loss);
            // A lost mate is worth thousands of centipawns: no number helps.
            if (5.0..1000.0).contains(&loss) {
                format!("O melhor era {best}. Custou {:.2} peões.", loss / 100.0)
            } else {
                format!("O melhor era {best}.")
            }
        }
        None => {
            let evaluation = review_graph::evaluation_with(s, frame);
            match evaluation.score_value() {
                Some(score) => format!("{} · {score}", evaluation.visible_status()),
                None => evaluation.accessible_label(),
            }
        }
    };
    Verdict {
        class: Some(class),
        title: verdict(name, class),
        detail,
        better,
    }
}

/// The visible move's card: verdict, better move and where to go next. Its
/// rows are always present, so stepping through the game never moves the list.
pub fn card(s: &State, k: &Kit, frame: &FrameAnalysis<'_>) -> El {
    let verdict = read(s, frame);
    let action = |key: &str, title: &str, variant| {
        ui::action(
            key,
            Button::new(title)
                .variant(variant)
                .control_size(ControlSize::Large),
            k,
        )
    };
    let mut actions = row().key("verdict-actions").gap(8.0).h(32.0).center_y();
    if s.active_variation().is_some() {
        actions = actions.child(
            ui::action(
                "card-return",
                ui::escape_button("Voltar à partida")
                    .variant(ButtonVariant::Submit)
                    .control_size(ControlSize::Large),
                k,
            )
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                s.return_to_game();
                crate::reveal_move(s, tx);
            }),
        );
    } else {
        if verdict.better.is_some() {
            actions = actions.child(
                action("show-better", "Ver o melhor", ButtonVariant::Submit).on_press(
                    |s: &mut State, tx: &mut rune::Tx| {
                        s.show_better_move();
                        crate::reveal_move(s, tx);
                    },
                ),
            );
        }
        if s.has_critical() {
            let side = side_label(s.focus().side);
            actions = actions.child(
                action("next-mistake", "Próximo erro", ButtonVariant::Neutral)
                    .label(format!("Próximo erro das {side}"))
                    .help(format!("Próximo erro das {side}"))
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        s.cycle_critical();
                        crate::reveal_move(s, tx);
                    }),
            );
        }
    }
    let fill = verdict
        .class
        .map_or(rune::Color::TRANSPARENT, |class| class.color().alpha(0.13));
    col()
        .key(if verdict.class.is_some() {
            "move-feedback"
        } else {
            "move-status"
        })
        .w_full()
        .gap(10.0)
        .px(if verdict.class.is_some() { 12.0 } else { 4.0 })
        .py(12.0)
        .radius(k.radius.lg)
        .fill(fill)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .children(verdict.class.map(badge))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            rune::text(verdict.title)
                                .font(k.ty.ui_medium)
                                .color(k.c.text_base)
                                .truncate()
                                .w_full(),
                        )
                        .child(
                            ui::label(verdict.detail, 12.0, k.c.text_muted)
                                .truncate()
                                .w_full(),
                        ),
                ),
        )
        .child(actions)
}

/// One-line verdict under the board while the panel is hidden; opens Lances.
pub fn strip(s: &State, k: &Kit, width: f32, frame: &FrameAnalysis<'_>) -> El {
    let verdict = read(s, frame);
    let text = match &verdict.better {
        Some(best) => format!("{} · melhor: {best}", verdict.title),
        None if verdict.class.is_some() => verdict.title,
        None => verdict.detail,
    };
    k.interactive(row())
        .key("verdict-strip")
        .role("button")
        .focusable(true)
        .label(format!("{text}. Abrir lances"))
        .help("Abrir lances")
        .w(width)
        .h(32.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(k.radius.md)
        .fill(
            verdict
                .class
                .map_or(k.c.layer_01, |class| class.color().alpha(0.13)),
        )
        .children(verdict.class.map(badge))
        .child(
            ui::label(text, 13.0, k.c.text_base)
                .truncate()
                .grow(1.0)
                .min_w(0.0)
                .a11y_hidden(),
        )
        .child(
            icon(&super::icons::RIGHT, ui::icon_size::ACTION)
                .color(k.c.text_muted)
                .a11y_hidden(),
        )
        .on_press(|s: &mut State, tx: &mut rune::Tx| {
            if !s.review_sidebar.is_open() {
                s.review_sidebar.toggle();
            }
            s.set_review_tab(ReviewTab::Moves);
            s.set_compact_panel(true);
            crate::reveal_move(s, tx);
        })
}
