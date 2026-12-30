//! The analyzed game as a whole: accuracy, graph, move quality and training.
use super::{player, review_feedback, review_graph, ui};
use crate::{
    review_data::CLASSES,
    state::{ReviewData, State},
};
use engineroom_backend::review::types::FocusSide;
use rune::{Color, El, col, el, row};
use rune_kit::Kit;

fn training_card(data: &ReviewData, k: &Kit) -> El {
    let card = col()
        .key("learning-card")
        .gap(12.0)
        .child(player::selector(
            data,
            k,
            "summary-player",
            "Escolher jogador",
        ))
        .child(player::training_entry(
            data,
            k,
            "start-training",
            "start-training-opposite",
        ));
    ui::section("Aprenda com os erros", card, k)
}

pub fn view(s: &State, k: &Kit, width: f32) -> El {
    let data = s.data();
    if let Some(result) = data.result() {
        return col()
            .gap(20.0)
            .child(accuracy(
                data,
                result.accuracy.white,
                result.accuracy.black,
                k,
            ))
            .children(review_graph::timeline(s, [width, 108.0], true, k))
            .child(quality(&classification_counts(&result.moves), k))
            .child(training_card(data, k));
    }
    if data.real_progress.is_some() {
        return col()
            .gap(12.0)
            .children(review_graph::timeline(s, [width, 108.0], false, k))
            .child(
                ui::label(
                    "Acurácia e qualidade dos lances aparecem quando a análise terminar.",
                    13.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            );
    }
    ui::empty_state(
        "Sem resumo ainda",
        Some("O resumo aparece quando a análise termina."),
        None,
        Some(&super::icons::REVIEW),
        k,
    )
}

/// Longest bar of the move quality table.
const BAR: f32 = 48.0;

/// Move quality mirrored around its categories: White's counts on the left,
/// Black's on the right. Each count leads to the next move it stands for.
fn quality(totals: &[[usize; 2]; 7], k: &Kit) -> El {
    let most = totals.iter().flatten().copied().max().unwrap_or(0).max(1);
    let mut rows = col()
        .key("move-quality")
        .role("group")
        .label("Qualidade dos lances")
        .w_full()
        .gap(2.0);
    for (index, class) in CLASSES.into_iter().enumerate() {
        let half = |side: FocusSide| {
            let white = side == FocusSide::White;
            let count = totals[index][usize::from(!white)];
            let number = ui::mono(
                count.to_string(),
                13.0,
                if count > 0 {
                    k.c.text_base
                } else {
                    k.c.text_muted
                },
            );
            let bar = el()
                .w(BAR * count as f32 / most as f32)
                .h(6.0)
                .radius(3.0)
                .fill(class.color());
            let cell = if count > 0 {
                k.interactive(row())
                    .role("button")
                    .focusable(true)
                    .help("Ir ao próximo")
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.show_class(class, side);
                        crate::reveal_move(s, tx);
                    })
            } else {
                row()
            };
            let cell = cell
                .key(format!("quality-{index}-{}", if white { "w" } else { "b" }))
                .label(format!(
                    "{}, {}: {count}",
                    class.label(),
                    if white { "brancas" } else { "pretas" }
                ))
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .h(30.0)
                .px(6.0)
                .gap(8.0)
                .center_y()
                .radius(k.radius.md);
            if white {
                cell.child(number).child(el().grow(1.0)).child(bar)
            } else {
                cell.child(bar).child(el().grow(1.0)).child(number)
            }
        };
        rows = rows.child(
            row()
                .w_full()
                .center_y()
                .child(half(FocusSide::White))
                .child(
                    row()
                        .w(112.0)
                        .gap(8.0)
                        .center_y()
                        .child(review_feedback::badge(class).a11y_hidden())
                        .child(ui::label(class.label(), 13.0, k.c.text_base).a11y_hidden()),
                )
                .child(half(FocusSide::Black)),
        );
    }
    rows
}

fn classification_counts(
    moves: &[engineroom_backend::review::types::MoveAnalysis],
) -> [[usize; 2]; 7] {
    let mut counts = [[0; 2]; 7];
    for played in moves {
        let class = crate::state::display_classification(played.classification);
        let side = match played.played.color.as_str() {
            "w" => 0,
            "b" => 1,
            _ => continue,
        };
        if let Some(index) = CLASSES.iter().position(|&candidate| candidate == class) {
            counts[index][side] += 1;
        }
    }
    counts
}

/// Both accuracies at a glance, White on the left as in the table below.
fn accuracy(data: &ReviewData, white: f64, black: f64, k: &Kit) -> El {
    let panel = |side: &str, name: &str, value: f64, marker: Color| {
        col()
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .gap(4.0)
            .padding(14.0)
            .radius(k.radius.lg)
            .fill(k.c.layer_01)
            .child(
                row()
                    .center_y()
                    .gap(7.0)
                    .child(
                        el().size(9.0, 9.0)
                            .radius(5.0)
                            .fill(marker)
                            .border(1.0, k.c.border_strong)
                            .a11y_hidden(),
                    )
                    .child(ui::label(side, 12.0, k.c.text_muted)),
            )
            .child(
                rune::text(format!("{value:.1}%"))
                    .font(rune::TextStyle::new(28.0, 600.0))
                    .color(k.c.text_base)
                    .label(format!("Acurácia: {value:.1}%")),
            )
            .child(ui::label(name, 12.0, k.c.text_muted).truncate().w_full())
    };
    col()
        .gap(10.0)
        .w_full()
        .child(ui::section_title("Acurácia", k))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(panel("Brancas", &data.game.white, white, Color::WHITE))
                .child(panel("Pretas", &data.game.black, black, Color::BLACK)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_each_move_by_class_and_side() {
        let result = crate::fixtures::result();
        let counts = classification_counts(&result.moves);
        for (index, class) in CLASSES.into_iter().enumerate() {
            for (side, color) in ["w", "b"].into_iter().enumerate() {
                let expected = result
                    .moves
                    .iter()
                    .filter(|m| {
                        m.played.color == color
                            && crate::state::display_classification(m.classification) == class
                    })
                    .count();
                assert_eq!(counts[index][side], expected);
            }
        }
    }
}
