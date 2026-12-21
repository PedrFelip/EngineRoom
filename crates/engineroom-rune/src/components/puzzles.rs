use super::{board, ui};
use crate::{
    layout::Layout,
    state::{FrameAnalysis, State},
};
use rune::{El, col, el, row};
use rune_kit::Kit;
use shakmaty::Role;

pub fn view(s: &State, k: &Kit, layout: Layout, frame: &FrameAnalysis<'_>) -> El {
    let t = &s.puzzles;
    let width = (layout.width - 2. * layout.padding()).min(1160.);
    let stacked = width < 640.;
    let button = ui::secondary_button(
        "puzzle-library",
        if t.library_open {
            "Fechar biblioteca"
        } else if t.importing() {
            "Atualizando…"
        } else {
            "Biblioteca"
        },
        k,
    )
    .on_press(|s: &mut State| s.puzzles.toggle_library());
    if t.history_open {
        return history(s, k, layout);
    }
    let button = row()
        .gap(8.)
        .child(
            ui::secondary_button("puzzle-history", "Tentativas", k)
                .disabled(t.loading_history())
                .on_press(|s: &mut State| s.puzzles.show_history(0)),
        )
        .child(button);
    let mut content = col()
        .gap(16.)
        .child(ui::page_header("Puzzles", None, Some(button), k));
    let muted = |text: String| ui::label(text, 14., k.c.text_muted).wrap();
    if !t.library_open
        && let Some(p) = &t.current
    {
        let done = p.line.is_empty();
        let title = if done {
            "Puzzle concluído"
        } else if t.flipped {
            "Pretas jogam"
        } else {
            "Brancas jogam"
        };
        let clock = |seconds: u64| format!("{:02}:{:02}", seconds / 60, seconds % 60);
        let turn = row()
            .center_y()
            .gap(10.)
            .child(
                el().size(18., 18.)
                    .radius(9.)
                    .border(1., k.c.text_muted)
                    .fill(if t.flipped {
                        rune::color::hex("#242322").unwrap()
                    } else {
                        rune::color::hex("#faf6ed").unwrap()
                    }),
            )
            .child(ui::label(title, 21., k.c.text_base));
        let remaining = 1. - (t.seconds as f32 / t.target.max(1) as f32).min(1.);
        let bar = row()
            .w_full()
            .h(5.)
            .radius(3.)
            .fill(k.c.border_base)
            .child(el().h(5.).radius(3.).grow(remaining).fill(k.c.success.fg))
            .child(el().grow(1. - remaining));
        let mut panel = col()
            .gap(14.)
            .child(ui::section_title("TREINO ADAPTATIVO", k));
        if stacked {
            let mut top = row()
                .h(38.)
                .center_y()
                .gap(8.)
                .child(turn)
                .child(el().grow(1.));
            if done {
                top = top.child(next_button(s, k))
            } else {
                top = top
                    .child(ui::mono(clock(t.seconds), 18., k.c.text_base))
                    .child(
                        ui::secondary_button(
                            "compact-hint",
                            if t.hint == 0 { "Dica" } else { "Destino" },
                            k,
                        )
                        .disabled(t.hint >= 2 || t.promotion.is_some())
                        .on_press(|s: &mut State| s.puzzles.help()),
                    )
            }
            content = content.child(top.key("puzzle-compact"));
        } else {
            panel = panel.child(turn);
        }
        panel = panel
            .child(muted(if done {
                format!("Puzzle #{}  ·  Rating {}", p.id, p.rating)
            } else {
                "Encontre a melhor continuação.".into()
            }))
            .child(ui::rule(k))
            .child(
                row()
                    .center_y()
                    .child(ui::mono(clock(t.seconds), 22., k.c.text_base))
                    .child(el().grow(1.))
                    .child(muted(format!("Meta  {}", clock(t.target)))),
            )
            .child(bar);
        if !t.feedback.is_empty() {
            let feedback = ui::label(
                &t.feedback,
                15.,
                if t.failed && !done && t.hint == 0 {
                    k.c.danger.fg
                } else if t.failed {
                    k.c.text_base
                } else {
                    k.c.success.fg
                },
            )
            .role("status")
            .wrap()
            .key("puzzle-feedback");
            if stacked {
                content = content.child(feedback)
            } else {
                panel = panel.child(feedback)
            }
        } else if stacked {
            content = content.child(
                ui::label(
                    format!(
                        "Rating {}   ·   {} XP   ·   Meta {}",
                        t.score.rating,
                        t.score.xp,
                        clock(t.target)
                    ),
                    15.,
                    k.c.text_muted,
                )
                .key("puzzle-summary"),
            );
        }
        if let Some(index) = t.promotion {
            let mut buttons = row().gap(6.).flex_wrap();
            for (role, name) in [
                (Role::Queen, "Dama"),
                (Role::Rook, "Torre"),
                (Role::Bishop, "Bispo"),
                (Role::Knight, "Cavalo"),
            ] {
                buttons = buttons.child(
                    ui::button(name, name, k)
                        .on_press(move |s: &mut State| s.puzzles.click(index, Some(role))),
                );
            }
            if stacked {
                content = content.child(buttons)
            } else {
                panel = panel.child(buttons);
            }
        }
        if done {
            let themes = p
                .themes
                .split_ascii_whitespace()
                .filter_map(theme)
                .take(3)
                .collect::<Vec<_>>()
                .join(" · ");
            if !themes.is_empty() {
                panel = panel.child(muted(themes).key("puzzle-themes"));
            }
            if !stacked {
                panel = panel.child(next_button(s, k));
            }
            if !s.preferences.reduced_motion {
                panel = panel.child(
                    ui::secondary_button("puzzle-replay", "Rever lances", k)
                        .on_press(|s: &mut State| s.puzzles.replay()),
                );
            }
        } else {
            let hint = ui::secondary_button(
                "puzzle-hint",
                if t.hint == 0 { "Dica" } else { "Destino" },
                k,
            )
            .disabled(t.hint >= 2 || t.promotion.is_some())
            .on_press(|s: &mut State| s.puzzles.help());
            panel = panel.child(
                row()
                    .key("puzzle-help")
                    .gap(8.)
                    .flex_wrap()
                    .child(hint)
                    .child(
                        ui::secondary_button("puzzle-reveal", "Ver solução", k)
                            .on_press(|s: &mut State| s.puzzles.reveal()),
                    ),
            );
            if !t.failed {
                panel = panel.child(
                    ui::label("Dica ou solução conta como erro.", 12., k.c.text_muted)
                        .wrap()
                        .key("puzzle-warning"),
                );
            }
        }
        panel = panel.child(
            row()
                .key("auto-row")
                .center_y()
                .gap(8.)
                .child(ui::label("Avançar ao acertar", 14., k.c.text_base))
                .child(el().grow(1.))
                .child(ui::switch(
                    "puzzle-auto",
                    "Avançar ao acertar",
                    t.auto_next,
                    |s: &mut State| s.puzzles.toggle_auto(),
                    k,
                )),
        );
        let metric = |label: &str, value: String| {
            col()
                .grow(1.)
                .gap(4.)
                .child(ui::label(label, 13., k.c.text_muted))
                .child(ui::mono(value, 20., k.c.text_base))
        };
        let mut history = row().gap(5.).w_full();
        for i in 0..10 {
            let color = match t.results.get(i) {
                Some(true) => k.c.success.fg,
                Some(false) => k.c.danger.fg,
                None => k.c.border_base,
            };
            history = history.child(el().grow(1.).h(6.).radius(3.).fill(color));
        }
        let stats = col()
            .gap(14.)
            .child(ui::section_title("NESTA SESSÃO", k))
            .child(
                row()
                    .gap(12.)
                    .child(metric("Acertos", format!("{}/{}", t.wins, t.attempts)))
                    .child(metric("Sequência", t.streak.to_string())),
            )
            .child(history)
            .child(ui::rule(k))
            .child(
                row()
                    .gap(12.)
                    .child(metric("Rating", t.score.rating.to_string()))
                    .child(metric("XP total", t.score.xp.to_string())),
            );
        let size = (if stacked { width } else { width - 308. })
            .min((layout.height - if stacked { 185. } else { 140. }).max(300.))
            .max(96.);
        let size = (size / 8.).floor() * 8.;
        let body = if stacked { col().items_center() } else { row() };
        content = content.child(
            body.key("puzzle-workspace")
                .gap(16.)
                .child(board::view(s, k, size, frame))
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(14.)
                        .child(ui::group(panel, k))
                        .child(ui::group(stats, k)),
                ),
        );
    } else if !t.library_open && t.total > 0 && !t.waiting() {
        content = content.child(
            ui::primary_button("puzzle-start", "Começar treino", k)
                .on_press(|s: &mut State| s.puzzles.next()),
        );
    }
    if !t.library_open && t.current.is_some() {
        if !t.status.is_empty() {
            content = content.child(muted(t.status.clone()));
        }
        return ui::page("puzzles-page", content, layout.padding(), 1160.);
    }
    let body = content;
    let mut library = col()
        .gap(12.)
        .child(ui::label("Biblioteca do Lichess", 18., k.c.text_base));
    let description = if t.total == 0 {
        "Preparando a seleção inicial…".into()
    } else if t.starter {
        "100 mil puzzles offline · Atualização automática em segundo plano.".into()
    } else {
        format!("{} puzzles disponíveis offline · CC0", t.total)
    };
    library = library.child(muted(description));
    if !t.status.is_empty() {
        library = library.child(muted(t.status.clone()))
    }
    let actions = if t.importing() {
        ui::secondary_button("puzzle-cancel", "Cancelar importação", k)
            .on_press(|s: &mut State| s.puzzles.cancel())
    } else {
        row()
            .gap(8.)
            .flex_wrap()
            .child(
                ui::primary_button(
                    "puzzle-update",
                    if t.total == 0 || t.starter {
                        "Baixar base completa"
                    } else {
                        "Verificar atualização"
                    },
                    k,
                )
                .disabled(t.busy())
                .on_press(|s: &mut State| s.puzzles.update(false)),
            )
            .child(
                ui::secondary_button("puzzle-import", "Importar arquivo", k)
                    .disabled(t.busy())
                    .on_press(|s: &mut State| s.puzzles.update(true)),
            )
    };
    ui::page(
        "puzzles-page",
        body.child(ui::group(library.child(actions), k)),
        layout.padding(),
        1160.,
    )
}

