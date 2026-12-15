//! Shared player selector and training entry controls for the review panels.
use super::ui;
use crate::{
    features::training::{
        alternate_eligible, cta_label, eligible_count, eligible_count_for, side_label,
    },
    state::State,
};
use engineroom_backend::review::types::FocusSide;
use rune::{El, col};
use rune_kit::{Kit, SegmentedControl};

/// White/Black selector bound to the shared learning focus.
///
/// The Lances filter, the review-summary card and the training panel all render
/// this control, so choosing a player updates the same persisted state and the
/// choice stays in sync across every entry point.
pub(crate) fn selector(s: &State, k: &Kit, key: &'static str, label: &'static str) -> El {
    let focus = s.focus();
    let selected = match focus.side {
        FocusSide::White => 0,
        FocusSide::Black => 1,
    };
    let white = format!("Brancas · {}", s.game().white);
    let black = format!("Pretas · {}", s.game().black);
    SegmentedControl::new(&[&white, &black], Some(selected))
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

/// Training action with an explicit zero state, shared by both review entries.
///
/// A zero count never renders a misleading "train (0)" action; the opposite
/// side is offered only when it has actual eligible challenges.
pub(crate) fn training_entry(
    s: &State,
    k: &Kit,
    start_key: &'static str,
    opposite_key: &'static str,
) -> El {
    let result = s.data().real_result.as_ref();
    let focus = s.focus();
    let count = eligible_count(result, &focus);
    let mut items = col().gap(8.0);
    if count > 0 {
        return items.child(
            ui::button(start_key, &format!("{} ({count})", cta_label(&focus)), k)
                .label(start_key)
                .on_press(State::start_training),
        );
    }

    let alternate = eligible_count_for(result, focus.side.opposite());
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
    if alternate_eligible(result, &focus) {
        items = items.child(
            ui::button(
                opposite_key,
                &format!("Treinar lances das {}", side_label(focus.side.opposite())),
                k,
            )
            .label(opposite_key)
            .on_press(State::start_training_opposite),
        );
    }
    items
}
