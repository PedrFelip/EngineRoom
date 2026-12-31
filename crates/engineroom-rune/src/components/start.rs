//! The start page: resume a session, see today's training or begin something.
use super::{
    board, charts, history,
    icon_motion::{self, Spot},
    puzzles, study,
    study::Place,
    ui,
};
use crate::{
    features::history::{CARDS, Thumb},
    layout::Layout,
    session_style::SessionKey,
    state::{Page, RenderStatus, State},
};
use engineroom_backend::db::games::GameSummary;
use rune::{Color, Curve, Easing, El, col, el, row};
use rune_kit::{ControlSize, Kit};

const BOARD: f32 = 336.0;
/// Content width below which the panels stack.
const WIDE: f32 = 860.0;
/// Content width below which the board shrinks to leave room for the name.
const NARROW: f32 = 520.0;
const NARROW_BOARD: f32 = 160.0;
const THUMB: f32 = 112.0;

/// What the page says about one open session.
struct Session {
    key: SessionKey,
    title: String,
    status: String,
    status_color: Color,
    detail: String,
    action: &'static str,
    progress: Option<(usize, usize)>,
    pieces: [char; 64],
    last: Option<(usize, usize)>,
    flipped: bool,
}

fn session(s: &State, key: SessionKey, k: &Kit) -> Option<Session> {
    match key {
        SessionKey::Play(id) => {
            let entry = s.play.session(id)?;
            let game = &entry.game;
            let over = game.result.is_some();
            let waiting = !over && entry.request.is_none() && game.human_turn();
            Some(Session {
                key,
                title: format!("{} × {}", game.game.white, game.game.black),
                status: entry.status_label().into(),
                status_color: if waiting {
                    k.c.success.fg
                } else {
                    k.c.text_muted
                },
                detail: match (&game.result, &game.reason) {
                    (Some(result), Some(reason)) => format!("{result} · {reason}"),
                    (Some(result), None) => (*result).to_string(),
                    _ => format!("Lance {}", game.moves.len() / 2 + 1),
                },
                action: if over {
                    "Ver partida"
                } else {
                    "Continuar partida"
                },
                progress: None,
                pieces: game.game.board(entry.cursor),
                last: game.game.last_move(entry.cursor),
                flipped: entry.board.flipped,
            })
        }
        SessionKey::Review(id) => {
            let entry = &s.workspace.reviews[s.workspace.index_of(id)?];
            let data = &entry.data;
            let status = entry.render_status();
            let progress = entry.progress().filter(|_| status == RenderStatus::Running);
            Some(Session {
                key,
                title: format!("{} × {}", data.game.white, data.game.black),
                status: match progress {
                    Some((done, total)) => format!("Analisando {done} de {total}"),
                    None => status.detail().into(),
                },
                status_color: match status {
                    RenderStatus::Complete => k.c.success.fg,
                    RenderStatus::Error => k.c.danger.fg,
                    _ => k.c.text_muted,
                },
                detail: review_position(data.ply, data.game.moves.len()),
                action: "Continuar revisão",
                progress,
                pieces: data.game.board(data.ply),
                last: data.game.last_move(data.ply),
                flipped: data.board.flipped,
            })
        }
    }
}

fn review_position(ply: usize, total: usize) -> String {
    if ply == 0 {
        "Revisão não iniciada".into()
    } else {
        format!("Revisão · Lance {ply} de {total}")
    }
}

