//! Read-only presentation of validated Luau annotations.
//!
//! This is a dedicated review mode: it renders the shared board widget without
//! input handlers and never mutates the review's ply, tab or variations. Luau
//! runs only on the backend export queue, so every frame here is pure
//! presentation of the already-validated DTO it returned.

use super::{board, review, ui};
use crate::{
    features::export::{PolicyChoice, PreviewStatus},
    layout::Layout,
    state::State,
    variation,
};
use engineroom_backend::export::luau::PlyPreview;
use rune::{El, ScrollSpec, Tx, col, el, row};
use rune_kit::Kit;
use shakmaty::Position;

/// Leaves preview in a single frame so no review surface crossfades back in.
fn exit_button(key: &str, title: &str, k: &Kit) -> El {
    ui::action(
        key,
        ui::escape_button(title).control_size(rune_kit::ControlSize::ExtraLarge),
        k,
    )
    .on_press(|s: &mut State, tx: &mut Tx| {
        tx.settle();
        s.close_annotation_preview();
    })
}

/// Policy name shown in the preview header and panel.
fn policy_name(s: &State) -> &'static str {
    s.preview()
        .map_or(PolicyChoice::Standard, |preview| preview.policy)
        .label()
}

fn worksheet_mode(s: &State) -> bool {
    s.preview()
        .is_some_and(|preview| preview.policy == PolicyChoice::Worksheet)
}

fn current(s: &State) -> Option<&PlyPreview> {
    s.preview().and_then(|preview| preview.current())
}

fn cursor(s: &State) -> usize {
    s.preview().map_or(0, |preview| preview.cursor)
}

/// The docked trailing pane replaces the normal review inspector while a
/// preview is open, so no move list/eval/engine surface stays mounted.
pub fn docked_sidebar(s: &State, k: &Kit) -> El {
    review::docked_pane(
        s,
        k,
        "preview-sidebar-pane",
        "preview-sidebar-grip",
        "Redimensionar painel de anotações",
        "preview-exit",
        panel(s, k, false),
    )
}

fn board_area(s: &State, k: &Kit, size: f32, compact: bool) -> El {
    let game = s.game();
    let flipped = s.flipped() ^ s.preview().is_some_and(|p| p.flipped);
    let (top, bottom) = if flipped {
        ((&game.white, "Brancas"), (&game.black, "Pretas"))
    } else {
        ((&game.black, "Pretas"), (&game.white, "Brancas"))
    };
    let current = current(s);
    // Worksheet shows the position *before* the challenged move and hides the
    // played move entirely; other policies show the settled position. While
    // loading (or with no settled row yet) fall back to the real review
    // pre-move position instead of an empty board: ply 0 renders the game's
    // initial/FEN setup position, so never a misleading blank square set.
    let pieces = current.map_or_else(
        || game.board(cursor(s).saturating_sub(1)),
        |ply| {
            variation::board(if worksheet_mode(s) {
                &ply.before
            } else {
                &ply.after
            })
        },
    );
    // Expose which real position is on the board so headless checks can prove
    // loading renders the game's initial/FEN setup rather than an empty board.
    let position_label = if current.is_some() {
        if worksheet_mode(s) {
            "posição antes do lance"
        } else {
            "posição após o lance"
        }
    } else if cursor(s) == 0 {
        "posição inicial da partida"
    } else {
        "posição antes do lance"
    };
    col()
        .key("preview-board")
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
        .child(board::read_only(
            "annotation",
            pieces,
            None,
            flipped,
            size,
            format!("Tabuleiro da anotação · {position_label}"),
        ))
        .child(board::player(
            bottom.0,
            bottom.1,
            s.avatar(if flipped { 1 } else { 0 }),
            &game.ratings[if flipped { 1 } else { 0 }],
            k,
            size,
        ))
}

fn move_label(ply: &PlyPreview) -> String {
    format!(
        "{}{} {}",
        ply.before.fullmoves(),
        if ply.before.turn().is_black() {
            "..."
        } else {
            "."
        },
        ply.played_san
    )
}

fn navigation(s: &State, k: &Kit) -> El {
    let count = s.preview().map_or(0, |preview| preview.annotation_count());
    let index = s.preview().map_or(0, |preview| preview.annotation_index());
    ui::stepper("preview-navigation", "Navegação das anotações", k)
        .child(
            ui::step_button(
                "preview-previous",
                "Anotação anterior",
                None,
                &review::PREVIOUS,
                index <= 1,
                k,
            )
            .on_press(|s: &mut State| s.preview_step(false)),
        )
        .child(
            ui::mono(format!("{index} / {count}"), 12.0, k.c.text_muted)
                .key("preview-counter")
                .role("status")
                .label(format!("Anotação {index} de {count}"))
                .w(64.0)
                .center(),
        )
        .child(
            ui::step_button(
                "preview-next",
                "Próxima anotação",
                None,
                &review::NEXT,
                index >= count,
                k,
            )
            .on_press(|s: &mut State| s.preview_step(true)),
        )
}

