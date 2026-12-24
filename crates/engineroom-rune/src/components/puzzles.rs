use super::{board, icons, ui};
use crate::{
    layout::Layout,
    puzzles::{GOALS, Mode, Screen, Training, signed},
    state::{FrameAnalysis, State},
};
use engineroom_backend::puzzles::Level;
use rune::{Color, El, col, el, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, Select};
use shakmaty::Role;

pub fn view(
    s: &State,
    k: &Kit,
    layout: Layout,
    layers: &mut Vec<El>,
    frame: &FrameAnalysis<'_>,
) -> El {
    match s.puzzles.screen {
        Screen::Home => home(s, k, layout, layers),
        Screen::Training => training(s, k, layout, frame),
        Screen::History => history(s, k, layout),
        Screen::Library => library(s, k, layout),
    }
}

/// A button that also shows its key.
fn shortcut_button(key: &str, title: &str, shortcut: &str, primary: bool, k: &Kit) -> El {
    Button::new(title)
        .variant(if primary {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Neutral
        })
        .control_size(ControlSize::ExtraLarge)
        .shortcut(shortcut)
        .show_shortcut()
        .build(k)
        .key(key)
}
/// The bar of a screen reached from the hub.
fn inner_bar(title: &str, k: &Kit) -> El {
    let back = Button::new("Voltar")
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .shortcut("Esc")
        .show_shortcut()
        .build(k)
        .key("puzzle-home")
        .on_press(|s: &mut State| s.puzzles.home());
    ui::bar(title, Some(back), k)
}
pub(super) fn progress_bar(label: &str, value: f32, color: Color, k: &Kit) -> El {
    let value = value.clamp(0., 1.);
    row()
        .role("progressbar")
        .label(label)
        .range_value(f64::from(value), 0., 1.)
        .w_full()
        .h(6.)
        .radius(3.)
        .fill(k.c.layer_03)
        .child(el().h(6.).radius(3.).grow(value).fill(color))
        .child(el().grow(1. - value))
}
fn metric(label: &str, value: String, k: &Kit) -> El {
    col()
        .grow(1.)
        .gap(4.)
        .child(ui::label(label, 13., k.c.text_muted))
        .child(ui::mono(value, 20., k.c.text_base))
}
/// Level name and XP inside it, over their bar.
fn level(t: &Training, k: &Kit) -> El {
    let level = Level::of(t.score.xp);
    col()
        .gap(8.)
        .child(
            row()
                .center_y()
                .child(ui::label(
                    format!("Nível {}", level.number),
                    15.,
                    k.c.text_base,
                ))
                .child(el().grow(1.))
                .child(ui::label(
                    format!("{} / {} XP", level.earned, level.cost),
                    13.,
                    k.c.text_muted,
                )),
        )
        .child(progress_bar(
            "Progresso do nível",
            level.earned as f32 / level.cost as f32,
            k.c.bg_accent,
            k,
        ))
}
/// Solves of today against the goal, over their bar.
pub(super) fn goal(t: &Training, k: &Kit) -> El {
    let (solved, goal) = t
        .overview
        .as_ref()
        .map_or((0, 0), |o| (o.progress.solved_today, o.goal));
    let reached = goal > 0 && solved >= goal;
    let status = if t.overview.is_none() {
        ui::label("—", 13., k.c.text_muted)
    } else if reached {
        row()
            .center_y()
            .gap(5.)
            .child(rune::icon(&icons::CHECK, 14.).color(k.c.success.fg))
            .child(ui::label(
                format!("Concluída · {solved} acertos"),
                13.,
                k.c.success.fg,
            ))
    } else {
        ui::label(format!("{solved} / {goal} acertos"), 13., k.c.text_muted)
    };
    col()
        .gap(8.)
        .child(
            row()
                .center_y()
                .child(ui::label("Meta de hoje", 15., k.c.text_base))
                .child(el().grow(1.))
                .child(status),
        )
        .child(progress_bar(
            "Progresso da meta diária",
            solved as f32 / goal.max(1) as f32,
            k.c.success.fg,
            k,
        ))
}
fn days(count: u32) -> String {
    format!("{count} {}", if count == 1 { "dia" } else { "dias" })
}
fn clock(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// What the hub and the start page say about today's puzzle.
pub(super) struct DailySummary {
    pub tag: String,
    pub tag_color: Color,
    pub detail: String,
    pub action: &'static str,
    pub available: bool,
}
pub(super) fn daily_summary(t: &Training, k: &Kit) -> DailySummary {
    let resume = t.in_progress(Mode::Daily);
    let daily = t.overview.as_ref().and_then(|o| o.daily.as_ref());
    let result = daily.and_then(|d| d.result.as_ref());
    let solved = result.is_some_and(|(outcome, _)| outcome == "Acerto");
    DailySummary {
        tag: match result {
            Some(_) if solved => "Resolvido".into(),
            Some(_) => "Tentado".into(),
            None => t.overview.as_ref().map_or("", |o| &o.date).to_string(),
        },
        tag_color: if solved {
            k.c.success.fg
        } else {
            k.c.text_muted
        },
        detail: match (daily, result) {
            (_, Some((_, seconds))) if solved => {
                format!("Você acertou em {}. Amanhã tem outro.", clock(*seconds))
            }
            (_, Some(_)) if resume => {
                "O resultado de hoje já conta, mas você pode terminar o puzzle.".into()
            }
            (_, Some(_)) => "Não foi desta vez. Reveja a posição ou volte amanhã.".into(),
            (Some(d), None) => format!(
                "Um puzzle por dia, o mesmo até a meia-noite. Dificuldade {}.",
                d.puzzle.rating
            ),
            (None, None) => "Disponível assim que a biblioteca estiver pronta.".into(),
        },
        action: if resume {
            "Continuar puzzle"
        } else if result.is_some() {
            "Rever puzzle"
        } else {
            "Resolver puzzle"
        },
        available: daily.is_some(),
    }
}

/// The training hub: adaptive training first, then today and what was achieved.
fn home(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let t = &s.puzzles;
    let width = (layout.width - 2. * layout.padding()).min(ui::COLUMN);
    let narrow = width < 560.;
    let muted = |text: String| ui::label(text, 13., k.c.text_muted).wrap().w_full();
    let actions = row()
        .key("puzzle-actions")
        .gap(4.)
        .child(
            ui::ghost_button("puzzle-history", "Tentativas", ControlSize::Large, k)
                .disabled(t.loading_history())
                .on_press(|s: &mut State| s.puzzles.show_history(0)),
        )
        .child(
            ui::ghost_button(
                "puzzle-library",
                if t.importing() {
                    "Atualizando…"
                } else {
                    "Biblioteca"
                },
                ControlSize::Large,
                k,
            )
            .on_press(|s: &mut State| s.puzzles.show_library()),
        );
    // Text beside its button, or over it where both do not fit.
    let beside = |text: El, action: El| {
        if narrow {
            col()
                .w_full()
                .gap(12.)
                .child(text)
                .child(row().child(action))
        } else {
            row()
                .w_full()
                .gap(16.)
                .center_y()
                .child(text.w(0.).grow(1.))
                .child(action)
        }
    };

    let resume = t.in_progress(Mode::Adaptive);
    let adaptive = ui::group(
        beside(
            col()
                .gap(6.)
                .child(ui::label("Treino adaptativo", 24., k.c.text_base))
                .child(muted(format!(
                    "Rating {} · a dificuldade acompanha seus resultados.",
                    t.score.rating
                ))),
            shortcut_button(
                "puzzle-adaptive",
                if resume {
                    "Continuar treino"
                } else {
                    "Treinar agora"
                },
                "1",
                true,
                k,
            )
            .on_press(|s: &mut State| s.puzzles.open_adaptive()),
        ),
        k,
    );

    let summary = daily_summary(t, k);
    let daily = beside(
        col()
            .gap(3.)
            .child(
                row()
                    .gap(8.)
                    .center_y()
                    .child(ui::label("Puzzle diário", 14., k.c.text_base))
                    .child(ui::label(summary.tag, 12., summary.tag_color)),
            )
            .child(muted(summary.detail)),
        shortcut_button("puzzle-daily", summary.action, "2", false, k)
            .disabled(!summary.available)
            .on_press(|s: &mut State| s.puzzles.open_daily()),
    )
    .px(16.);

    let progress = t.overview.as_ref().map(|o| &o.progress);
    let goals = GOALS.map(|n| format!("{n} por dia"));
    let current = t.overview.as_ref().map(|o| format!("{} por dia", o.goal));
    let target = Select::new("puzzle-goal", &goals)
        .label("Acertos por dia")
        .width(132.)
        .current(current.as_deref())
        .open(t.goal_open)
        .on_toggle(|s: &mut State| s.puzzles.goal_open = !s.puzzles.goal_open)
        .on_close(|s: &mut State| s.puzzles.goal_open = false)
        .on_choose(|s: &mut State, choice, _| {
            s.puzzles.goal_open = false;
            if let Some(goal) = GOALS
                .into_iter()
                .find(|n| choice.split(' ').next() == Some(&n.to_string()))
            {
                s.puzzles.set_goal(goal);
            }
        })
        .build(k, layers);
    // Footers share one height, so both bars and both cards line up.
    let foot = |text: String| {
        row()
            .h(32.)
            .gap(8.)
            .center_y()
            .child(muted(text).w(0.).grow(1.))
    };
    let goal_card = ui::group(
        col().gap(12.).child(goal(t, k)).child(
            foot(progress.map_or_else(String::new, |p| {
                if p.days == 0 {
                    "Nenhum dia seguido ainda".into()
                } else {
                    format!("{} seguidos", days(p.days))
                }
            }))
            .child(target),
        ),
        k,
    );
    let next = Level::of(t.score.xp);
    let level_card = ui::group(
        col().gap(12.).child(level(t, k)).child(foot(format!(
            "Faltam {} XP para o nível {}",
            next.cost - next.earned,
            next.number + 1
        ))),
        k,
    );
    let pair = if narrow {
        col().gap(12.).child(goal_card).child(level_card)
    } else {
        row()
            .gap(12.)
            .child(goal_card.w(0.).grow(1.))
            .child(level_card.w(0.).grow(1.))
    };

    let number = |n: Option<u32>| match n {
        None | Some(0) => "—".into(),
        Some(n) => n.to_string(),
    };
    let rating = |n: Option<i32>| n.map_or("—".into(), |n| n.to_string());
    let mut records = ui::rows();
    for (label, value) in [
        ("Maior rating", rating(progress.and_then(|p| p.best_rating))),
        (
            "Puzzle mais difícil",
            rating(progress.and_then(|p| p.hardest)),
        ),
        ("Acertos seguidos", number(progress.map(|p| p.best_streak))),
        ("Acertos em um dia", number(progress.map(|p| p.best_day))),
        ("Dias seguidos", number(progress.map(|p| p.best_days))),
        ("Tentativas", t.score.tries.to_string()),
        ("XP total", t.score.xp.to_string()),
    ] {
        records = records.child(
            ui::line(
                row()
                    .center_y()
                    .child(ui::label(label, 14., k.c.text_muted))
                    .child(el().grow(1.))
                    .child(ui::mono(value, 14., k.c.text_base)),
                false,
                k,
            )
            .key(format!("record-{label}")),
        );
    }
    let records = col()
        .gap(6.)
        .child(ui::section_title("Recordes e totais", k))
        .child(records)
        .key("puzzle-records");
    let mut content = col()
        .gap(ui::PAGE_GAP)
        .child(adaptive.key("puzzle-modes"))
        .child(daily.key("puzzle-today"))
        .child(pair.key("puzzle-progress"))
        .child(records);
    if !t.status.is_empty() {
        content = content.child(muted(t.status.clone()).role("status").key("puzzle-status"));
    }
    ui::screen(
        ui::bar("Puzzles", Some(actions), k),
        ui::page("puzzles-home", content, layout.padding(), ui::COLUMN),
    )
}

fn training(s: &State, k: &Kit, layout: Layout, frame: &FrameAnalysis<'_>) -> El {
    let t = &s.puzzles;
    let r = &t.round;
    let width = (layout.width - 2. * layout.padding()).min(1160.);
    let stacked = width < 640.;
    let bar = inner_bar(
        match t.mode {
            Mode::Adaptive => "Treino adaptativo",
            Mode::Daily => "Puzzle diário",
        },
        k,
    );
    let mut content = col().gap(16.);
    let muted = |text: String| ui::label(text, 14., k.c.text_muted).wrap();
    if let Some(error) = &t.fetch_error {
        content = content.child(
            col()
                .gap(10.)
                .key("puzzle-error")
                .child(ui::error_callout(
                    &format!("Não foi possível carregar o próximo puzzle. {error}"),
                    k,
                ))
                .child(
                    row()
                        .gap(8.)
                        .flex_wrap()
                        .child(
                            shortcut_button("puzzle-retry", "Tentar de novo", "N", true, k)
                                .on_press(|s: &mut State| s.puzzles.open_adaptive()),
                        )
                        .child(
                            ui::secondary_button("puzzle-error-library", "Abrir biblioteca", k)
                                .on_press(|s: &mut State| s.puzzles.show_library()),
                        ),
                ),
        );
    }
    if let Some(p) = &r.current {
        let done = p.line.is_empty();
        let title = if done {
            "Puzzle concluído"
        } else if r.plays_black() {
            "Pretas jogam"
        } else {
            "Brancas jogam"
        };
        let marker = if !done {
            Some(
                el().size(18., 18.)
                    .radius(9.)
                    .border(2., k.c.text_muted)
                    .fill(if r.plays_black() {
                        rune::color::hex("#0c0a09").unwrap()
                    } else {
                        rune::color::hex("#faf6ed").unwrap()
                    }),
            )
        } else {
            (!r.failed).then(|| rune::icon(&icons::CHECK, 18.).color(k.c.success.fg))
        };
        let turn =
            row()
                .center_y()
                .gap(10.)
                .children(marker)
                .child(ui::label(title, 21., k.c.text_base));
        let remaining = 1. - (r.seconds as f32 / r.target.max(1) as f32).min(1.);
        let bar = progress_bar(
            "Tempo para o bônus de velocidade",
            remaining,
            k.c.bg_accent,
            k,
        );
        let mut panel = col().gap(14.);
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
                if !r.practice {
                    top = top.child(ui::mono(clock(r.seconds), 18., k.c.text_base).key("clock"));
                }
                top = top.child(
                    ui::secondary_button(
                        "compact-hint",
                        if r.hint == 0 { "Dica" } else { "Destino" },
                        k,
                    )
                    .disabled(r.hint >= 2 || r.promotion.is_some())
                    .on_press(|s: &mut State| s.puzzles.press_help()),
                )
            }
            content = content.child(top.key("puzzle-compact"));
        } else {
            panel = panel.child(turn);
        }
        panel = panel.child(muted(if done {
            format!("Puzzle #{}  ·  Rating {}", p.id, p.rating)
        } else {
            "Encontre a melhor continuação.".into()
        }));
        if !r.practice {
            let bonus = if r.failed {
                "Sem bônus".into()
            } else if done {
                "Tempo".into()
            } else {
                format!("Bônus até {}", clock(r.target))
            };
            panel = panel.child(ui::rule(k)).child(
                col()
                    .gap(12.)
                    .key("puzzle-clock")
                    .child(
                        row()
                            .center_y()
                            .child(ui::mono(clock(r.seconds), 22., k.c.text_base))
                            .child(el().grow(1.))
                            .child(muted(bonus)),
                    )
                    .children((!done && !r.failed).then_some(bar)),
            );
        }
        if !r.feedback.is_empty() {
            let feedback = ui::label(
                &r.feedback,
                15.,
                if r.failed && !r.practice && !done && r.hint == 0 {
                    k.c.danger.fg
                } else if r.failed {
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
                        "Rating {}   ·   Nível {}   ·   Bônus até {}",
                        t.score.rating,
                        Level::of(t.score.xp).number,
                        clock(r.target)
                    ),
                    15.,
                    k.c.text_muted,
                )
                .key("puzzle-summary"),
            );
        }
        if !r.notice.is_empty() {
            let notice = row()
                .gap(10.)
                .center_y()
                .w_full()
                .px(12.)
                .py(10.)
                .radius(k.radius.md)
                .fill(k.c.success.fg.alpha(0.13))
                .child(rune::icon(&icons::STAR, 20.).color(k.c.success.fg))
                .child(
                    ui::label(&r.notice, 15., k.c.text_base)
                        .role("status")
                        .wrap()
                        .grow(1.)
                        .min_w(0.),
                )
                .key("puzzle-notice");
            if stacked {
                content = content.child(notice)
            } else {
                panel = panel.child(notice)
            }
        }
        if let Some(index) = r.promotion {
            let mut buttons = row().gap(6.).flex_wrap();
            for (i, (role, name)) in [
                (Role::Queen, "Dama"),
                (Role::Rook, "Torre"),
                (Role::Bishop, "Bispo"),
                (Role::Knight, "Cavalo"),
            ]
            .into_iter()
            .enumerate()
            {
                buttons = buttons.child(
                    shortcut_button(name, name, &(i + 1).to_string(), false, k)
                        .on_press(move |s: &mut State| s.puzzles.click(index, Some(role))),
                );
            }
            let choice = col()
                .gap(8.)
                .key("puzzle-promotion")
                .child(ui::label("Promover para", 14., k.c.text_base))
                .child(buttons.child(
                    shortcut_button("promotion-cancel", "Cancelar", "Esc", false, k).on_press(
                        |s: &mut State| {
                            s.puzzles.key(&rune::Key::Escape, false);
                        },
                    ),
                ));
            if stacked {
                content = content.child(choice)
            } else {
                panel = panel.child(choice);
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
            if t.mode == Mode::Daily {
                panel = panel.child(
                    ui::secondary_button("puzzle-again", "Tentar de novo sem pontuar", k)
                        .on_press(|s: &mut State| s.puzzles.retry_daily()),
                );
            }
            if !s.preferences.reduced_motion {
                panel = panel.child(
                    shortcut_button("puzzle-replay", "Rever lances", "R", false, k)
                        .on_press(|s: &mut State| s.puzzles.replay()),
                );
            }
        } else {
            let hint = shortcut_button(
                "puzzle-hint",
                if r.hint == 0 { "Dica" } else { "Destino" },
                "H",
                false,
                k,
            )
            .disabled(r.hint >= 2 || r.promotion.is_some())
            .on_press(|s: &mut State| s.puzzles.press_help());
            panel = panel.child(
                row()
                    .key("puzzle-help")
                    .gap(8.)
                    .flex_wrap()
                    .child(hint)
                    .child(
                        shortcut_button("puzzle-reveal", "Ver solução", "S", false, k)
                            .disabled(r.promotion.is_some())
                            .on_press(|s: &mut State| s.puzzles.press_reveal()),
                    ),
            );
            if !r.failed {
                panel = panel.child(
                    ui::label("Dica ou solução conta como derrota.", 12., k.c.text_muted)
                        .wrap()
                        .key("puzzle-warning"),
                );
            }
        }
        panel = panel.child(
            shortcut_button("puzzle-flip", "Virar tabuleiro", "F", false, k)
                .on_press(|s: &mut State| s.puzzles.round.flipped = !s.puzzles.round.flipped),
        );
        if t.mode == Mode::Adaptive {
            panel = panel.child(
                row()
                    .key("auto-row")
                    .center_y()
                    .gap(8.)
                    .child(ui::label("Avançar ao acertar", 14., k.c.text_base))
                    .child(ui::label("A", 14., k.c.text_muted).a11y_hidden())
                    .child(el().grow(1.))
                    .child(ui::switch(
                        "puzzle-auto",
                        "Avançar ao acertar",
                        t.auto_next,
                        |s: &mut State| s.puzzles.toggle_auto(),
                        k,
                    )),
            );
        }
        let mut history = row().gap(5.).w_full();
        for i in 0..10 {
            let color = match t.results.get(i) {
                Some(true) => k.c.success.fg,
                Some(false) => k.c.danger.fg,
                None => k.c.layer_03,
            };
            history = history.child(el().grow(1.).h(6.).radius(3.).fill(color));
        }
        let stats = col()
            .gap(14.)
            .child(ui::section_title("Nesta sessão", k))
            .child(
                row()
                    .gap(12.)
                    .child(metric("Acertos", format!("{}/{}", t.wins, t.attempts), k))
                    .child(metric("Sequência", t.streak.to_string(), k)),
            )
            .child(history)
            .child(ui::rule(k))
            .child(
                row()
                    .center_y()
                    .child(ui::label("Rating", 15., k.c.text_base))
                    .child(el().grow(1.))
                    .child(ui::mono(t.score.rating.to_string(), 18., k.c.text_base)),
            )
            .child(level(t, k))
            .child(goal(t, k));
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
    } else if t.fetch_error.is_none() {
        content = content
            .child(muted(if t.busy() || t.waiting() || t.total > 0 {
                "Preparando o próximo puzzle…".into()
            } else {
                "A biblioteca de puzzles não está disponível.".into()
            }))
            .child(
                ui::secondary_button("puzzle-library", "Abrir biblioteca", k)
                    .on_press(|s: &mut State| s.puzzles.show_library()),
            );
    }
    if !t.status.is_empty() {
        content = content.child(muted(t.status.clone()).key("puzzle-status"));
    }
    ui::screen(
        bar,
        ui::page("puzzles-page", content, layout.padding(), 1160.),
    )
}