/// The session to resume beside its board, in a panel `width` wide.
fn resume(session: Session, width: f32, height: f32, k: &Kit) -> El {
    let key = session.key;
    let inner = width - ui::CARD_PADDING * 2.0;
    let narrow = width < NARROW;
    let size = if narrow {
        NARROW_BOARD
    } else {
        ((inner * 0.5).min(height * 0.38).clamp(NARROW_BOARD, BOARD) / 8.0).floor() * 8.0
    };
    let mut details = col()
        .key("start-details")
        .grow(1.0)
        .w(0.0)
        .gap(if narrow { 14.0 } else { 20.0 })
        .child(
            col()
                .gap(8.0)
                .child(
                    row()
                        .gap(8.0)
                        .child(
                            el().size(8.0, 8.0)
                                .radius(4.0)
                                .mt(6.0)
                                .fill(session.status_color)
                                .a11y_hidden(),
                        )
                        .child(
                            ui::label(&session.status, 14.0, session.status_color)
                                .key("start-status")
                                .wrap()
                                .grow(1.0)
                                .w(0.0),
                        ),
                )
                .child(
                    ui::heading(&session.title, k)
                        .font(rune::TextStyle::new(
                            if narrow { 18.0 } else { 24.0 },
                            600.0,
                        ))
                        .key("start-title")
                        .role("heading")
                        .w_full(),
                )
                .child(
                    ui::label(&session.detail, 14.0, k.c.text_muted)
                        .wrap()
                        .w_full(),
                ),
        );
    if let Some((done, total)) = session.progress {
        details = details.child(
            puzzles::progress_bar(
                "Progresso da análise",
                done as f32 / total.max(1) as f32,
                k.c.bg_accent,
                k,
            )
            .key("start-progress"),
        );
    }
    details = details.child(
        row().key("start-action").child(
            ui::primary_button("start-continue", session.action, k)
                .on_press(move |s: &mut State| s.activate_session(key)),
        ),
    );
    ui::card(
        row()
            .w_full()
            .center_y()
            .gap(if narrow { 16.0 } else { 28.0 })
            .child(
                board::read_only(
                    "session",
                    session.pieces,
                    session.last,
                    session.flipped,
                    size,
                    format!("Posição atual: {}", session.title),
                )
                .key("start-board"),
            )
            .child(details),
        k,
    )
}

