//! Classification badges and feedback from the analyzed game.
use super::ui;
use crate::{
    review_data::Classification,
    state::{FrameAnalysis, State},
};
use rune::{Color, El, col, icon, row};
use rune_kit::Kit;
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
        .radius(5.0)
        .center()
        .fill(class.color())
        .child(glyph.a11y_hidden())
}
pub fn current(s: &State, k: &Kit, frame: &FrameAnalysis<'_>) -> El {
    let ply = s.displayed_ply();
    if !s.preferences.feedback || ply == 0 || frame.classification().is_none() {
        let message = if !s.preferences.feedback {
            "Feedback desativado nas configurações da revisão."
        } else if ply == 0 {
            "Selecione um lance para ver o feedback."
        } else if s.live_error().is_some() {
            "Feedback indisponível para esta posição."
        } else if s.active_variation().is_some() && !s.preferences.live_engine {
            "Ative Linhas para analisar este lance."
        } else if s.active_variation().is_some() && s.review.playing {
            "Feedback disponível ao pausar e selecionar o lance."
        } else if s.active_variation().is_some() && s.live_running() {
            "Analisando o lance…"
        } else {
            "Feedback ainda não disponível."
        };
        return ui::label(message, 12.0, k.c.text_muted).wrap().w_full();
    }
    let Some(class) = frame.classification() else {
        return ui::label("Feedback indisponível", 12.0, k.c.text_muted);
    };
    let move_name = match s.active_variation() {
        Some(i) => s.variations()[i]
            .cursor
            .checked_sub(1)
            .map(|j| s.variations().node(i, j + 1).san.as_str())
            .or_else(|| {
                s.game()
                    .moves
                    .get(s.variations()[i].root_ply.checked_sub(1)?)
                    .map(String::as_str)
            }),
        None => s
            .game()
            .moves
            .get(s.ply().saturating_sub(1))
            .map(String::as_str),
    }
    .unwrap_or("—");
    row()
        .key("move-feedback")
        .w_full()
        .gap(10.0)
        .center_y()
        .px(12.0)
        .py(8.0)
        .radius(8.0)
        .fill(class.color().alpha(0.1))
        .child(badge(class))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(ui::label(
                    format!("{move_name} · {}", class.label()),
                    14.0,
                    k.c.text_base,
                ))
                .children(s.active_variation().is_none().then(|| {
                    ui::label(
                        format!(
                            "Perda de avaliação: {:.2} peões",
                            s.real_result()
                                .as_ref()
                                .and_then(|r| r.moves.iter().find(|m| m.played.ply == ply))
                                .map_or(0.0, |m| m.cp_loss / 100.0)
                        ),
                        12.0,
                        k.c.text_muted,
                    )
                })),
        )
}
