//! The export dialog of a finished review: how to annotate the PGN, then save it.
use super::ui;
use crate::{features::export::PolicyChoice, state::State};
use rune::{El, col, row};
use rune_kit::{ControlSize, Dialog, Kit, SegmentedControl, Switch};

/// Annotation policy, optional Luau script, preview and export.
fn form(s: &State, k: &Kit) -> El {
    let choice = s.export_choice();
    let labels = PolicyChoice::ALL.map(PolicyChoice::label);
    let policy = SegmentedControl::new(
        &labels,
        PolicyChoice::ALL.iter().position(|p| *p == choice.policy),
    )
    .label("Política de anotação")
    .width(None)
    .on_pick(|s: &mut State, index, _| {
        s.export_select_policy(PolicyChoice::ALL[index.min(PolicyChoice::ALL.len() - 1)])
    })
    .build(&ui::segmented_kit(k))
    .key("export-policy");
    let mut card = col().key("export-card").gap(14.0).child(policy).child(
        ui::label(choice.policy.description(), 13.0, k.c.text_muted)
            .wrap()
            .w_full(),
    );
    if choice.policy == PolicyChoice::Custom {
        let pick = ui::button("export-pick-script", "Escolher script .luau", k);
        card = card
            .child(if s.script_loading() {
                pick.disabled(true)
            } else {
                pick.on_press(State::export_pick_script)
            })
            .child(
                ui::label(
                    choice.custom.as_ref().map_or_else(
                        || "Nenhum script carregado.".into(),
                        |custom| format!("Script: {}", custom.name),
                    ),
                    12.0,
                    k.c.text_muted,
                )
                .key("export-script-name"),
            )
            .children(choice.script_error.as_deref().map(|error| {
                ui::label(error, 12.0, k.c.danger.fg)
                    .key("export-script-error")
                    .role("alert")
                    .wrap()
                    .w_full()
            }))
            .child(
                Switch::new(choice.engine_lines)
                    .control_size(ControlSize::Small)
                    .label("Permitir linhas do motor no script")
                    .on_toggle(State::export_toggle_engine_lines)
                    .build(k)
                    .key("export-engine-data"),
            );
    }
    let busy = s.export_busy();
    let preview = ui::button("export-preview", "Visualizar anotações", k);
    let export = ui::primary_button("export-run", "Exportar", k);
    card = card.child(
        row()
            .w_full()
            .justify_end()
            .gap(10.0)
            .flex_wrap()
            .children((choice.policy != PolicyChoice::Standard).then(|| {
                if s.can_preview_annotations() {
                    // Preview swaps the whole review surface in one frame, so
                    // no engine surface crossfades over a Worksheet question.
                    preview.on_press(|s: &mut State, tx: &mut rune::Tx| {
                        tx.settle();
                        s.open_annotation_preview();
                    })
                } else {
                    preview.disabled(true).opacity(0.45)
                }
            }))
            .child(if busy || s.bridge.is_none() || !s.can_export_pgn() {
                export.disabled(true).opacity(0.45)
            } else {
                export.on_press(|s: &mut State| {
                    // The header reports progress and the outcome.
                    s.review.export_open = false;
                    s.export_pgn();
                })
            }),
    );
    card
}

pub fn build(s: &State, k: &Kit, layers: &mut Vec<El>) {
    Dialog::new("export-dialog", "Exportar PGN anotado")
        .open(s.review.export_open)
        .width(560.0)
        .fit()
        .on_close(|s: &mut State| s.review.export_open = false)
        .child(form(s, k).padding(16.0))
        .build(k, layers);
}
