//! Candidate lines, preliminary triage and legal variation exploration.
use super::ui;
use crate::{
    review_data,
    state::{FrameAnalysis, State},
};
use rune::{Color, El, Icon, ScrollSpec, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit, SegmentedControl};

// Primer Octicons, MIT; see assets/OCTICONS-LICENSE.txt.
static PLAY: Icon = Icon {
    name: "play",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../../assets/triangle-right-16.svg"),
        "</g>"
    ),
};
static CHECK: Icon = Icon {
    name: "check",
    view: 16.0,
    body: concat!(
        "<g fill=\"currentColor\" stroke=\"none\">",
        include_str!("../../../../assets/check-16.svg"),
        "</g>"
    ),
};
pub fn view(s: &State, k: &Kit, frame: &FrameAnalysis<'_>) -> El {
    if !s.live_ready() || !s.preferences.live_engine {
        return col()
            .gap(14.0)
            .child(ui::label(
                "Linhas candidatas indisponíveis",
                16.0,
                k.c.text_base,
            ))
            .child(
                ui::label(
                    "As linhas aparecem após a análise. Ative Linhas para explorar alternativas.",
                    13.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            );
    }
    let lines = frame.candidate_previews(s);
    let mut content =
        col()
            .gap(12.0)
            .child(ui::label("Alternativas da posição", 16.0, k.c.text_base));
    if let Some(error) = &s.live_error() {
        content = content.child(
            ui::label(format!("Análise ao vivo: {error}"), 12.0, k.c.danger.fg)
                .wrap()
                .w_full(),
        );
    } else if s.live_running() {
        content = content.child(ui::label("Analisando posição…", 12.0, k.c.text_muted));
    }
    for (i, line) in lines.iter().take(s.preferences.lines).enumerate() {
        let title = format!(
            "{}  {} · avaliação {} · profundidade {}",
            i + 1,
            line.san.first().map_or("—", String::as_str),
            review_data::eval(line.cp),
            line.depth
        );
        let selected = i == s.selected_candidate();
        let button = Button::new(title)
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::ExtraLarge);
        let button = if selected {
            button.icon(&CHECK)
        } else {
            button
        };
        content = content.child(
            button
                .build(k)
                .key(format!("candidate-{i}"))
                .checked(selected)
                .w_full()
                .border(
                    1.0,
                    if selected {
                        k.c.border_focus
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .fill(if selected {
                    k.c.bg_accent.alpha(0.1)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| {
                    *s.selected_candidate_mut() = i;
                    s.review.playing = false;
                }),
        );
    }
    if let Some(line) = lines.get(s.selected_candidate()) {
        content = content
            .child(
                ui::mono(line.san.join("  "), 13.0, k.c.text_base)
                    .wrap()
                    .w_full(),
            )
            .child(
                ui::label(
                    format!(
                        "Estimativa baseada na avaliação para as brancas: {:.1}%",
                        line.win_pct
                    ),
                    12.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            )
            .child(
                ui::button_icon("explore-line", "Explorar esta linha", &PLAY, k).on_press(
                    |s: &mut State, tx: &mut rune::Tx| {
                        s.explore_candidate();
                        tx.wake_after(std::time::Duration::from_millis(50));
                    },
                ),
            );
    } else {
        content = content.child(ui::label(
            if s.live_running() {
                "Analisando posição…"
            } else if s.live_error().is_some() {
                "Não foi possível analisar esta posição."
            } else {
                "Nenhuma linha disponível para esta posição."
            },
            13.0,
            k.c.text_muted,
        ));
    }
    content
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
                *s.selected_candidate_mut() = 0;
            })
            .build(k)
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
    let switches = switches
        .child(ui::rule(k))
        .child(ui::setting(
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
        ))
        .child(ui::setting(
            "Threads",
            &format!("{} threads", s.preferences.threads),
            ui::integer_slider::<State>(
                "dialog-threads",
                "Threads",
                s.preferences.threads,
                (1, 8, "threads"),
                |s| (s.preferences.threads as f32 - 1.0) / 7.0,
                |s, v| {
                    if s.preferences.live_engine && !s.preferences.threads_auto {
                        s.preferences.threads = (1.0 + v * 7.0).round() as usize;
                    }
                },
                k,
            )
            .disabled(s.preferences.threads_auto || !s.preferences.live_engine)
            .opacity(if s.preferences.threads_auto { 0.4 } else { 1.0 }),
            k,
        ))
        .child(
            row()
                .w_full()
                .min_h(28.0)
                .center_y()
                .child(ui::label("Adaptar ao computador", 13.0, k.c.text_base).grow(1.0))
                .child(ui::switch::<State>(
                    "dialog-threads-auto",
                    "Adaptar ao computador",
                    s.preferences.threads_auto,
                    |s| s.preferences.threads_auto = !s.preferences.threads_auto,
                    k,
                )),
        )
        .child(ui::setting(
            "Memória Hash",
            &format!("{} MB", s.preferences.hash_mb),
            ui::slider::<State>(
                "dialog-memory",
                "Memória",
                (s.preferences.hash_mb as f32 - 16.0) / 1008.0,
                |s| (s.preferences.hash_mb as f32 - 16.0) / 1008.0,
                |s, v| {
                    if s.preferences.live_engine {
                        s.preferences.hash_mb = 16 + (v * 63.0).round() as usize * 16;
                    }
                },
                k,
            )
            .range_value(s.preferences.hash_mb as f64, 16.0, 1024.0)
            .range_step(16.0)
            .a11y_value(format!("{} MB", s.preferences.hash_mb))
            .on_step(|s: &mut State, steps, _| {
                if s.preferences.live_engine {
                    s.preferences.hash_mb = (s.preferences.hash_mb as i64 + i64::from(steps) * 16)
                        .clamp(16, 1024) as usize;
                }
            })
            .on_step_limit(|s: &mut State, max, _| {
                if s.preferences.live_engine {
                    s.preferences.hash_mb = if max { 1024 } else { 16 };
                }
            })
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