fn next_button(s: &State, k: &Kit) -> El {
    ui::primary_button("puzzle-next", "Próximo puzzle", k)
        .disabled(s.puzzles.waiting())
        .on_press(|s: &mut State| s.puzzles.next())
}

/// Show instructional tags after completion, omitting source and length metadata.
fn theme(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "advantage" => "Vantagem",
        "crushing" => "Vantagem decisiva",
        "equality" => "Igualdade",
        "opening" => "Abertura",
        "middlegame" => "Meio-jogo",
        "endgame" => "Final",
        "advancedPawn" => "Peão avançado",
        "attackingF2F7" => "Ataque em f2 ou f7",
        "attraction" => "Atração",
        "backRankMate" => "Mate na última fileira",
        "capturingDefender" => "Captura do defensor",
        "castling" => "Roque",
        "clearance" => "Liberação",
        "defensiveMove" => "Defesa",
        "deflection" => "Desvio",
        "discoveredAttack" => "Ataque descoberto",
        "discoveredCheck" => "Xeque descoberto",
        "doubleCheck" => "Xeque duplo",
        "exposedKing" => "Rei exposto",
        "fork" => "Garfo",
        "hangingPiece" => "Peça indefesa",
        "interference" => "Interferência",
        "intermezzo" => "Lance intermediário",
        "kingsideAttack" => "Ataque na ala do rei",
        "queensideAttack" => "Ataque na ala da dama",
        "mateIn1" => "Mate em 1",
        "mateIn2" => "Mate em 2",
        "mateIn3" => "Mate em 3",
        "mateIn4" => "Mate em 4",
        "mateIn5" => "Mate em 5",
        "pin" => "Cravada",
        "promotion" => "Promoção",
        "quietMove" => "Lance tranquilo",
        "sacrifice" => "Sacrifício",
        "skewer" => "Espeto",
        "smotheredMate" => "Mate abafado",
        "trappedPiece" => "Peça presa",
        "underPromotion" => "Subpromoção",
        "xRayAttack" => "Ataque de raio X",
        "zugzwang" => "Zugzwang",
        _ => return None,
    })
}

