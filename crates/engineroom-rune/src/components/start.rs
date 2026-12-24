//! The start page: resume a session, see today's training or begin something.
use super::{board, history, icons, puzzles, ui};
use crate::{
    layout::Layout,
    session_style::SessionKey,
    state::{Page, RenderStatus, State},
};
use engineroom_backend::db::games::GameSummary;
use rune::{Color, El, Icon, col, icon, row};
use rune_kit::{Badge, Button, ButtonVariant, ControlSize, Kit};
use shakmaty::Chess;

const GAP: f32 = 24.0;
const MAX_BOARD: f32 = 400.0;
/// Narrowest content that keeps two columns below the board.
const TWO_COLUMNS: f32 = 640.0;
const OTHER_SESSIONS: usize = 2;
const RECENT_REVIEWS: usize = 3;

/// The board side, which is also the width of the left column.
fn board_size(layout: Layout, content: f32) -> f32 {
    let size = (content * 0.42)
        .min(layout.height * 0.42)
        .clamp(160.0, MAX_BOARD);
    (size / 8.0).floor() * 8.0
}

/// What the page says about one open session.
struct Session {
    key: SessionKey,
    icon: &'static Icon,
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
                icon: &icons::GAME,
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
                icon: &icons::REVIEW,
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

/// A row of a list: a full-width button with an icon, a title and what it leads to.
fn link(
    key: String,
    glyph: &'static Icon,
    title: String,
    detail: String,
    trailing: Option<El>,
    k: &Kit,
) -> El {
    let accessible = format!("{title} · {detail}");
    let muted = k.c.text_muted;
    let button = Button::new(accessible)
        .variant(ButtonVariant::Ghost)
        .label_with(move |_font, ink| {
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(icon(glyph, ui::icon_size::ACTION).color(muted))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(ui::label(title, 14.0, ink).truncate().w_full())
                        .child(ui::label(detail, 12.0, muted).truncate().w_full()),
                )
                .children(trailing)
        })
        .build(k)
        .h(56.0)
        .key(key);
    ui::list_row(button, false, k)
}

fn session_link(session: Session, k: &Kit) -> El {
    let key = session.key;
    let name = match key {
        SessionKey::Review(id) => format!("open-review-{id}"),
        SessionKey::Play(id) => format!("open-play-{id}"),
    };
    link(name, session.icon, session.title, session.status, None, k)
        .on_press(move |s: &mut State| s.activate_session(key))
}

/// The session to resume beside its board.
fn resume(session: Session, others: Vec<Session>, size: f32, below: bool, k: &Kit) -> El {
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
                        if below { 18.0 } else { 24.0 },
                        k.c.text_base,
                    )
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
    let others = (!others.is_empty()).then(|| {
        col()
            .key("start-others")
            .w_full()
            .gap(8.0)
            .child(ui::section_title("Também abertas", k))
            .child(ui::list(k).children(others.into_iter().map(|other| session_link(other, k))))
    });
    let hero = |details: El| {
        row()
            .key("start-session")
            .w_full()
            .items_start()
            .gap(if below { 16.0 } else { GAP })
            .child(
                board::read_only(
                    session.pieces,
                    session.flipped,
                    size,
                    format!("Posição atual: {}", session.title),
                )
                .key("start-board"),
            )
            .child(details)
    };
    if below {
        col()
            .w_full()
            .gap(16.0)
            .child(hero(details))
            .children(others)
    } else {
        hero(details.children(others))
    }
}

/// The three ways to begin.
fn actions(k: &Kit) -> El {
    let action = |key: &str, glyph, title: &str, detail: &str| {
        link(key.into(), glyph, title.into(), detail.into(), None, k)
    };
    ui::list(k)
        .child(
            action(
                "start-new-game",
                &icons::GAME,
                "Jogar contra Stockfish",
                "Escolha a força e a cor",
            )
            .on_press(State::open_play_setup),
        )
        .child(
            action(
                "start-import",
                &icons::REVIEW,
                "Revisar uma partida",
                "De um arquivo, PGN ou Chess.com",
            )
            .on_press(|s: &mut State| s.navigate(Page::Home)),
        )
        .child(
            action(
                "start-training",
                &icons::STAR,
                "Treinar puzzles",
                "No seu nível, um após o outro",
            )
            .on_press(|s: &mut State| s.navigate(Page::Puzzles)),
        )
}

/// Nothing to resume: the ways to begin take the place of the session.
fn welcome(size: f32, below: bool, k: &Kit) -> El {
    let board = board::read_only(
        crate::variation::board(&Chess::default()),
        false,
        size,
        "Posição inicial".into(),
    )
    .key("start-board");
    if below {
        // The actions are the page here; the board would push them away.
        return actions(k);
    }
    row()
        .w_full()
        .items_start()
        .gap(GAP)
        .child(board)
        .child(actions(k).key("start-actions").w(0.0).grow(1.0))
}

