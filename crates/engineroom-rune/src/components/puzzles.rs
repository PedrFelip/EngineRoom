use super::{
    board, charts,
    icon_motion::{self, Spot},
    icons, ui,
};
use crate::{
    layout::Layout,
    puzzles::{GOALS, Mode, Screen, Training, signed},
    state::{FrameAnalysis, State},
};
use engineroom_backend::puzzles::{Level, Overview, Topics};
use rune::{Anim, Color, Curve, Easing, El, TextStyle, Transition, Tx, col, el, row, text};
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
    ui::action(
        key,
        Button::new(title)
            .variant(if primary {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Neutral
            })
            .control_size(ControlSize::ExtraLarge)
            .shortcut(shortcut)
            .show_shortcut(),
        k,
    )
}

/// Changes the screen and lands the focus with it: see [`land`].
fn go(s: &mut State, tx: &mut Tx, open: impl FnOnce(&mut Training)) {
    let from = s.puzzles.screen;
    open(&mut s.puzzles);
    land(s, tx, from);
}

/// Puts the focus on the screen that replaced `from`. The control that brought
/// it is gone, and Rune would hand its focus to the sidebar's edge. The keyboard
/// gets the way back, or the control it left from; the pointer gets nothing, so
/// the page's shortcuts answer.
pub(crate) fn land(s: &mut State, tx: &mut Tx, from: Screen) {
    let t = &mut s.puzzles;
    if t.screen == from || t.screen == Screen::Training {
        // A round lands its own focus, on the board.
        return;
    }
    if !tx.focus_visible() {
        return tx.blur();
    }
    let key = match (t.screen, from) {
        (Screen::Library | Screen::History, _) => "puzzle-home".into(),
        (_, Screen::Library) => "puzzle-library".into(),
        (_, Screen::History) => "puzzle-history".into(),
        _ => match (t.mode, t.topic) {
            (Mode::Daily, _) => "puzzle-daily".into(),
            (Mode::Topic, Some(topic)) => format!("topic-{topic}"),
            _ => "puzzle-adaptive".to_owned(),
        },
    };
    t.focus = None;
    tx.focus(key, true);
}

/// The promotion choice is over: the keyboard goes back to the board with it.
pub(crate) fn promoted(s: &mut State, tx: &mut Tx) {
    if tx.focus_visible() {
        board::focus(s, tx);
    }
}

/// Shows the moves of a finished puzzle again: played by the clock or, with
/// reduced motion, one press at a time.
pub(crate) fn replay(s: &mut State, tx: &mut Tx) {
    s.puzzles.replay();
    if s.preferences.reduced_motion {
        s.puzzles.round.motion.hold();
        if tx.focus_visible() {
            tx.focus("replay-next", true);
        }
    }
}

/// The controls of a replay held at one move.
fn replay_steps((at, count): (usize, usize), k: &Kit) -> El {
    let last = at == count;
    row()
        .key("puzzle-replay-steps")
        .role("group")
        .label("Rever lances")
        .center_y()
        .flex_wrap()
        .gap(8.)
        .child(
            ui::secondary_button("replay-previous", "Anterior", k)
                .disabled(at == 1)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.puzzles.round.motion.step(false);
                    // The first move disables this button.
                    if tx.focus_visible() && s.puzzles.round.motion.held().is_some_and(|h| h.0 == 1)
                    {
                        tx.focus("replay-next", true);
                    }
                }),
        )
        .child(
            ui::label(format!("Lance {at} de {count}"), 14., k.c.text_base)
                .key("replay-position")
                .role("status"),
        )
        .child(
            ui::secondary_button("replay-next", if last { "Concluir" } else { "Próximo" }, k)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.puzzles.round.motion.step(true);
                    if s.puzzles.round.motion.held().is_none() && tx.focus_visible() {
                        tx.focus("puzzle-replay", true);
                    }
                }),
        )
}

/// Reads the library and the progress again after a failure.
fn retry_library(k: &Kit) -> El {
    ui::secondary_button("puzzle-library-retry", "Tentar de novo", k)
        .on_press(State::retry_puzzle_library)
}

