//! Accuracy, phase breakdown and classification counts from the analyzed game.
use super::{player, review_feedback, review_graph, ui};
use crate::{
    features::training::side_label,
    review_data::CLASSES,
    state::{ReviewData, State},
};
use engineroom_backend::review::types::FocusSide;
use rune::{Color, El, col, el, row};
use rune_kit::Kit;
use shakmaty::Position;

fn training_card(data: &ReviewData, k: &Kit) -> El {
    let focus = data.focus;
    let count = data.training_count(focus.side);
    let game = &data.game;
    let selected = if focus.side == FocusSide::White {
        &game.white
    } else {
        &game.black
    };
    let card = col()
        .key("training-card")
        .gap(10.0)
        .child(
            ui::label(
                if count > 0 {
                    format!(
                        "Volte às {count} posições em que {selected} ({}) mais perdeu vantagem e encontre o melhor lance em cada uma.",
                        side_label(focus.side),
                    )
                } else {
                    "Volte às posições em que um jogador errou e encontre o melhor lance.".to_owned()
                },
                13.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full(),
        )
        .child(player::selector(
            data,
            k,
            "summary-player",
            "Trocar jogador",
        ))
        .child(player::training_entry(
            data,
            k,
            "summary-training",
            "summary-training-opposite",
        ));
    ui::section("Aprenda com os erros", card, k)
}

pub fn view(s: &State, k: &Kit) -> El {
    let data = s.data();
    if let Some(result) = data.result() {
        let mut counts = col().gap(8.0);
        let totals = classification_counts(&result.moves);
        for (index, class) in CLASSES.into_iter().enumerate() {
            counts = counts.child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(review_feedback::badge(class))
                    .child(ui::label(class.label(), 13.0, k.c.text_base).grow(1.0))
                    .child(ui::mono(
                        format!("{} / {}", totals[index][0], totals[index][1]),
                        13.0,
                        k.c.text_base,
                    )),
            );
        }
        return col()
            .gap(16.0)
            .child(accuracy(result.accuracy.white, result.accuracy.black, k))
            .child(review_graph::chart(
                review_graph::Chart {
                    positions: &result.positions,
                    count: data.game.moves.len(),
                    ply: data.ply,
                    turn: data.game.positions()[data.ply].turn(),
                    dark: s.preferences.appearance == crate::state::Appearance::Dark,
                },
                k,
            ))
            .child(training_card(data, k))
            .child(ui::section(
                "Qualidade dos lances · Brancas / Pretas",
                counts,
                k,
            ))
            .child(ui::label(
                format!("{} lances analisados", result.moves.len()),
                13.0,
                k.c.text_muted,
            ));
    }
    ui::empty_state(
        "Sem resumo ainda",
        Some("Leve a partida à análise para ver o resumo."),
        None,
        Some(&super::icons::REVIEW),
        k,
    )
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

fn accuracy(white: f64, black: f64, k: &Kit) -> El {
    let panel = |label: &str, value: f64, marker: Color| {
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .padding(16.0)
            .radius(12.0)
            .fill(k.c.bg_base)
            .border(1.0, k.c.border_base)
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
                    .child(ui::label(label, 12.0, k.c.text_muted)),
            )
            .child(ui::label(format!("{value:.1}%"), 24.0, k.c.text_base))
    };
    col()
        .gap(10.0)
        .w_full()
        .child(ui::section_title("Acurácia", k))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(panel("Brancas", white, Color::WHITE))
                .child(panel("Pretas", black, Color::BLACK)),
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
