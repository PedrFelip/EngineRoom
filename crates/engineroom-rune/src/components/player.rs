//! Shared player selector and training entry controls for the review panels.
use super::ui;
use crate::{
    features::training::{cta_label, side_label},
    state::{ReviewData, State},
};
use engineroom_backend::review::types::FocusSide;
use rune::{El, col};
use rune_kit::{Kit, SegmentedControl};

/// White/Black selector bound to the shared learning focus.
///
/// The review-summary card and the training panel render this control, and the
/// Lances panel its [`side_selector`] form, so choosing a player updates the
/// same persisted state and stays in sync across every entry point.
pub(crate) fn selector(data: &ReviewData, k: &Kit, key: &'static str, label: &'static str) -> El {
    let white = format!("Brancas · {}", data.game.white);
    let black = format!("Pretas · {}", data.game.black);
    side_control(data, k, key, label, [&white, &black])
}

/// [`selector`] without player names, for panels beside the named board.
pub(crate) fn side_selector(
    data: &ReviewData,
    k: &Kit,
    key: &'static str,
    label: &'static str,
) -> El {
    side_control(data, k, key, label, ["Brancas", "Pretas"])
}

fn side_control(
    data: &ReviewData,
    k: &Kit,
    key: &'static str,
    label: &'static str,
    names: [&str; 2],
) -> El {
    let selected = match data.focus.side {
        FocusSide::White => 0,
        FocusSide::Black => 1,
    };
    SegmentedControl::new(&names, Some(selected))
        .label(label)
        .width(None)
        .on_pick(|s: &mut State, i, _| {
            s.choose_player(if i == 0 {
                FocusSide::White
            } else {
                FocusSide::Black
            });
            // A side change inside a challenge rebuilds it for the new player.
            if s.training.is_active() {
                s.retrain_side();
            }
        })
        .build(k)
        .key(key)
}

/// One-line training action for the Lances panel: the chosen side, or the
/// opposite one when only it has eligible challenges.
pub(crate) fn training_shortcut(data: &ReviewData, k: &Kit) -> Option<El> {
    let focus = data.focus;
    let count = data.training_count(focus.side);
    if count > 0 {
        return Some(
            ui::chip_button("start-training", &format!("Treinar ({count})"), k)
                .label(format!("{} ({count})", cta_label(&focus)))
                .on_press(State::start_training),
        );
    }
    let opposite = focus.side.opposite();
    let count = data.training_count(opposite);
    (count > 0).then(|| {
        let side = side_label(opposite);
        ui::chip_button(
            "start-training-opposite",
            &format!("Treinar {side} ({count})"),
            k,
        )
        .label(format!("Treinar lances das {side} ({count})"))
        .on_press(State::start_training_opposite)
    })
}

/// Training action with an explicit zero state, shared by both review entries.
///
/// A zero count never renders a misleading "train (0)" action; the opposite
/// side is offered only when it has actual eligible challenges.
pub(crate) fn training_entry(
    data: &ReviewData,
    k: &Kit,
    start_key: &'static str,
    opposite_key: &'static str,
) -> El {
    let focus = data.focus;
    let count = data.training_count(focus.side);
    let mut items = col().gap(8.0);
    if count > 0 {
        return items.child(
            ui::button(start_key, &format!("{} ({count})", cta_label(&focus)), k)
                .on_press(State::start_training),
        );
    }

    let alternate = data.training_count(focus.side.opposite());
    let copy = if alternate > 0 {
        format!(
            "Sem lances elegíveis nas {}. Você pode treinar as {} ({alternate}).",
            side_label(focus.side),
            side_label(focus.side.opposite()),
        )
    } else {
        "Não há lances elegíveis para treinar nesta partida.".to_owned()
    };
    items = items.child(ui::label(copy, 12.0, k.c.text_muted).wrap().w_full());
    if alternate > 0 {
        items = items.child(
            ui::button(
                opposite_key,
                &format!("Treinar lances das {}", side_label(focus.side.opposite())),
                k,
            )
            .on_press(State::start_training_opposite),
        );
    }
    items
}