/// The bar of a screen reached from the hub.
fn inner_bar(title: &str, k: &Kit) -> El {
    let back = ui::action(
        "puzzle-home",
        ui::escape_button("Voltar")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large),
        k,
    )
    .on_press(|s: &mut State, tx: &mut Tx| go(s, tx, Training::home));
    ui::bar(title, Some(back), k)
}
pub(super) fn progress_bar(label: &str, value: f32, color: Color, k: &Kit) -> El {
    progress_line(label, value, 6., color, k)
}
/// The progress bar at another thickness.
pub(super) fn progress_line(label: &str, value: f32, height: f32, color: Color, k: &Kit) -> El {
    let value = value.clamp(0., 1.);
    row()
        .role("progressbar")
        .label(label)
        .range_value(f64::from(value), 0., 1.)
        .w_full()
        .h(height)
        .radius(height / 2.)
        .fill(k.c.layer_03)
        .child(el().h(height).radius(height / 2.).grow(value).fill(color))
        .child(el().grow(1. - value))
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
/// The current run of training days.
pub(super) fn streak(count: u32) -> String {
    match count {
        0 => "Resolva um puzzle para começar uma sequência".into(),
        1 => "1 dia de sequência".into(),
        _ => format!("{} seguidos", days(count)),
    }
}
/// The position of a puzzle, from the side that solves it.
pub(super) fn daily_board(puzzle: &engineroom_backend::puzzles::Puzzle, size: f32) -> El {
    use shakmaty::Position;
    let black = puzzle.position.turn().is_black();
    board::read_only(
        "daily",
        crate::game::pieces(&puzzle.position),
        Some(crate::review_data::squares(puzzle.last)),
        black,
        size,
        format!(
            "Puzzle diário, {} jogam",
            if black { "pretas" } else { "brancas" }
        ),
    )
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

/// Content width below which the panels stack.
const WIDE: f32 = 860.;

/// The rating, where it came from and the button that moves it.
fn rating_card(t: &Training, width: f32, curve: f32, k: &Kit) -> El {
    let inner = width - ui::CARD_PADDING * 2.;
    let muted = |text: &str| ui::note(text, k);
    let o = t.overview.as_ref().filter(|o| !o.days.is_empty());
    let change = o.map(|o| t.score.rating - o.rating_before);
    // Until the attempts are read there is no rating to state.
    let known = t.overview.is_some();
    let rating = if known {
        t.score.rating.to_string()
    } else {
        "—".into()
    };
    let mut head = row().w_full().flex_wrap().items_end().gap(12.).child(
        rune::text(rating.clone())
            .font(rune::TextStyle::new(44., 600.))
            .color(k.c.text_base)
            .key("puzzle-rating")
            .label(format!("Rating {rating}")),
    );
    if let Some(change) = change {
        let (text, color) = match change {
            0 => ("sem mudança em 30 dias".into(), k.c.text_muted),
            _ if change > 0 => (format!("{} em 30 dias", signed(change)), k.c.success.fg),
            _ => (format!("{} em 30 dias", signed(change)), k.c.danger.fg),
        };
        head = head.child(
            ui::label(text, 14., color)
                .key("puzzle-rating-change")
                .pb(8.),
        );
    }
    let chart = o
        .and_then(|o| charts::rating_curve(&o.days, o.today, inner, curve, k))
        .unwrap_or_else(|| {
            col()
                .w_full()
                .h(curve.min(72.))
                .justify_center()
                .child(muted(if known {
                    "A curva do seu rating aparece aqui depois de dois dias de treino."
                } else {
                    "Seus resultados ainda não foram carregados."
                }))
        });
    let title = if t.in_progress(Mode::Adaptive) {
        "Continuar treino"
    } else {
        "Treinar agora"
    };
    ui::card(
        col()
            .w_full()
            .h_full()
            .child(ui::card_title("Seu rating", k))
            .child(head.mt(6.))
            .child(chart.key("puzzle-curve").mt(12.))
            .child(el().grow(1.).min_h(16.))
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .center_y()
                    .gap(12.)
                    .child(
                        shortcut_button("puzzle-adaptive", title, "1", true, k)
                            .on_press(|s: &mut State| s.puzzles.open_adaptive()),
                    )
                    .child(
                        muted("A dificuldade acompanha seus resultados.")
                            .grow(1.)
                            .w(0.)
                            .min_w(180.),
                    ),
            ),
        k,
    )
}

/// Today's puzzle, with its position beside or over what is said about it.
fn daily_card(s: &State, size: f32, stacked: bool, k: &Kit) -> El {
    use shakmaty::Position;
    let t = &s.puzzles;
    let summary = daily_summary(t, k);
    let daily = t.overview.as_ref().and_then(|o| o.daily.as_ref());
    let title = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(
            icon_motion::card(
                s,
                Spot::Daily,
                ui::card_title("Puzzle diário", k).grow(1.).min_w(0.),
                k,
            )
            .grow(1.)
            .min_w(0.),
        )
        .child(ui::label(summary.tag, 13., summary.tag_color));
    let detail = match daily {
        Some(daily) if daily.result.is_none() => format!(
            "Dificuldade {} · {} jogam",
            daily.puzzle.rating,
            if daily.puzzle.position.turn().is_black() {
                "pretas"
            } else {
                "brancas"
            }
        ),
        _ => summary.detail,
    };
    let detail = ui::label(detail, 13., k.c.text_muted).wrap().w_full();
    let button = shortcut_button("puzzle-daily", summary.action, "2", false, k)
        .disabled(!summary.available)
        .opacity(if summary.available { 1. } else { 0.45 })
        .on_press(|s: &mut State| s.puzzles.open_daily());
    let board = daily.map(|daily| daily_board(&daily.puzzle, size).key("puzzle-daily-board"));
    let content = if stacked {
        row().w_full().gap(16.).center_y().children(board).child(
            col()
                .grow(1.)
                .w(0.)
                .gap(12.)
                .child(title)
                .child(detail)
                .child(row().child(button)),
        )
    } else {
        col()
            .w_full()
            .h_full()
            .gap(12.)
            .child(title)
            .children(board.map(|board| row().w_full().justify_center().child(board)))
            .child(detail)
            .child(el().grow(1.))
            .child(button.w_full())
    };
    icon_motion::bind(ui::card(content, k), Spot::Daily)
}

fn goal_menu(t: &Training, o: &Overview, k: &Kit, layers: &mut Vec<El>) -> El {
    let goals = GOALS.map(|n| format!("{n} por dia"));
    let current = format!("{} por dia", o.goal);
    Select::new("puzzle-goal", &goals)
        .label("Meta de acertos por dia")
        .width(132.)
        .current(Some(&current))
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
        .build(k, layers)
}

/// Solves per day against the goal, and the menu that changes it.
fn week_card(s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let t = &s.puzzles;
    let o = t.overview.as_ref();
    let (solved, goal) = o.map_or((0, 0), |o| (o.progress.solved_today, o.goal));
    let (status, color) = match o {
        None => (
            "Seus resultados ainda não foram carregados.".into(),
            k.c.text_muted,
        ),
        Some(_) if goal > 0 && solved >= goal => (
            format!("Meta de hoje concluída · {solved} acertos"),
            k.c.success.fg,
        ),
        Some(_) => (format!("{solved} de {goal} acertos hoje"), k.c.text_muted),
    };
    icon_motion::bind(
        ui::card(
            col()
                .w_full()
                .gap(14.)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(12.)
                        .child(
                            col()
                                .grow(1.)
                                .w(0.)
                                .gap(2.)
                                .child(icon_motion::card(
                                    s,
                                    Spot::Goal,
                                    ui::card_title("Esta semana", k),
                                    k,
                                ))
                                .child(
                                    ui::label(status, 13., color)
                                        .key("puzzle-goal-status")
                                        .wrap()
                                        .w_full(),
                                ),
                        )
                        .children(o.map(|o| goal_menu(t, o, k, layers))),
                )
                .children(o.map(|o| charts::week_bars(&o.days, o.today, goal, 124., k))),
            k,
        ),
        Spot::Goal,
    )
}