/// Today's puzzle and goal. `wide` puts them side by side.
fn today(s: &State, wide: bool, k: &Kit) -> El {
    let t = &s.puzzles;
    let failed = t.overview.is_none()
        && !t.importing()
        && (!t.status.is_empty() || s.bridge_error.is_some());
    let content = if failed {
        col()
            .key("start-puzzles-failed")
            .gap(12.0)
            .child(
                ui::label(
                    "Não foi possível carregar o puzzle de hoje.",
                    14.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            )
            .child(
                row().child(
                    ui::secondary_button("start-puzzles", "Abrir puzzles", k)
                        .on_press(|s: &mut State| s.navigate(Page::Puzzles)),
                ),
            )
    } else {
        let daily = puzzles::daily_summary(t, k);
        let daily = col()
            .gap(10.0)
            .child(
                row()
                    .center_y()
                    .gap(8.0)
                    .child(ui::label("Puzzle diário", 15.0, k.c.text_base))
                    .child(rune::el().grow(1.0))
                    .child(ui::label(daily.tag, 13.0, daily.tag_color)),
            )
            .child(
                ui::label(daily.detail, 13.0, k.c.text_muted)
                    .wrap()
                    .w_full(),
            )
            .child(
                row().child(
                    ui::secondary_button("start-daily", daily.action, k)
                        .disabled(!daily.available)
                        .opacity(if daily.available { 1.0 } else { 0.45 })
                        .on_press(State::open_daily_puzzle),
                ),
            );
        let goal = puzzles::goal(t, k);
        if wide {
            row()
                .items_start()
                .gap(32.0)
                .child(daily.key("start-daily-card").w(0.0).grow(1.0))
                .child(goal.key("start-goal").w(0.0).grow(1.0))
        } else {
            col()
                .gap(16.0)
                .child(goal.key("start-goal"))
                .child(ui::rule(k))
                .child(daily.key("start-daily-card"))
        }
    };
    ui::section("Hoje", content, k)
}

fn recent_review(game: &GameSummary, k: &Kit) -> El {
    let id = game.id;
    let date = history::display_date(&game.created_at);
    let day = date.split(' ').next().unwrap_or_default();
    link(
        format!("start-recent-{id}"),
        &icons::HISTORY,
        format!("{} × {}", game.white, game.black),
        format!(
            "{day} · Brancas {:.1}% · Pretas {:.1}%",
            game.accuracy_white, game.accuracy_black
        ),
        Some(
            Badge::new(&game.result)
                .mono()
                .build(k)
                .radius(ui::RADIUS_DETAIL),
        ),
        k,
    )
    .on_press(move |s: &mut State| s.history_open(id, false))
}

fn recents(s: &State, k: &Kit) -> El {
    col()
        .w_full()
        .gap(8.0)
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
        .child(
            ui::list(k).children(
                s.history
                    .items
                    .iter()
                    .take(RECENT_REVIEWS)
                    .map(|game| recent_review(game, k)),
            ),
        )
}

pub fn view(s: &State, k: &Kit, layout: Layout) -> El {
    let width = (layout.width - layout.padding() * 2.0).min(ui::PAGE_WIDTH);
    let size = board_size(layout, width);
    let two_columns = width >= TWO_COLUMNS;
    let current = s
        .sessions_to_continue()
        .and_then(|(key, others)| Some((session(s, key, k)?, others)));
    let resuming = current.is_some();
    let mut content = col().w_full().gap(GAP).child(
        ui::page_header(
            if resuming { "Continuar" } else { "Começar" },
            None,
            None,
            k,
        )
        .key("start-title"),
    );
    if let Some(error) = &s.history.error {
        content = content.child(
            ui::error_callout(&format!("{}: {error}", s.history.error_context()), k)
                .key("start-error")
                .w_full(),
        );
    }
    content = match current {
        Some((current, others)) => {
            let others = others
                .into_iter()
                .filter_map(|key| session(s, key, k))
                .take(OTHER_SESSIONS)
                .collect();
            let today = today(s, false, k).key("start-today");
            let begin = col()
                .key("start-begin")
                .gap(10.0)
                .child(ui::section_title("Começar", k))
                .child(actions(k));
            content
                .child(resume(current, others, size, !two_columns, k).key("start-resume"))
                .child(if two_columns {
                    row()
                        .key("start-columns")
                        .w_full()
                        .items_start()
                        .gap(GAP)
                        .child(today.w(size))
                        .child(begin.w(0.0).grow(1.0))
                } else {
                    col()
                        .key("start-columns")
                        .w_full()
                        .gap(GAP)
                        .child(today)
                        .child(begin.w_full())
                })
        }
        None => content
            .child(welcome(size, !two_columns, k).key("start-welcome"))
            .child(today(s, two_columns, k).key("start-today")),
    };
    if !s.history.items.is_empty() {
        content = content.child(recents(s, k).key("start-recents"));
    }
    ui::page("start-page", content, layout.padding(), ui::PAGE_WIDTH)
}
