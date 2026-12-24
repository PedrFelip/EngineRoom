//! The start page: resume a session, see today's training or begin something.
use super::{board, history, icons, puzzles, study, study::Place, ui};
use crate::{
    layout::Layout,
    session_style::SessionKey,
    state::{Page, RenderStatus, State},
};
use engineroom_backend::db::games::GameSummary;
use rune::{Color, El, col, icon, row};
use rune_kit::{ControlSize, Kit};

const GAP: f32 = 28.0;
const BOARD: f32 = 216.0;
/// Content width below which the board shrinks to leave room for the name.
const NARROW: f32 = 520.0;
const NARROW_BOARD: f32 = 160.0;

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
                detail: format!(
                    "Revisão · {} de {} meios-lances",
                    data.ply,
                    data.game.moves.len()
                ),
                action: "Continuar revisão",
                progress,
                pieces: data.game.board(data.ply),
                flipped: data.board.flipped,
            })
        }
    }
}

/// The session to resume beside its board.
fn resume(session: Session, narrow: bool, k: &Kit) -> El {
    let key = session.key;
    let mut details = col()
        .key("start-details")
        .grow(1.0)
        .min_w(0.0)
        .gap(16.0)
        .child(
            col()
                .gap(6.0)
                .child(
                    ui::label(
                        &session.title,
                        if narrow { 18.0 } else { 24.0 },
                        k.c.text_base,
                    )
                    .key("start-title")
                    .role("heading")
                    .wrap()
                    .w_full(),
                )
                .child(
                    ui::label(&session.status, 14.0, session.status_color)
                        .key("start-status")
                        .wrap()
                        .w_full(),
                )
                .child(
                    ui::label(&session.detail, 13.0, k.c.text_muted)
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
    row()
        .w_full()
        .center_y()
        .gap(if narrow { 16.0 } else { 24.0 })
        .child(
            board::read_only(
                session.pieces,
                session.flipped,
                if narrow { NARROW_BOARD } else { BOARD },
                format!("Posição atual: {}", session.title),
            )
            .key("start-board"),
        )
        .child(details)
}

/// Nothing to resume: the field below is what the page is for.
fn welcome(k: &Kit) -> El {
    row()
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(12.0)
        .child(
            col()
                .key("start-title")
                .grow(1.0)
                .min_w(200.0)
                .child(ui::heading("Revise uma partida", k)),
        )
        .child(
            ui::secondary_button("start-new-game", "Jogar contra Stockfish", k)
                .on_press(State::open_play_setup),
        )
}

/// Today's puzzle and goal, in a line.
fn today(s: &State, k: &Kit) -> El {
    let t = &s.puzzles;
    let failed = t.overview.is_none()
        && !t.importing()
        && (!t.status.is_empty() || s.bridge_error.is_some());
    let (title, detail, button) = if failed {
        (
            ui::label("Puzzle diário", 14.0, k.c.text_base),
            ui::label(
                "Não foi possível carregar o puzzle de hoje.",
                13.0,
                k.c.text_muted,
            )
            .key("start-puzzles-failed"),
            ui::secondary_button("start-puzzles", "Abrir puzzles", k)
                .on_press(|s: &mut State| s.navigate(Page::Puzzles)),
        )
    } else {
        let daily = puzzles::daily_summary(t, k);
        let goal = t.overview.as_ref().map_or_else(
            || "Preparando os puzzles…".to_owned(),
            |o| {
                format!(
                    "Meta de hoje: {} de {} acertos",
                    o.progress.solved_today, o.goal
                )
            },
        );
        let reached = t
            .overview
            .as_ref()
            .is_some_and(|o| o.goal > 0 && o.progress.solved_today >= o.goal);
        (
            row()
                .gap(8.0)
                .center_y()
                .child(ui::label("Puzzle diário", 14.0, k.c.text_base))
                .child(ui::label(daily.tag, 13.0, daily.tag_color)),
            ui::label(
                goal,
                13.0,
                if reached {
                    k.c.success.fg
                } else {
                    k.c.text_muted
                },
            )
            .key("start-goal"),
            ui::secondary_button("start-daily", daily.action, k)
                .disabled(!daily.available)
                .opacity(if daily.available { 1.0 } else { 0.45 })
                .help(daily.detail)
                .on_press(State::open_daily_puzzle),
        )
    };
    col()
        .w_full()
        .gap(8.0)
        .child(ui::section_title("Hoje", k))
        .child(
            row()
                .w_full()
                .px(10.0)
                .center_y()
                .gap(12.0)
                .child(
                    icon(&icons::STAR, ui::icon_size::ACTION)
                        .color(k.c.text_muted)
                        .a11y_hidden(),
                )
                .child(
                    col()
                        .key("start-today-text")
                        .grow(1.0)
                        .w(0.0)
                        .gap(2.0)
                        .child(title)
                        .child(detail.wrap().w_full()),
                )
                .child(button),
        )
}

fn recent_review(game: &GameSummary, k: &Kit) -> El {
    let id = game.id;
    let name = format!("{} × {}", game.white, game.black);
    let date = history::display_date(&game.created_at);
    let day = date.split(' ').next().unwrap_or_default().to_owned();
    ui::line(
        row()
            .center_y()
            .gap(12.0)
            .child(
                col()
                    .key("game")
                    .grow(1.0)
                    .w(0.0)
                    .child(ui::label(&name, 14.0, k.c.text_base).truncate()),
            )
            .child(ui::label(&game.result, 13.0, k.c.text_muted).key("result"))
            .child(row().key("date").w(80.0).justify_end().child(ui::label(
                &day,
                13.0,
                k.c.text_muted,
            ))),
        false,
        k,
    )
    .key(format!("start-recent-{id}"))
    .focusable(true)
    .press_on_return()
    .role("button")
    .label(format!("Abrir {name}, {}, {day}", game.result))
    .help(format!(
        "Brancas {:.1}% · Pretas {:.1}%",
        game.accuracy_white, game.accuracy_black
    ))
    .hover_fill(k.c.layer_01)
    .on_press(move |s: &mut State| s.history_open(id, false))
}

fn recents(s: &State, k: &Kit) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(ui::section_title("Revisões recentes", k))
                .child(rune::el().grow(1.0))
                .child(
                    ui::ghost_button("start-history", "Ver histórico", ControlSize::Large, k)
                        .on_press(|s: &mut State| s.navigate(Page::History)),
                ),
        )
        .child(ui::rows().children(s.history.recent.iter().map(|game| recent_review(game, k))))
}

pub fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let width = (layout.width - layout.padding() * 2.0).min(ui::COLUMN);
    let current = s.session_to_continue().and_then(|key| session(s, key, k));
    let mut content = col().w_full().gap(GAP);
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
    let (head, place) = match current {
        Some(current) => (
            resume(current, width < NARROW, k).key("start-resume"),
            Place::Start,
        ),
        None => (welcome(k).key("start-welcome"), Place::StartEmpty),
    };
    content = content
        .child(head)
        .child(study::field(s, place, k, layers))
        .child(today(s, k).key("start-today"));
    if !s.history.recent.is_empty() {
        content = content.child(recents(s, k).key("start-recents"));
    }
    ui::page("start-page", content, layout.padding(), ui::COLUMN)
}