/// The level as a ring, the run of days and the door to the records.
fn level_card(s: &State, k: &Kit) -> El {
    let t = &s.puzzles;
    let muted = |text: String| ui::note(text, k);
    if t.overview.is_none() {
        return ui::card(
            col()
                .w_full()
                .gap(2.)
                .child(ui::card_title("Nível", k))
                .child(muted("Seu nível ainda não foi carregado.".into())),
            k,
        );
    }
    let level = Level::of(t.score.xp);
    let progress = t.overview.as_ref().map(|o| &o.progress);
    let run = progress.map_or_else(String::new, |p| {
        if p.best_days > p.days.max(1) {
            format!("{} · recorde de {}", streak(p.days), p.best_days)
        } else {
            streak(p.days)
        }
    });
    icon_motion::bind(
        ui::card(
            col()
                .w_full()
                .h_full()
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            icon_motion::card(
                                s,
                                Spot::Level,
                                ui::card_title(&format!("Nível {}", level.number), k)
                                    .grow(1.)
                                    .min_w(0.),
                                k,
                            )
                            .grow(1.)
                            .min_w(0.),
                        )
                        .child(
                            ui::ghost_button(
                                "puzzle-records",
                                if t.records_open {
                                    "Ocultar recordes"
                                } else {
                                    "Ver recordes"
                                },
                                ControlSize::Large,
                                k,
                            )
                            .expanded(t.records_open)
                            // The longer name would spill while the width caught up.
                            .frame_motion(Anim::INSTANT)
                            .on_press(|s: &mut State| {
                                s.puzzles.records_open = !s.puzzles.records_open;
                            }),
                        ),
                )
                .child(el().grow(1.).min_h(12.))
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(16.)
                        .child(charts::ring(
                            level.earned as f32 / level.cost as f32,
                            96.,
                            ui::label(level.number.to_string(), 24., k.c.text_base),
                            "Progresso do nível",
                            k,
                        ))
                        .child(
                            col()
                                .grow(1.)
                                .w(0.)
                                .gap(4.)
                                .child(ui::label(
                                    format!("{} / {} XP", level.earned, level.cost),
                                    15.,
                                    k.c.text_base,
                                ))
                                .child(muted(format!(
                                    "Faltam {} XP para o nível {}",
                                    level.cost - level.earned,
                                    level.number + 1
                                )))
                                .child(muted(run)),
                        ),
                )
                .child(el().grow(1.)),
            k,
        ),
        Spot::Level,
    )
}

/// Columns of the records in a card with `inner` width for them: as many as fit,
/// or fewer when that keeps the last line from holding a single record.
fn record_columns(inner: f32, count: usize) -> usize {
    let fit = ((inner + RECORD_GAP) / (RECORD_WIDTH + RECORD_GAP)) as usize;
    let fit = fit.clamp(1, count.max(1));
    (2..=fit)
        .rev()
        .find(|columns| count % columns != 1)
        .unwrap_or(fit)
}
const RECORD_WIDTH: f32 = 132.;
const RECORD_GAP: f32 = 20.;

/// Best results ever and running totals, in a card `width` wide.
fn records_card(s: &State, width: f32, k: &Kit) -> El {
    let t = &s.puzzles;
    let progress = t.overview.as_ref().map(|o| &o.progress);
    let number = |n: Option<u32>| match n {
        None | Some(0) => "—".into(),
        Some(n) => n.to_string(),
    };
    let rating = |n: Option<i32>| n.map_or("—".into(), |n| n.to_string());
    let records = [
        ("Maior rating", rating(progress.and_then(|p| p.best_rating))),
        (
            "Puzzle mais difícil",
            rating(progress.and_then(|p| p.hardest)),
        ),
        ("Acertos seguidos", number(progress.map(|p| p.best_streak))),
        ("Acertos em um dia", number(progress.map(|p| p.best_day))),
        ("Dias seguidos", number(progress.map(|p| p.best_days))),
        ("Tentativas com rating", t.score.tries.to_string()),
        ("XP total", t.score.xp.to_string()),
    ];
    let inner = width - ui::CARD_PADDING * 2.;
    let columns = record_columns(inner, records.len()) as f32;
    let cell = ((inner - RECORD_GAP * (columns - 1.)) / columns).floor();
    let records = records.map(|(label, value)| {
        ui::metric(label, value, k.c.text_base, k)
            .key(format!("record-{label}"))
            .w(cell)
    });
    icon_motion::bind(
        ui::card(
            col()
                .w_full()
                .gap(16.)
                .child(icon_motion::card(
                    s,
                    Spot::Records,
                    ui::card_title("Recordes e totais", k),
                    k,
                ))
                .child(row().w_full().flex_wrap().gap(RECORD_GAP).children(records)),
            k,
        ),
        Spot::Records,
    )
}

/// One theme at a time, for whoever wants to insist on it.
fn topics_card(t: &Training, topics: &Topics, k: &Kit) -> El {
    let current = t.topic.filter(|_| t.in_progress(Mode::Topic));
    let chips = topics.iter().map(|topic| {
        let name = topic_name(topic);
        let title = if current == Some(topic) {
            format!("{name} · continuar")
        } else {
            name.to_owned()
        };
        ui::chip_button(&format!("topic-{topic}"), &title, k)
            .on_press(move |s: &mut State| s.puzzles.open_topic(topic))
    });
    ui::card(
        col()
            .w_full()
            .gap(14.)
            .child(
                col()
                    .gap(2.)
                    .child(ui::card_title("Treinar por tema", k))
                    .child(
                        ui::label(
                            "Conta para a meta, os dias seguidos e o XP. O rating não muda.",
                            13.,
                            k.c.text_muted,
                        )
                        .wrap()
                        .w_full(),
                    ),
            )
            .child(row().w_full().flex_wrap().gap(8.).children(chips)),
        k,
    )
}