fn library(s: &State, k: &Kit, layout: Layout) -> El {
    let t = &s.puzzles;
    let muted = |text: String| ui::label(text, 14., k.c.text_muted).wrap();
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
    ui::screen(
        inner_bar("Biblioteca", k),
        ui::page(
            "puzzles-page",
            ui::group(library.child(actions), k),
            layout.padding(),
            ui::COLUMN,
        ),
    )
}

fn next_button(s: &State, k: &Kit) -> El {
    let title = match s.puzzles.mode {
        Mode::Adaptive => "Próximo puzzle",
        Mode::Daily => "Treino adaptativo",
    };
    // A pending save only delays it, so the press is never lost.
    shortcut_button("puzzle-next", title, "N", true, k)
        .on_press(|s: &mut State| s.puzzles.open_adaptive())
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
    use engineroom_backend::puzzles::PAGE_SIZE;
    let t = &s.puzzles;
    let mut body = col().gap(ui::PAGE_GAP);
    if let Some(error) = &t.history_error {
        body = body.child(ui::error_callout(error, k));
    } else if t.loading_history() {
        body = body.child(ui::label("Carregando…", 15., k.c.text_muted));
    } else if t.history.is_empty() {
        body = body.child(ui::empty_state(
            "Nenhuma tentativa ainda",
            Some("Resolva um puzzle para ver seus resultados aqui."),
            Some(
                row().child(
                    ui::primary_button("history-start", "Treinar agora", k)
                        .on_press(|s: &mut State| s.puzzles.open_adaptive()),
                ),
            ),
            Some(&icons::HISTORY),
            k,
        ));
    } else {
        let mut list = ui::rows();
        for (i, a) in t.history.iter().take(PAGE_SIZE).enumerate() {
            let color = match a.outcome.as_str() {
                "Acerto" => k.c.success.fg,
                "Erro" => k.c.danger.fg,
                _ => k.c.text_base,
            };
            let mut detail = format!(
                "Dificuldade {} · {} · #{}",
                a.difficulty,
                clock(a.seconds),
                a.id
            );
            if a.xp > 0 {
                detail.push_str(&format!(" · +{} XP", a.xp));
            }
            list = list.child(
                ui::line(
                    row()
                        .center_y()
                        .gap(12.)
                        .child(ui::label(&a.outcome, 14., color).w(76.))
                        .child(
                            col()
                                .w(0.)
                                .grow(1.)
                                .child(ui::label(detail, 13., k.c.text_muted).truncate()),
                        )
                        .child(
                            ui::mono(signed(a.delta), 14., k.c.text_base)
                                .label(format!("{} de rating", signed(a.delta))),
                        )
                        .child(ui::label(&a.date, 12., k.c.text_muted)),
                    false,
                    k,
                )
                .key(format!("attempt-{i}")),
            );
        }
        body = body.child(list);
    }
    if t.page > 0 || t.history.len() > PAGE_SIZE {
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
    }
    ui::screen(
        inner_bar("Tentativas", k),
        ui::page("puzzle-attempts", body, layout.padding(), ui::COLUMN),
    )
}