fn annotation_body(s: &State, k: &Kit) -> El {
    let Some(ply) = current(s) else {
        return col()
            .key("preview-no-annotation")
            .gap(8.0)
            .child(ui::label("Sem anotação neste lance.", 14.0, k.c.text_base))
            .child(
                ui::label(
                    "Use as setas para visitar os lances anotados.",
                    12.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            );
    };
    if worksheet_mode(s) {
        // Dedicated worksheet: only the question. No played move, NAG, engine
        // line, variation, evaluation or stale review highlights.
        return col()
            .key("preview-worksheet")
            .gap(8.0)
            .child(ui::label("Enunciado", 12.0, k.c.text_muted))
            .children(ply.comment_before.as_deref().map(|question| {
                ui::label(question, 15.0, k.c.text_base)
                    .key("preview-question")
                    .wrap()
                    .w_full()
            }))
            .children(
                ply.comment_before
                    .is_none()
                    .then(|| ui::label("Sem anotação neste lance.", 14.0, k.c.text_base)),
            );
    }
    if !ply.has_annotation() {
        return col()
            .key("preview-no-annotation")
            .gap(8.0)
            .child(ui::label("Sem anotação neste lance.", 14.0, k.c.text_base))
            .child(
                ui::label(
                    format!("Lance da partida: {}", move_label(ply)),
                    12.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            );
    }
    let mut body = col().key("preview-annotation").gap(8.0).child(
        row()
            .gap(8.0)
            .center_y()
            .child(ui::label(move_label(ply), 15.0, k.c.text_base).key("preview-move"))
            .children(ply.nag.map(|nag| {
                ui::mono(nag.glyph(), 15.0, k.c.text_base)
                    .key("preview-nag")
                    .role("status")
                    .label(format!("Anotação {}", nag.glyph()))
            })),
    );
    if let Some(comment) = ply.comment_before.as_deref() {
        body = body.child(ui::label(comment, 13.0, k.c.text_muted).wrap().w_full());
    }
    if let Some(comment) = ply.comment_after.as_deref() {
        body = body.child(ui::label(comment, 13.0, k.c.text_base).wrap().w_full());
    }
    if !ply.variation.is_empty() {
        let line = ply
            .variation
            .iter()
            .map(|step| step.san.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        body = body.child(
            ui::mono(format!("({line})"), 13.0, k.c.text_base)
                .key("preview-variation")
                .wrap()
                .w_full()
                .label(format!("Variação: {line}")),
        );
    }
    body
}

fn preview_actions(s: &State, k: &Kit) -> El {
    let ready = s
        .preview()
        .is_some_and(|p| p.status == PreviewStatus::Ready);
    let export = ui::button("preview-export", "Exportar PGN anotado", k);
    // The chosen script was already read: the same text would fail again, so
    // that way out is another script.
    let retry = s
        .preview()
        .filter(|p| p.status == PreviewStatus::Error)
        .map(|p| {
            if p.policy == PolicyChoice::Custom {
                ui::primary_button("preview-script", "Trocar script", k).on_press(
                    |s: &mut State| {
                        s.close_annotation_preview();
                        s.review.export_open = true;
                    },
                )
            } else {
                ui::primary_button("preview-retry", "Tentar de novo", k)
                    .on_press(State::open_annotation_preview)
            }
        });
    row()
        .key("preview-actions")
        .gap(8.0)
        .center_y()
        .flex_wrap()
        .children(
            (ready && s.preview().is_some_and(|p| p.annotation_count() > 0))
                .then(|| navigation(s, k)),
        )
        .children(retry)
        .child(if !ready || s.export_busy() || !s.can_export_pgn() {
            export.disabled(true).opacity(0.5)
        } else {
            export.on_press(State::export_pgn)
        })
}

fn panel_body(s: &State, k: &Kit, stacked: bool) -> El {
    let mut body = col().gap(12.0).children((!stacked).then(|| {
        ui::label(
            format!("Anotações · {}", policy_name(s)),
            16.0,
            k.c.text_base,
        )
    }));
    let Some(preview) = s.preview() else {
        return body;
    };
    match preview.status {
        PreviewStatus::Loading => {
            body = body
                .child(ui::analysis_label(
                    "Gerando anotações…",
                    rune::TextStyle::new(14.0, 400.0),
                    s,
                    k,
                ))
                .child(ui::label(
                    "O script roda fora da interface.",
                    12.0,
                    k.c.text_muted,
                ));
        }
        PreviewStatus::Error => {
            body = body.child(
                col()
                    .key("preview-error")
                    .role("alert")
                    .gap(4.0)
                    .child(ui::label(
                        "Não foi possível gerar as anotações.",
                        14.0,
                        k.c.text_base,
                    ))
                    .child(
                        ui::label(
                            preview.error.as_deref().unwrap_or("Erro desconhecido."),
                            13.0,
                            k.c.danger.fg,
                        )
                        .wrap()
                        .w_full(),
                    ),
            );
        }
        PreviewStatus::Ready => {
            if preview
                .data
                .as_ref()
                .is_some_and(|data| data.plies.iter().all(|ply| !ply.has_annotation()))
            {
                body = body.child(
                    col()
                        .key("preview-empty")
                        .role("status")
                        .child(ui::label("Nenhuma anotação produzida por esta política.", 14.0, k.c.text_base))
                        .child(
                            ui::label(
                                "A partida é exibida sem marcações. Você ainda pode exportar o PGN.",
                                12.0,
                                k.c.text_muted,
                            )
                            .wrap()
                            .w_full(),
                        ),
                );
            } else {
                body = body.child(annotation_body(s, k));
            }
        }
    }
    if !stacked {
        body = body.child(ui::rule(k)).child(preview_actions(s, k));
    }
    let status = if s.export_in_progress() {
        Some(("Exportando PGN…".to_owned(), false))
    } else {
        s.export_outcome().map(|outcome| match outcome {
            Ok(()) => ("PGN anotado salvo.".to_owned(), false),
            Err(error) => (format!("Não foi possível salvar o PGN. {error}"), true),
        })
    };
    if let Some((status, error)) = status {
        body = body.child(
            ui::label(
                status,
                12.0,
                if error { k.c.danger.fg } else { k.c.text_muted },
            )
            .key("preview-export-status")
            .role("status")
            .label("Estado da exportação")
            .wrap()
            .w_full(),
        );
    }
    body
}

fn panel(s: &State, k: &Kit, stacked: bool) -> El {
    let mut body = panel_body(s, k, stacked);
    if stacked {
        body = body.child(el().grow(1.0).min_h(0.0));
    }
    review::inspector_surface("preview-panel", "Anotações da partida", "preview-exit").child(body)
}

pub fn view(s: &State, k: &Kit, layout: Layout) -> El {
    let docked = s.review_sidebar.is_open() && !layout.stacked_review();
    let header = ui::bar_with(
        review::players_title(
            s,
            ui::label(
                format!("Anotações · {} · visualização", policy_name(s)),
                12.0,
                k.c.text_muted,
            ),
            // The bar also holds its margins and the way back.
            Some(layout.width - 200.0),
            k,
        ),
        Some(exit_button("preview-exit", "Voltar à revisão", k)),
    )
    .key("preview-header");
    let size = if s.review_sidebar.is_open() {
        layout.board_size()
    } else {
        layout.focus_board_size()
    };
    let board = board_area(s, k, size, layout.compact_height());
    let body = if docked {
        col()
            .key("preview-workspace")
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(board)
    } else {
        col()
            .key("preview-scroll")
            .scroll_edge_fade(20.0)
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(board)
            .child(panel(s, k, layout.stacked_review()))
    };
    col()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(header)
        .child(body)
        .children(
            layout
                .stacked_review()
                .then(|| ui::foot(k).px(16.0).child(preview_actions(s, k))),
        )
}

#[cfg(test)]
mod tests {
    use super::move_label;
    use engineroom_backend::{
        export::{LuauPolicy, luau},
        review::types::FocusSide,
    };

    fn labels(pgn: &str) -> Vec<String> {
        luau::produce(
            pgn,
            &crate::fixtures::result_for(pgn),
            FocusSide::White,
            &LuauPolicy::Coach,
        )
        .unwrap()
        .plies
        .iter()
        .map(move_label)
        .collect()
    }

    #[test]
    fn move_labels_follow_the_fen_turn_and_counter() {
        let pgn = "[SetUp \"1\"]\n[FEN \"7k/8/8/8/8/8/8/R6K b - - 0 17\"]\n\n17... Kh7 18. Ra2 *";
        assert_eq!(labels(pgn), ["17... Kh7", "18. Ra2"]);
    }

    #[test]
    fn move_labels_from_the_initial_position() {
        assert_eq!(labels("1. e4 e5 2. Nf3 *"), ["1. e4", "1... e5", "2. Nf3"]);
    }
}