/// Nothing to resume: the field is what the page is for.
fn welcome(s: &State, width: f32, k: &Kit, layers: &mut Vec<El>) -> El {
    col()
        .w_full()
        .gap(16.0)
        .child(
            col()
                .gap(6.0)
                .child(
                    ui::heading("Revise uma partida", k)
                        .key("start-title")
                        .role("heading"),
                )
                .child(
                    ui::label(
                        "Cole os lances, solte um arquivo ou busque suas partidas no Chess.com.",
                        14.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                ),
        )
        .child(study::field(s, Place::StartEmpty, width, k, layers))
        .child(
            row().child(
                ui::secondary_button("start-new-game", "Jogar contra Stockfish", k)
                    .on_press(State::open_play_setup),
            ),
        )
}

/// Today's goal as a ring, with the streak beside it.
fn goal(s: &State, k: &Kit) -> El {
    let Some(o) = &s.puzzles.overview else {
        return ui::note("Preparando os puzzles…", k).min_h(84.0);
    };
    let (solved, goal) = (o.progress.solved_today, o.goal);
    let reached = goal > 0 && solved >= goal;
    let left = goal.saturating_sub(solved);
    icon_motion::bind(
        row()
            .w_full()
            .center_y()
            .gap(16.0)
            .child(charts::ring(
                solved as f32 / goal.max(1) as f32,
                84.0,
                ui::label(format!("{solved}/{goal}"), 17.0, k.c.text_base),
                "Meta de hoje",
                k,
            ))
            .child(
                col()
                    .grow(1.0)
                    .w(0.0)
                    .gap(4.0)
                    .child(icon_motion::card(
                        s,
                        Spot::StartGoal,
                        ui::label(
                            match left {
                                _ if reached => "Meta de hoje concluída".to_owned(),
                                1 => "Falta 1 acerto".into(),
                                _ => format!("Faltam {left} acertos"),
                            },
                            15.0,
                            if reached {
                                k.c.success.fg
                            } else {
                                k.c.text_base
                            },
                        )
                        .wrap()
                        .grow(1.)
                        .min_w(0.),
                        k,
                    ))
                    .child(
                        ui::label(puzzles::streak(o.progress.days), 13.0, k.c.text_muted)
                            .wrap()
                            .w_full(),
                    ),
            ),
        Spot::StartGoal,
    )
}

/// Today's goal and puzzle.
fn today(s: &State, k: &Kit) -> El {
    let t = &s.puzzles;
    let failed = t.unread() || (t.overview.is_none() && s.bridge_error.is_some());
    let content = col()
        .w_full()
        .h_full()
        .gap(16.0)
        .child(ui::card_title("Hoje", k).key("start-today-title"));
    if failed {
        return ui::card(
            content
                .child(
                    ui::label(
                        "Não foi possível carregar o puzzle de hoje.",
                        14.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full()
                    .key("start-puzzles-failed"),
                )
                .child(row().key("start-today-actions").child(if t.started() {
                    ui::secondary_button("start-puzzles", "Tentar de novo", k)
                        .on_press(State::retry_puzzle_library)
                } else {
                    ui::secondary_button("start-puzzles", "Abrir puzzles", k)
                        .on_press(|s: &mut State| s.navigate(Page::Puzzles))
                })),
            k,
        );
    }
    let daily = puzzles::daily_summary(t, k);
    let puzzle = t
        .overview
        .as_ref()
        .and_then(|o| o.daily.as_ref())
        .map(|daily| &daily.puzzle);
    let thumb = puzzle.map(|puzzle| puzzles::daily_board(puzzle, 72.0).key("start-daily-board"));
    let daily_row = row()
        .key("start-daily-row")
        .w_full()
        .center_y()
        .gap(14.0)
        .children(thumb);
    ui::card(
        content
            // Centered in what the panel beside it leaves.
            .child(
                col()
                    .key("start-goal-panel")
                    .grow(1.0)
                    .w_full()
                    .justify_center()
                    .child(goal(s, k).key("start-goal")),
            )
            .child(ui::rule(k).key("start-today-rule"))
            .child(icon_motion::bind(
                daily_row.child(
                    col()
                        .grow(1.0)
                        .w(0.0)
                        .gap(8.0)
                        .child(
                            col()
                                .gap(2.0)
                                .child(icon_motion::card(
                                    s,
                                    Spot::StartDaily,
                                    ui::label("Puzzle diário", 14.0, k.c.text_base)
                                        .grow(1.)
                                        .min_w(0.),
                                    k,
                                ))
                                .child(
                                    ui::label(
                                        match puzzle {
                                            Some(puzzle) => {
                                                format!("{} · {}", daily.tag, puzzle.rating)
                                            }
                                            None => daily.tag,
                                        },
                                        13.0,
                                        daily.tag_color,
                                    )
                                    .truncate(),
                                ),
                        )
                        .child(
                            row().child(
                                ui::chip_button("start-daily", daily.action, k)
                                    .disabled(!daily.available)
                                    .opacity(if daily.available { 1.0 } else { 0.45 })
                                    .help(daily.detail)
                                    .on_press(State::open_daily_puzzle),
                            ),
                        ),
                ),
                Spot::StartDaily,
            )),
        k,
    )
}

/// How many moves of a saved review the training would offer.
fn lessons(game: &GameSummary, thumb: &Thumb, username: &str) -> Option<(String, bool)> {
    let [white, black] = thumb.lessons?;
    let is = |name: &str| !username.is_empty() && name.eq_ignore_ascii_case(username);
    let count = match (is(&game.white), is(&game.black)) {
        (true, false) => white,
        (false, true) => black,
        _ => white + black,
    };
    Some(match count {
        0 => ("Nenhum lance para treinar".into(), false),
        1 => ("1 lance para treinar".into(), true),
        _ => (format!("{count} lances para treinar"), true),
    })
}

fn recent_review(s: &State, game: &GameSummary, k: &Kit) -> El {
    let id = game.id;
    let name = format!("{} × {}", game.white, game.black);
    let date = history::display_date(&game.created_at);
    let day = date.split(' ').next().unwrap_or_default().to_owned();
    let thumb = s.history.thumbs.get(&id).and_then(Option::as_ref);
    let lessons = thumb.and_then(|thumb| lessons(game, thumb, s.preferences.chess_username.trim()));
    let player = |name: &str, accuracy: f64| {
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                ui::label(name, 14.0, k.c.text_base)
                    .truncate()
                    .grow(1.0)
                    .w(0.0),
            )
            .child(ui::label(format!("{accuracy:.0}%"), 13.0, k.c.text_muted))
    };
    let picture = match thumb {
        Some(thumb) => board::read_only(
            &format!("review-{}", game.id),
            thumb.pieces,
            thumb.last,
            false,
            THUMB,
            "Posição final".into(),
        ),
        None => el()
            .size(THUMB, THUMB)
            .radius(ui::RADIUS_CONTROL)
            .fill(k.c.layer_01)
            .a11y_hidden(),
    };
    let detail = format!("{} · {day}", game.result);
    let training = lessons
        .as_ref()
        .map_or_else(String::new, |(text, _)| format!(", {text}"));
    let fade = Curve::tween(0.12, Easing::EASE_OUT);
    let card = ui::group(
        row()
            .w_full()
            .gap(14.0)
            .child(picture.key("picture"))
            .child(
                col()
                    .key("game")
                    .grow(1.0)
                    .w(0.0)
                    .h(THUMB)
                    .gap(3.0)
                    .child(player(&game.white, game.accuracy_white))
                    .child(player(&game.black, game.accuracy_black))
                    .child(ui::label(detail, 12.0, k.c.text_muted).truncate())
                    .child(el().grow(1.0))
                    .children(lessons.map(|(text, any)| {
                        ui::label(text, 12.0, if any { k.c.text_base } else { k.c.text_muted })
                            .truncate()
                            .key("lessons")
                    })),
            ),
        k,
    );
    ui::card_feedback(card)
        .padding(14.0)
        .key(format!("start-recent-{id}"))
        .focusable(true)
        .press_on_return()
        .role("button")
        .label(format!("Abrir {name}, {}, {day}{training}", game.result))
        .help(format!(
            "{name} · precisão {:.1}% e {:.1}%",
            game.accuracy_white, game.accuracy_black
        ))
        .hover_fill(k.c.layer_01)
        .press_fill(k.c.layer_02)
        .hover_motion(fade, fade)
        .on_press(move |s: &mut State| s.history_open(id, false))
}

fn recents(s: &State, stacked: bool, k: &Kit) -> El {
    let cards = s
        .history
        .recent
        .iter()
        .take(CARDS)
        .map(|game| recent_review(s, game, k));
    let list = if stacked {
        col().w_full().gap(12.0).children(cards)
    } else {
        // Fewer cards keep the width of three.
        let blank = CARDS.saturating_sub(s.history.recent.len());
        row()
            .w_full()
            .gap(ui::PANEL_GAP)
            .children(cards.map(|card| card.grow(1.0).w(0.0)))
            .children((0..blank).map(|_| el().grow(1.0).w(0.0)))
    };
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(ui::card_title("Revisões recentes", k))
                .child(el().grow(1.0))
                .child(
                    ui::ghost_button("start-history", "Ver histórico", ControlSize::Large, k)
                        .on_press(|s: &mut State| s.navigate(Page::History)),
                ),
        )
        .child(list)
}