fn history(s: &State, k: &Kit, layout: Layout) -> El {
    use engineroom_backend::host::puzzles::PAGE_SIZE;
    let t = &s.puzzles;
    let back = ui::secondary_button("history-back", "Voltar ao treino", k)
        .on_press(|s: &mut State| s.puzzles.history_open = false);
    let mut body = col()
        .gap(12.)
        .child(ui::page_header("Tentativas", None, Some(back), k));
    if t.history.is_empty() {
        body = body.child(
            ui::label(
                if t.loading_history() {
                    "Carregando…"
                } else if !t.status.is_empty() {
                    &t.status
                } else {
                    "Suas tentativas aparecerão aqui."
                },
                15.,
                k.c.text_muted,
            )
            .wrap(),
        );
    }
    for a in t.history.iter().take(PAGE_SIZE) {
        let result = ui::label(
            &a.outcome,
            16.,
            if a.outcome == "Acerto" {
                k.c.success.fg
            } else {
                k.c.text_base
            },
        );
        body = body.child(ui::group(
            col()
                .gap(8.)
                .child(
                    row()
                        .center_y()
                        .child(result)
                        .child(el().grow(1.))
                        .child(ui::label(&a.date, 13., k.c.text_muted)),
                )
                .child(
                    ui::label(
                        format!(
                            "#{} · {} de rating · {} s · {:+} rating · +{} XP",
                            a.id, a.difficulty, a.seconds, a.delta, a.xp
                        ),
                        14.,
                        k.c.text_base,
                    )
                    .wrap(),
                ),
            k,
        ));
    }
    body = body.child(
        row()
            .gap(8.)
            .child(
                ui::secondary_button("newer", "Mais recentes", k)
                    .disabled(t.page == 0 || t.loading_history())
                    .on_press(|s: &mut State| {
                        s.puzzles.show_history(s.puzzles.page.saturating_sub(1))
                    }),
            )
            .child(
                ui::secondary_button("older", "Mais antigas", k)
                    .disabled(t.history.len() <= PAGE_SIZE)
                    .on_press(|s: &mut State| s.puzzles.show_history(s.puzzles.page + 1)),
            ),
    );
    ui::page("puzzle-attempts", body, layout.padding(), 780.)
}
