//! Candidate lines of the visible position and the live analysis settings.
use super::{review_graph, ui};
use crate::state::{FrameAnalysis, State};
use rune::{Color, El, ScrollSpec, col, row};
use rune_kit::{Dialog, Kit, SegmentedControl};
use shakmaty::Position;

/// Height of one candidate row, reserved while a search is still running so
/// the move list below never jumps.
const LINE_HEIGHT: f32 = 30.0;

/// The engine's alternatives for the visible position. One press opens a line
/// on the board. Nothing is shown while the live engine is off or not ready.
pub fn lines(s: &State, k: &Kit, limit: usize, frame: &FrameAnalysis<'_>) -> Option<El> {
    if !s.live_ready() || !s.preferences.live_engine {
        return None;
    }
    let count = s.preferences.lines.min(limit);
    let lines = frame.candidate_previews(s);
    let white_cp = |cp| review_graph::white_cp(s.position().turn(), cp);
    let mut content = col()
        .key("candidate-lines")
        .role("group")
        .label("Alternativas da posição")
        .w_full()
        .min_h(LINE_HEIGHT * count as f32);
    if let Some(error) = s.live_error() {
        content = content.child(
            ui::label(format!("Análise ao vivo: {error}"), 12.0, k.c.danger.fg)
                .key("candidate-error")
                .wrap()
                .w_full(),
        );
    }
    if lines.is_empty() && s.live_error().is_none() {
        content = content.child(
            ui::label(
                if s.live_running() {
                    "Buscando alternativas…"
                } else {
                    "Nenhuma alternativa para esta posição."
                },
                12.0,
                k.c.text_muted,
            )
            .key("candidate-empty"),
        );
    }
    for (i, line) in lines.iter().take(count).enumerate() {
        let Some(first) = line.san.first() else {
            continue;
        };
        let cp = white_cp(line.cp);
        let score = review_graph::score(cp);
        let (fill, ink) = if cp >= 0 {
            (Color::WHITE.alpha(0.92), Color::BLACK)
        } else {
            (Color::BLACK, Color::WHITE)
        };
        content = content.child(
            k.interactive(row())
                .key(format!("candidate-{i}"))
                .role("button")
                .focusable(true)
                .label(format!(
                    "Explorar {}, avaliação {score}",
                    line.san.join(" ")
                ))
                .help(format!("Explorar esta linha · profundidade {}", line.depth))
                .w_full()
                .h(LINE_HEIGHT)
                .px(4.0)
                .gap(10.0)
                .center_y()
                .radius(k.radius.md)
                .child(
                    row()
                        .w(52.0)
                        .h(20.0)
                        .center()
                        .radius(k.radius.sm)
                        .fill(fill)
                        .border(1.0, k.c.border_base)
                        .child(ui::mono(score, 11.0, ink))
                        .a11y_hidden(),
                )
                .child(
                    rune::text(first.clone())
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .a11y_hidden(),
                )
                .child(
                    ui::label(line.san[1..].join(" "), 12.0, k.c.text_muted)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0)
                        .a11y_hidden(),
                )
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.select_candidate(i);
                    s.explore_candidate();
                    crate::reveal_move(s, tx);
                    tx.wake_after(std::time::Duration::from_millis(50));
                }),
        );
    }
    Some(content)
}

pub fn dialog(s: &State, k: &Kit, layers: &mut Vec<El>) {
    let switches = col()
        .gap(16.0)
        .child(ui::setting(
            "Análise durante a revisão",
            "Alternativas e setas da posição analisada.",
            ui::switch::<State>(
                "dialog-live-engine",
                "Ativar análise na revisão",
                s.preferences.live_engine,
                State::toggle_live_engine,
                k,
            ),
            k,
        ))
        .child(ui::setting(
            "Feedback dos lances",
            "Selos de classificação no tabuleiro e na lista.",
            ui::switch::<State>(
                "dialog-feedback",
                "Feedback dos lances",
                s.preferences.feedback,
                |s| s.preferences.feedback = !s.preferences.feedback,
                k,
            ),
            k,
        ))
        .child(ui::label("Linhas candidatas", 13.0, k.c.text_base))
        .child(
            SegmentedControl::new(
                &["1", "2", "3", "4", "5"],
                Some(s.preferences.lines.saturating_sub(1).min(4)),
            )
            .width(None)
            .label("Quantidade de linhas candidatas")
            .on_pick(|s: &mut State, i, _| {
                s.preferences.lines = i + 1;
                s.select_candidate(0);
            })
            .build(&ui::segmented_kit(k))
            .key("dialog-lines"),
        )
        .child(
            ui::label(
                "As opções são aplicadas à próxima busca ao vivo.",
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full(),
        );
    let switches = switches.child(ui::rule(k)).child(ui::setting(
        "Tempo de busca",
        &format!("{} s", s.preferences.search_seconds),
        ui::integer_slider::<State>(
            "dialog-time",
            "Tempo de busca",
            s.preferences.search_seconds,
            (1, 30, "segundos"),
            |s| (s.preferences.search_seconds as f32 - 1.0) / 29.0,
            |s, v| {
                if s.preferences.live_engine {
                    s.preferences.search_seconds = (1.0 + v * 29.0).round() as usize;
                }
            },
            k,
        )
        .disabled(!s.preferences.live_engine),
        k,
    ));
    Dialog::new("review-settings", "Análise na revisão")
        .open(s.review.settings_open)
        .width(560.0)
        .fit()
        .on_close(|s: &mut State| s.review.settings_open = false)
        .child(
            col()
                .key("review-settings-scroll")
                .h(360.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(switches.padding(16.0)),
        )
        .build(k, layers);
}