pub fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let width = (layout.width - layout.padding() * 2.0).min(ui::PANEL_WIDTH);
    let stacked = width < WIDE;
    let main = if stacked {
        width
    } else {
        ((width - ui::PANEL_GAP) * 7.0 / 11.0).floor()
    };
    let current = s.session_to_continue().and_then(|key| session(s, key, k));
    let mut content = col().w_full().gap(ui::PANEL_GAP);
    let error = match (&s.history.error, &s.history.recent_error) {
        (Some(error), _) => Some(format!("{}: {error}", s.history.error_context())),
        (None, Some(error)) => Some(format!(
            "Não foi possível carregar as revisões salvas: {error}"
        )),
        (None, None) => None,
    };
    if let Some(error) = error {
        content = content.child(ui::error_callout(&error, k).key("start-error").w_full());
    }
    let resuming = current.is_some();
    let head = match current {
        Some(current) => resume(current, main, layout.height, k).key("start-resume"),
        None => welcome(s, main, k, layers).key("start-welcome"),
    };
    let today = today(s, k).key("start-today");
    let field =
        resuming.then(|| study::field(s, Place::Start, width, k, layers).key("start-study"));
    content = if stacked {
        content.child(head).children(field).child(today)
    } else {
        content
            .child(ui::split(width, [(head, 7.0), (today, 4.0)]).key("start-head"))
            .children(field)
    };
    if !s.history.recent.is_empty() {
        content = content.child(recents(s, stacked, k).key("start-recents").mt(8.0));
    }
    ui::page("start-page", content, layout.padding(), ui::PANEL_WIDTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_position_distinguishes_the_start_from_a_move() {
        assert_eq!(review_position(0, 16), "Revisão não iniciada");
        assert_eq!(review_position(3, 16), "Revisão · Lance 3 de 16");
    }

    #[test]
    fn a_card_counts_the_lessons_of_the_person_when_it_knows_them() {
        let game = &crate::fixtures::saved_reviews()[0];
        let thumb = |lessons| Thumb {
            pieces: ['.'; 64],
            last: None,
            lessons,
        };
        let text = |lessons, name| lessons_text(game, lessons, name);
        fn lessons_text(game: &GameSummary, thumb: Thumb, name: &str) -> Option<String> {
            lessons(game, &thumb, name).map(|(text, _)| text)
        }
        assert_eq!(
            text(thumb(Some([1, 3])), "outra pessoa").as_deref(),
            Some("4 lances para treinar")
        );
        assert_eq!(
            text(thumb(Some([1, 3])), "ana costa").as_deref(),
            Some("3 lances para treinar")
        );
        assert_eq!(
            text(thumb(Some([1, 0])), "").as_deref(),
            Some("1 lance para treinar")
        );
        assert_eq!(text(thumb(None), ""), None);
    }
}