/// The training hub: how the rating is going and what to train now.
fn home(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let t = &s.puzzles;
    let width = (layout.width - 2. * layout.padding()).min(ui::PANEL_WIDTH);
    let stacked = width < WIDE;
    let actions = row()
        .key("puzzle-actions")
        .gap(4.)
        .child(
            ui::ghost_button("puzzle-history", "Tentativas", ControlSize::Large, k)
                .disabled(t.loading_history())
                .on_press(|s: &mut State, tx: &mut Tx| go(s, tx, |t| t.show_history(0))),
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
            .on_press(|s: &mut State, tx: &mut Tx| go(s, tx, Training::show_library)),
        );
    let mut content = col().w_full().gap(ui::PANEL_GAP);
    let failed = t.unread();
    if failed {
        content = content.child(
            ui::failure(
                &format!("Não foi possível carregar seus puzzles: {}", t.status),
                Some(retry_library(k)),
                k,
            )
            .key("puzzle-status"),
        );
    } else if !t.status.is_empty() {
        content = content.child(
            ui::note(t.status.clone(), k)
                .role("status")
                .key("puzzle-status"),
        );
    }
    content = if stacked {
        content
            .child(rating_card(t, width, 132., k).key("puzzle-modes"))
            .child(daily_card(s, 160., true, k).key("puzzle-today"))
            .children((!failed).then(|| week_card(s, k, layers).key("puzzle-week")))
            .children((!failed).then(|| level_card(s, k).key("puzzle-level")))
    } else {
        // Two rows of panels and the topics fit a window of usual height.
        let board = ((layout.height * 0.25).clamp(160., 232.) / 8.).floor() * 8.;
        let rating = ((width - ui::PANEL_GAP) * 7. / 11.).floor();
        content
            .child(
                ui::split(
                    width,
                    [
                        (
                            rating_card(t, rating, board - 24., k).key("puzzle-modes"),
                            7.,
                        ),
                        (daily_card(s, board, false, k).key("puzzle-today"), 4.),
                    ],
                )
                .key("puzzle-head"),
            )
            // One message says it all when nothing could be read.
            .children((!failed).then(|| {
                ui::split(
                    width,
                    [
                        (week_card(s, k, layers).key("puzzle-week"), 7.),
                        (level_card(s, k).key("puzzle-level"), 4.),
                    ],
                )
                .key("puzzle-progress")
            }))
    };
    if t.records_open {
        content = content.child(ui::disclosed(
            records_card(s, width, k).key("puzzle-records-list"),
        ));
    }
    if let Some(o) = t.overview.as_ref().filter(|o| !o.topics.is_empty()) {
        content = content.child(topics_card(t, &o.topics, k).key("puzzle-topics"));
    }
    ui::screen(
        ui::bar("Puzzles", Some(actions), k),
        ui::page("puzzles-home", content, layout.padding(), ui::PANEL_WIDTH),
    )
}

/// Height of the line of actions under the compact board.
const COMPACT_TOOLS: f32 = 40.;

fn training(s: &State, k: &Kit, layout: Layout, frame: &FrameAnalysis<'_>) -> El {
    let t = &s.puzzles;
    let r = &t.round;
    let width = (layout.width - 2. * layout.padding()).min(1160.);
    let stacked = width < 640.;
    let bar = inner_bar(
        &match (t.mode, t.topic) {
            (Mode::Daily, _) => "Puzzle diário".into(),
            (Mode::Topic, Some(topic)) => format!("Tema: {}", topic_name(topic)),
            _ => "Treino adaptativo".to_owned(),
        },
        k,
    );
    let mut content = col().gap(16.);
    let muted = |text: String| ui::label(text, 14., k.c.text_muted).wrap();
    if let Some(error) = &t.fetch_error {
        content = content.child(
            ui::failure(
                &format!("Não foi possível carregar o próximo puzzle. {error}"),
                Some(
                    row()
                        .gap(8.)
                        .flex_wrap()
                        .child(
                            shortcut_button(
                                "puzzle-retry",
                                "Tentar de novo",
                                crate::shortcuts::NEXT,
                                true,
                                k,
                            )
                            .on_press(|s: &mut State| s.puzzles.open_next()),
                        )
                        .child(
                            ui::secondary_button("puzzle-error-library", "Abrir biblioteca", k)
                                .on_press(|s: &mut State, tx: &mut Tx| {
                                    go(s, tx, Training::show_library)
                                }),
                        ),
                ),
                k,
            )
            .key("puzzle-error"),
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
        let turn = row().center_y().gap(10.).children(marker).child(
            text(title)
                .font(TextStyle::new(21., 600.))
                .color(k.c.text_base),
        );
        let remaining = 1. - (r.seconds as f32 / r.target.max(1) as f32).min(1.);
        let bar = progress_bar(
            "Tempo para o bônus de velocidade",
            remaining,
            k.c.bg_accent,
            k,
        );
        let mut panel = col().gap(14.);
        // Compact: what acts on the board stays right under it, in view.
        let mut tools = row()
            .key("puzzle-tools")
            .w_full()
            .min_h(COMPACT_TOOLS)
            .center_y()
            .justify_center()
            .flex_wrap()
            .gap(8.);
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
        // Compact: what is said over the board always takes the same room, so
        // an answer never moves the position.
        let mut said = col().w_full().gap(6.).min_h(52.).justify_center();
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
            if !stacked {
                panel = panel.child(feedback)
            } else if r.notice.is_empty() {
                said = said.child(feedback)
            }
        } else if stacked {
            said = said.child(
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
            // Over the board it also carries the result it came with.
            let result = stacked && !r.feedback.is_empty();
            let (first, second) = if result {
                (
                    ui::notice_title(&r.feedback, k).key("puzzle-feedback"),
                    Some(ui::note(&r.notice, k).color(k.c.text_base)),
                )
            } else {
                (ui::notice_title(&r.notice, k), None)
            };
            let notice = ui::notice(
                ui::Tone::Success,
                rune::icon(&icons::STAR, 20.).color(k.c.success.fg),
                first,
                second,
                k,
            )
            .role("status")
            .key("puzzle-notice")
            // A level or a finished goal is rare: it may arrive with some weight.
            .transition(Transition::scale(0.95).combined(Transition::opacity()))
            .transition_motion(
                Curve::tween(0.24, Easing::ENTER),
                Curve::tween(0.12, Easing::ENTER),
            );
            if stacked {
                said = said.child(notice)
            } else {
                panel = panel.child(notice)
            }
        }
        let mut over = None;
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
                    shortcut_button(name, name, &(i + 1).to_string(), false, k).on_press(
                        move |s: &mut State, tx: &mut Tx| {
                            s.puzzles.click(index, Some(role));
                            promoted(s, tx);
                        },
                    ),
                );
            }
            let choice = col()
                .gap(8.)
                .key("puzzle-promotion")
                .child(ui::label("Promover para", 14., k.c.text_base))
                .child(
                    buttons.child(
                        ui::action(
                            "promotion-cancel",
                            ui::escape_button("Cancelar").control_size(ControlSize::ExtraLarge),
                            k,
                        )
                        .on_press(|s: &mut State, tx: &mut Tx| {
                            s.puzzles.key(&rune::Key::Escape, false);
                            promoted(s, tx);
                        }),
                    ),
                );
            if stacked {
                over = Some(choice)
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
            let again = (t.mode == Mode::Daily).then(|| {
                ui::secondary_button("puzzle-again", "Tentar de novo sem pontuar", k)
                    .on_press(|s: &mut State| s.puzzles.retry_daily())
            });
            let replay = match r.motion.held() {
                Some(held) => replay_steps(held, k),
                None => shortcut_button(
                    "puzzle-replay",
                    "Rever lances",
                    crate::shortcuts::REPLAY,
                    false,
                    k,
                )
                .on_press(replay),
            };
            if stacked {
                tools = tools.children(again).child(replay);
            } else {
                panel = panel.children(again).child(replay);
            }
        } else {
            let hint = shortcut_button(
                "puzzle-hint",
                if r.hint == 0 { "Dica" } else { "Destino" },
                crate::shortcuts::HINT,
                false,
                k,
            )
            .disabled(r.hint >= 2 || r.promotion.is_some())
            .on_press(|s: &mut State| s.puzzles.press_help());
            let reveal = shortcut_button(
                "puzzle-reveal",
                "Ver solução",
                crate::shortcuts::SOLUTION,
                false,
                k,
            )
            .disabled(r.promotion.is_some())
            .on_press(|s: &mut State| s.puzzles.press_reveal());
            if stacked {
                // The hint is already over the board, beside the clock.
                tools = tools.child(reveal);
            } else {
                panel = panel.child(
                    row()
                        .key("puzzle-help")
                        .gap(8.)
                        .flex_wrap()
                        .child(hint)
                        .child(reveal),
                );
            }
            if !r.failed {
                let warning = ui::label(
                    if t.mode == Mode::Topic {
                        "Vale XP e conta para a meta. O rating não muda."
                    } else {
                        "Dica ou solução conta como derrota."
                    },
                    13.,
                    k.c.text_muted,
                )
                .wrap()
                .key("puzzle-warning");
                if stacked {
                    said = said.child(warning);
                } else {
                    panel = panel.child(warning);
                }
            }
        }
        let flip = shortcut_button(
            "puzzle-flip",
            if stacked { "Virar" } else { "Virar tabuleiro" },
            crate::shortcuts::FLIP,
            false,
            k,
        )
        .label("Virar tabuleiro")
        .on_press(|s: &mut State| s.puzzles.round.flipped = !s.puzzles.round.flipped);
        let auto = (t.mode != Mode::Daily).then(|| {
            row()
                .key("auto-row")
                .center_y()
                .gap(8.)
                .child(ui::label("Avançar ao acertar", 14., k.c.text_base))
                .child(ui::label(crate::shortcuts::AUTO, 14., k.c.text_muted).a11y_hidden())
                .children((!stacked).then(|| el().grow(1.)))
                .child(ui::switch(
                    "puzzle-auto",
                    "Avançar ao acertar",
                    t.auto_next,
                    |s: &mut State| s.puzzles.toggle_auto(),
                    k,
                ))
        });
        if stacked {
            // Reading the moves again takes the switch's room.
            tools = tools
                .child(flip)
                .children(auto.filter(|_| r.motion.held().is_none()));
        } else {
            panel = panel.child(flip).children(auto);
        }
        if stacked {
            content = content.child(said.key("puzzle-said"));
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
                    .child(
                        ui::metric(
                            "Acertos",
                            format!("{}/{}", t.wins, t.attempts),
                            k.c.text_base,
                            k,
                        )
                        .grow(1.),
                    )
                    .child(
                        ui::metric("Sequência", t.streak.to_string(), k.c.text_base, k).grow(1.),
                    ),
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
        // Stacked, the board and its actions end above the page's lower edge.
        let above = if stacked {
            174. + 8. + COMPACT_TOOLS + layout.padding()
        } else {
            140.
        };
        let least = if stacked { 240. } else { 300. };
        let size = (if stacked { width } else { width - 308. })
            .min((layout.height - above).max(least))
            .max(96.);
        let size = (size / 8.).floor() * 8.;
        let body = if stacked { col().items_center() } else { row() };
        content = content.child(
            body.key("puzzle-workspace")
                .gap(16.)
                .child(if stacked {
                    col()
                        .w_full()
                        .items_center()
                        .gap(8.)
                        .child(
                            el().size(size, size)
                                .child(board::view(s, k, size, frame))
                                .children(over.map(|choice| {
                                    // Over the board, so that asking moves nothing,
                                    // and away from the square being reached.
                                    let top = r.promotion.is_some_and(|to| (to < 8) != r.flipped);
                                    let edge = Some(8.);
                                    ui::group(choice, k)
                                        .key("puzzle-promotion-over")
                                        .w(size - 16.)
                                        .border(1., k.c.border_base)
                                        .pin(
                                            edge,
                                            edge.filter(|_| !top),
                                            edge,
                                            edge.filter(|_| top),
                                        )
                                })),
                        )
                        .child(tools)
                } else {
                    board::view(s, k, size, frame)
                })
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
                row()
                    .gap(8.)
                    .flex_wrap()
                    .children(t.unread().then(|| retry_library(k)))
                    .child(
                        ui::secondary_button("puzzle-library", "Abrir biblioteca", k).on_press(
                            |s: &mut State, tx: &mut Tx| go(s, tx, Training::show_library),
                        ),
                    ),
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
    let failed = t.unread();
    let description = if t.total == 0 && failed {
        "A biblioteca de puzzles não está disponível.".into()
    } else if t.total == 0 {
        "Preparando a seleção inicial…".into()
    } else if t.starter {
        "100 mil puzzles offline · Atualização automática em segundo plano.".into()
    } else {
        format!("{} puzzles disponíveis offline · CC0", t.total)
    };
    library = library.child(muted(description));
    if failed {
        library = library.child(ui::failure(&t.status, Some(retry_library(k)), k));
    } else if !t.status.is_empty() {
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
        Mode::Adaptive | Mode::Topic => "Próximo puzzle",
        Mode::Daily => "Treino adaptativo",
    };
    // A pending save only delays it, so the press is never lost.
    shortcut_button("puzzle-next", title, crate::shortcuts::NEXT, true, k)
        .on_press(|s: &mut State| s.puzzles.open_next())
}

/// Name of one of the themes offered for training.
pub(super) fn topic_name(topic: &str) -> &'static str {
    match topic {
        "rookEndgame" => "Finais de torre",
        "pawnEndgame" => "Finais de peões",
        _ => theme(topic).unwrap_or("Tema"),
    }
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
        "rookEndgame" => "Final de torres",
        "pawnEndgame" => "Final de peões",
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

/// Content width below which an attempt needs a second line.
const TWO_LINE_ATTEMPTS: f32 = 560.;

fn history(s: &State, k: &Kit, layout: Layout) -> El {
    use engineroom_backend::puzzles::PAGE_SIZE;
    let t = &s.puzzles;
    let mut body = col().gap(ui::PAGE_GAP);
    let two_lines = layout.width - 2. * layout.padding() < TWO_LINE_ATTEMPTS;
    let height = if two_lines { 56. } else { ui::ROW_HEIGHT };
    if let Some(error) = &t.history_error {
        body = body.child(ui::failure(
            &format!("Não foi possível carregar suas tentativas. {error}"),
            Some(
                ui::button("attempts-retry", "Tentar novamente", k)
                    .on_press(|s: &mut State| s.puzzles.show_history(s.puzzles.page)),
            ),
            k,
        ));
    } else if t.loading_history() {
        body = body.child(
            col()
                .w_full()
                .role("status")
                .label("Carregando tentativas…")
                .child(ui::loading_rows(6, height, k)),
        );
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
            let mut detail = format!("Dificuldade {} · {}", a.difficulty, clock(a.seconds));
            if !two_lines {
                detail.push_str(&format!(" · #{}", a.id));
            }
            if a.xp > 0 {
                detail.push_str(&format!(" · +{} XP", a.xp));
            }
            let second = two_lines.then(|| {
                ui::label(format!("{} · #{}", a.date, a.id), 12., k.c.text_muted).truncate()
            });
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
                                .gap(2.)
                                .child(
                                    ui::label(
                                        detail,
                                        13.,
                                        if two_lines {
                                            k.c.text_base
                                        } else {
                                            k.c.text_muted
                                        },
                                    )
                                    .truncate(),
                                )
                                .children(second),
                        )
                        .child(
                            ui::mono(signed(a.delta), 14., k.c.text_base)
                                .label(format!("{} de rating", signed(a.delta))),
                        )
                        .children((!two_lines).then(|| ui::label(&a.date, 12., k.c.text_muted))),
                    false,
                    k,
                )
                .h(height)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Page;

    fn hub(reduced: bool) -> rune::Runtime<State> {
        let mut rt = crate::app().headless_runtime(
            (1220.0, 900.0),
            rune::Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = State::fixture();
        rt.state.puzzles = Training::fixture_with_progress();
        rt.state.preferences.reduced_motion = reduced;
        rt.state.page = Page::Puzzles;
        rt.invalidate();
        rt.frame(0.0);
        rt
    }

    #[test]
    fn an_answer_over_the_compact_board_never_moves_it() {
        let top = |size: (f32, f32), solved: bool, notice: bool| {
            let mut rt = rune::App::new(crate::spec()).headless_runtime(
                size,
                rune::Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.state = State::fixture();
            rt.state.page = Page::Puzzles;
            rt.state.puzzles = if solved {
                Training::fixture_celebrating()
            } else {
                Training::fixture_with_progress()
            };
            if !solved {
                rt.state.puzzles.open_adaptive();
            }
            if !notice {
                rt.state.puzzles.round.notice.clear();
            }
            rt.invalidate();
            rt.frame(0.0);
            let ([_, y, _, height], ..) = rt.presented("chessboard").expect("board");
            assert!(y + height <= size.1 - 8.0, "the whole board is in view");
            y
        };
        for size in [(720.0, 560.0), (900.0, 700.0)] {
            let playing = top(size, false, false);
            assert_eq!(top(size, true, false), playing, "a plain result");
            assert_eq!(top(size, true, true), playing, "a level or a finished goal");
        }
    }

    #[test]
    fn an_unread_library_offers_another_try_on_every_screen() {
        for screen in [Screen::Home, Screen::Library, Screen::Training] {
            let mut rt = hub(false);
            rt.state.puzzles = Training::default();
            rt.state.puzzles.status = "Arquivo ilegível.".into();
            rt.state.puzzles.screen = screen;
            rt.invalidate();
            rt.frame(1.0 / 60.0);
            assert!(rt.state.puzzles.unread());
            assert!(rt.find("puzzle-library-retry").is_some());
            rt.state.puzzles.status.clear();
            rt.invalidate();
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
            assert!(rt.find("puzzle-library-retry").is_none());
        }
    }

    fn settle(rt: &mut rune::Runtime<State>) {
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn press(rt: &mut rune::Runtime<State>, key: rune::Key) {
        rt.key(rune::KeyEvent {
            key,
            mods: Default::default(),
        });
        settle(rt);
    }

    fn focused(rt: &rune::Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    /// Walks the window with Tab, as a keyboard user reaches a control.
    fn tab_to(rt: &mut rune::Runtime<State>, key: &str) {
        for _ in 0..100 {
            press(rt, rune::Key::Tab);
            if focused(rt).as_deref() == Some(key) {
                return;
            }
        }
        panic!("Tab never reaches {key}");
    }

    #[test]
    fn enter_presses_the_focused_control_before_the_page_shortcut() {
        let mut rt = hub(false);
        press(&mut rt, rune::Key::Enter);
        assert!(rt.state.puzzles.training(), "nothing focused: it trains");

        for (key, screen) in [
            ("puzzle-library", Screen::Library),
            ("puzzle-history", Screen::History),
        ] {
            let mut rt = hub(false);
            tab_to(&mut rt, key);
            press(&mut rt, rune::Key::Enter);
            assert_eq!(rt.state.puzzles.screen, screen);
        }
        let mut rt = hub(false);
        tab_to(&mut rt, "puzzle-records");
        press(&mut rt, rune::Key::Enter);
        assert!(rt.state.puzzles.records_open && !rt.state.puzzles.training());
        tab_to(&mut rt, "close-session-1");
        press(&mut rt, rune::Key::Enter);
        assert!(rt.state.workspace.reviews.is_empty());
        assert!(!rt.state.puzzles.training());

        let mut rt = hub(false);
        rt.state.puzzles = Training::fixture_celebrating();
        rt.invalidate();
        settle(&mut rt);
        tab_to(&mut rt, "puzzle-flip");
        let flipped = rt.state.puzzles.round.flipped;
        press(&mut rt, rune::Key::Enter);
        assert_ne!(rt.state.puzzles.round.flipped, flipped);
        assert!(rt.state.puzzles.round.done(), "the puzzle stays");
        // A square of a finished board has nothing to press.
        let (x, y) = rt.find("square-e4").expect("square");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("square-e4"));
        press(&mut rt, rune::Key::Enter);
        assert!(!rt.state.puzzles.round.done(), "it brings the next one");
        assert!(rt.state.puzzles.training());
    }

    #[test]
    fn the_keyboard_lands_on_the_new_screen_and_returns_where_it_left() {
        let space = || rune::Key::Text(" ".into());
        for key in ["puzzle-library", "puzzle-history"] {
            for back in [space(), rune::Key::Escape] {
                let mut rt = hub(false);
                tab_to(&mut rt, key);
                press(&mut rt, space());
                assert_eq!(focused(&rt).as_deref(), Some("puzzle-home"));
                press(&mut rt, back);
                assert_eq!(rt.state.puzzles.screen, Screen::Home);
                assert_eq!(focused(&rt).as_deref(), Some(key));
            }
            // The pointer leaves the page's shortcuts free instead.
            let mut rt = hub(false);
            let (x, y) = rt.find(key).expect("button");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            settle(&mut rt);
            assert_eq!(focused(&rt), None);
            press(&mut rt, rune::Key::Escape);
            press(&mut rt, rune::Key::Enter);
            assert!(rt.state.puzzles.training());
        }
    }

    /// Walks the board with the arrows from the focused square to `to`.
    fn arrow_to(rt: &mut rune::Runtime<State>, to: &str) {
        let place = |name: &str| {
            let name = name.trim_start_matches("square-").as_bytes();
            (i32::from(name[0]), i32::from(name[1]))
        };
        // Black plays the fixture, so the h file is on the left.
        assert!(rt.state.flipped());
        for _ in 0..14 {
            let at = focused(rt).expect("a focused square");
            let ((file, rank), (to_file, to_rank)) = (place(&at), place(to));
            press(
                rt,
                match (to_file - file, to_rank - rank) {
                    (0, 0) => return,
                    (1.., _) => rune::Key::Left,
                    (..0, _) => rune::Key::Right,
                    (_, 1..) => rune::Key::Down,
                    _ => rune::Key::Up,
                },
            );
        }
        panic!("the arrows never reach {to}");
    }

    #[test]
    fn a_puzzle_is_solved_with_the_keyboard_alone() {
        let mut rt = hub(false);
        tab_to(&mut rt, "topic-fork");
        press(&mut rt, rune::Key::Enter);
        assert_eq!(focused(&rt).as_deref(), Some("square-e4"));
        // One Tab leaves the board, and coming back finds the same square.
        arrow_to(&mut rt, "square-d5");
        press(&mut rt, rune::Key::Tab);
        assert!(!focused(&rt).expect("control").starts_with("square-"));
        tab_to(&mut rt, "square-d5");
        for (square, key) in [
            ("square-f8", rune::Key::Enter),
            ("square-d8", rune::Key::Text(" ".into())),
            ("square-f6", rune::Key::Enter),
            ("square-d8", rune::Key::Enter),
        ] {
            arrow_to(&mut rt, square);
            press(&mut rt, key);
        }
        assert!(rt.state.puzzles.round.done());
        assert_eq!(rt.state.puzzles.wins, 1);
        assert_eq!(focused(&rt).as_deref(), Some("puzzle-next"));
        press(&mut rt, rune::Key::Enter);
        assert!(!rt.state.puzzles.round.done());
        assert_eq!(focused(&rt).as_deref(), Some("square-d8"));
        // The page's letters still work from a square.
        press(&mut rt, rune::Key::Text("h".into()));
        assert_eq!(rt.state.puzzles.round.hint, 1);
    }

    #[test]
    fn compact_actions_and_the_result_stay_in_view_with_the_board() {
        for size in [(720.0, 560.0), (900.0, 700.0)] {
            for daily in [false, true] {
                let mut rt = hub(false);
                rt.set_viewport(size, 1.0);
                rt.state.puzzles = Training::fixture();
                if daily {
                    rt.state.puzzles.open_daily();
                } else {
                    rt.state.puzzles.open_adaptive();
                }
                rt.invalidate();
                settle(&mut rt);
                let visible = |rt: &rune::Runtime<State>, keys: &[&str]| {
                    for key in keys {
                        let ([x, y, w, h], _) =
                            rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
                        assert!(
                            y >= 0. && y + h <= size.1 && x >= 0. && x + w <= size.0,
                            "{key} at {x},{y} {w}x{h} in {size:?}"
                        );
                    }
                };
                visible(
                    &rt,
                    &["chessboard", "compact-hint", "puzzle-reveal", "puzzle-flip"],
                );
                if !daily {
                    visible(&rt, &["puzzle-auto"]);
                }
                let (x, y) = rt.find("puzzle-reveal").expect("reveal");
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                settle(&mut rt);
                visible(
                    &rt,
                    &[
                        "chessboard",
                        "puzzle-feedback",
                        "puzzle-next",
                        "puzzle-replay",
                    ],
                );
                if daily {
                    visible(&rt, &["puzzle-again"]);
                }
            }
        }
    }

    #[test]
    fn a_promotion_is_asked_without_moving_the_compact_board() {
        for size in [(720.0, 560.0), (1220.0, 900.0)] {
            let mut rt = hub(false);
            rt.set_viewport(size, 1.0);
            crate::fixtures::promotion_puzzle(&mut rt.state);
            assert!(!rt.state.puzzles.round.plays_black());
            rt.invalidate();
            settle(&mut rt);
            let board = |rt: &rune::Runtime<State>| rt.presented("chessboard").expect("board").0;
            let before = board(&rt);
            tab_to(&mut rt, "square-e4");
            for key in [
                rune::Key::Up,
                rune::Key::Up,
                rune::Key::Up,
                rune::Key::Enter,
                rune::Key::Up,
                rune::Key::Enter,
            ] {
                press(&mut rt, key);
            }
            assert!(rt.state.puzzles.round.promotion.is_some());
            assert_eq!(board(&rt), before);
            for key in ["Dama", "Torre", "Bispo", "Cavalo", "promotion-cancel"] {
                let ([x, y, w, h], _) = rt.presented(key).expect("choice");
                assert!(x + w <= size.0 && y + h <= size.1, "{key} in {size:?}");
                if size.0 < 800. {
                    let [left, top, side, _] = before;
                    assert!(x >= left && x + w <= left + side);
                    assert!(y >= top && y + h <= top + side);
                }
            }
            let ([_, bottom, _, side], _) = rt.presented("square-e8").expect("target");
            if size.0 < 800. {
                let ([x, top, w, _], _) = rt.presented("puzzle-promotion-over").expect("choices");
                assert!(x >= before[0] && x + w <= before[0] + before[2]);
                assert!(top >= bottom + side, "the target stays in sight");
            }
            // The keyboard chooses there, and Escape returns to the board.
            assert_eq!(focused(&rt).as_deref(), Some("Dama"));
            press(&mut rt, rune::Key::Escape);
            assert!(rt.state.puzzles.round.promotion.is_none());
            assert_eq!(focused(&rt).as_deref(), Some("square-e8"));
            press(&mut rt, rune::Key::Down);
            press(&mut rt, rune::Key::Enter);
            press(&mut rt, rune::Key::Up);
            press(&mut rt, rune::Key::Enter);
            press(&mut rt, rune::Key::Enter);
            assert!(rt.state.puzzles.round.done());
            assert_eq!(focused(&rt).as_deref(), Some("puzzle-next"));
        }
    }

    #[test]
    fn reduced_motion_replays_one_move_at_a_time() {
        for size in [(720.0, 560.0), (1220.0, 900.0)] {
            let mut rt = hub(true);
            rt.set_viewport(size, 1.0);
            rt.state.puzzles = Training::fixture();
            rt.state.puzzles.open_adaptive();
            rt.state.puzzles.reveal();
            rt.invalidate();
            settle(&mut rt);
            let end = rt.state.puzzles.round.current.as_ref().unwrap();
            let end = end.position.clone();
            tab_to(&mut rt, "puzzle-replay");
            press(&mut rt, rune::Key::Enter);
            let held = |rt: &rune::Runtime<State>| rt.state.puzzles.round.motion.held();
            assert_eq!(held(&rt), Some((1, 3)));
            assert_eq!(focused(&rt).as_deref(), Some("replay-next"));
            // The board shows the held move: the rook stands on d8.
            assert!(rt.presented("moving-3").is_some());
            assert_ne!(rt.state.puzzles.round.motion.frame().unwrap().position, end);
            let ([_, y, _, h], _) = rt.presented("replay-next").expect("next");
            assert!(y + h <= size.1, "in view at {size:?}");
            let ([_, y, _, h], _) = rt.presented("puzzle-flip").expect("flip");
            assert!(y + h <= size.1, "one line of actions at {size:?}");
            press(&mut rt, rune::Key::Enter);
            assert_eq!(held(&rt), Some((2, 3)));
            tab_to(&mut rt, "replay-previous");
            press(&mut rt, rune::Key::Enter);
            assert_eq!(held(&rt), Some((1, 3)));
            assert_eq!(focused(&rt).as_deref(), Some("replay-next"));
            for _ in 0..2 {
                press(&mut rt, rune::Key::Enter);
            }
            assert_eq!(rt.state.puzzles.round.motion.frame().unwrap().position, end);
            press(&mut rt, rune::Key::Enter);
            assert_eq!(held(&rt), None);
            assert_eq!(focused(&rt).as_deref(), Some("puzzle-replay"));
            press(&mut rt, rune::Key::Text("r".into()));
            assert_eq!(held(&rt), Some((1, 3)), "R starts it too");
            press(&mut rt, rune::Key::Text("n".into()));
            assert!(held(&rt).is_none() && !rt.state.puzzles.round.done());
        }
    }

    #[test]
    fn records_avoid_one_alone_on_the_last_line_where_columns_allow() {
        for inner in [640., 780., 908., 1080.] {
            let columns = record_columns(inner, 7);
            assert_ne!(7 % columns, 1, "{inner}: {columns} columns");
            let used = columns as f32 * (RECORD_WIDTH + RECORD_GAP) - RECORD_GAP;
            assert!(used <= inner, "{inner}: {columns} columns");
        }
        assert_eq!(record_columns(1080., 7), 7);
        assert_eq!(record_columns(440., 7), 3, "no count from 2 to 3 avoids it");
        assert_eq!(record_columns(100., 7), 1);
    }

    #[test]
    fn records_open_from_their_button_and_only_fade_under_reduced_motion() {
        for reduced in [false, true] {
            let mut rt = hub(reduced);
            let (x, y) = rt.find("puzzle-records").expect("records button");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
            let top = |rt: &rune::Runtime<State>| {
                rt.presented("puzzle-records-list").expect("records").0[1]
            };
            let first = top(&rt);
            for _ in 0..30 {
                rt.frame(1.0 / 60.0);
            }
            let settled = top(&rt);
            if reduced {
                assert_eq!(first, settled, "nothing moves");
            } else {
                assert!(first < settled, "it drops from above: {first} {settled}");
            }
        }
    }
}
