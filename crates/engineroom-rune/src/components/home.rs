//! The review page: say which game, choose an analysis profile, start.
//!
//! [`view`] reads the study field and the games listed from Chess.com;
//! [`configure`] is the same page after a finished match already chose the game.
use super::{icons, position_preview, study, ui};
use crate::{
    features::{
        import::{Outcome, SPEED_CLASSES, outcome, played_white},
        study::StudyInput,
    },
    game::Game,
    layout::Layout,
    state::{Page, State},
};
use engineroom_backend::imports::RemoteGame;
use rune::{Color, El, ScrollSpec, col, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Select};

/// Names of [`SPEED_CLASSES`].
const SPEEDS: [&str; 5] = ["Todos os ritmos", "Bullet", "Blitz", "Rápida", "Diária"];
const OUTCOMES: [(&str, Option<Outcome>); 4] = [
    ("Todos os resultados", None),
    ("Vitórias", Some(Outcome::Won)),
    ("Derrotas", Some(Outcome::Lost)),
    ("Empates", Some(Outcome::Drawn)),
];

/// Content width below which the panels stack.
const WIDE: f32 = 860.0;
const MAX_BOARD: f32 = 440.0;
const MIN_BOARD: f32 = 240.0;
/// Everything in the game panel but its board: margins, player rows, caption,
/// profiles, button and the gaps between them.
const PANEL_CHROME: f32 = 278.0;
/// Height the limits of the manual profile add to it.
const LIMITS: f32 = 216.0;
/// Height the study field takes over the game when the panels stack.
const FIELD: f32 = 150.0;

/// The loaded games the filters show, by their index.
fn visible_games(s: &State) -> Vec<(usize, &RemoteGame)> {
    let chess = &s.import.chess;
    chess
        .games
        .iter()
        .enumerate()
        .filter(|(_, game)| chess.shows(game))
        .collect()
}

/// Largest board above the list, so its first games stay in sight.
const STACKED_BOARD: f32 = 320.0;

/// Board side of a game panel `width` wide, or `None` when the board would
/// push the button out of a window with `height` left for the panel.
fn board_size(s: &State, width: f32, height: f32, most: f32) -> Option<f32> {
    let limits = if s.profile() == crate::state::Profile::Manual {
        LIMITS
    } else {
        0.0
    };
    let size = (width - ui::CARD_PADDING * 2.0)
        .min(height - PANEL_CHROME - limits)
        .min(most);
    (size >= MIN_BOARD).then(|| (size / 8.0).floor() * 8.0)
}

/// The game to analyse, seen from Black's side when `flipped`.
struct Chosen<'a> {
    game: &'a Game,
    flipped: bool,
    caption: String,
}

/// The chosen game, how to analyse it and the button that does it.
fn game_panel(
    s: &State,
    chosen: Option<Chosen<'_>>,
    board: Option<f32>,
    back: Option<El>,
    action: El,
    k: &Kit,
) -> El {
    let mut content = col().w_full().gap(16.0);
    if let Some(back) = back {
        content = content.child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(
                    ui::card_title("Partida para revisar", k)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(back),
        );
    }
    content = match (board, chosen) {
        (Some(size), chosen) => {
            let empty = Game::empty();
            let Chosen {
                game,
                flipped,
                caption,
            } = chosen.unwrap_or_else(|| Chosen {
                game: &empty,
                flipped: false,
                caption: "Escolha uma partida da lista ou cole um PGN.".into(),
            });
            content.child(
                row().w_full().justify_center().child(
                    position_preview::game(game, flipped, size, &caption, k)
                        .key("position-preview")
                        .w(size),
                ),
            )
        }
        (None, Some(Chosen { game, caption, .. })) => content.child(
            col()
                .key("game-summary")
                .w_full()
                .gap(4.0)
                .child(
                    ui::label(
                        format!("{} × {}", game.white, game.black),
                        16.0,
                        k.c.text_base,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(ui::label(caption, 13.0, k.c.text_muted).wrap().w_full()),
        ),
        (None, None) => content.child(
            ui::label("Escolha uma partida para analisar.", 14.0, k.c.text_muted)
                .wrap()
                .w_full(),
        ),
    };
    ui::card(
        content
            .child(study::profiles(s, k))
            .children(study::manual_limits(s, k))
            .child(col().key("game-action").w_full().child(action.w_full())),
        k,
    )
}

/// A column that scrolls on its own, with room for the focus rings of its content.
fn scrolling(key: &'static str, content: El, padding: f32) -> El {
    const RING: f32 = 4.0;
    col()
        .key(key)
        .h_full()
        .mx(-RING)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(col().w_full().px(RING).py(padding).child(content))
}

pub fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let padding = layout.padding();
    let width = (layout.width - padding * 2.0).min(ui::PANEL_WIDTH);
    let height = layout.height - engineroom_ui::BAR_HEIGHT;
    let wide = width >= WIDE;
    let half = ((width - ui::PANEL_GAP) / 2.0).floor();
    let input = s.import.study();
    let chess = &s.import.chess;
    let selected = chess.selected;
    let remote = chess.shown_game();
    // The last choice counts: typing a game unselects the listed one.
    let game = match (&*input, selected) {
        (_, Some(index)) => remote.as_deref().map(|game| {
            let listed = &chess.games[index];
            Chosen {
                game,
                flipped: played_white(listed, &chess.searched_username) == Some(false),
                caption: format!("{} · {}", listed.result, study::length(game)),
            }
        }),
        (StudyInput::Game(game), None) => Some(Chosen {
            game,
            flipped: false,
            caption: study::summary(game),
        }),
        _ => None,
    };
    let button = ui::primary_button("start-review", "Analisar partida", k);
    let action = match (&*input, selected) {
        (_, Some(index)) => button.on_press(move |s: &mut State| s.analyze_chesscom(index)),
        (StudyInput::Game(_), None) => button.on_press(State::confirm_study),
        // The first press says what is wrong; until the text changes, another
        // one would only repeat it.
        (StudyInput::Invalid(_), None) if s.import.error.is_none() => {
            button.on_press(State::confirm_study)
        }
        _ => button.disabled(true).opacity(0.45),
    };
    let (panel, room, most) = if wide {
        (half, height - padding * 2.0, MAX_BOARD)
    } else {
        (width, height - padding - FIELD, STACKED_BOARD)
    };
    let field = study::field(s, study::Place::Review, panel, k, layers);
    let list = results(s, panel - ui::CARD_PADDING * 2.0, k, layers);
    let panel =
        game_panel(s, game, board_size(s, panel, room, most), None, action, k).key("game-panel");
    let body = if wide {
        let half = |column: El| column.w(half + 8.0);
        let left = col().w_full().gap(ui::PANEL_GAP).child(field).child(list);
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(padding)
            .justify_center()
            .child(
                row()
                    .key("import-page")
                    .h_full()
                    .w(width)
                    .gap(ui::PANEL_GAP)
                    .child(half(scrolling("review-games", left, padding)))
                    .child(half(scrolling("review-game", panel, padding))),
            )
    } else {
        let content = col()
            .w_full()
            .gap(ui::PANEL_GAP)
            .child(field)
            .child(panel)
            .child(list);
        ui::page("import-page", content, padding, ui::PANEL_WIDTH)
    };
    ui::screen(ui::bar("Revisar", None, k), body)
}

/// How long ago the listing was read.
fn ago(seconds: i64) -> String {
    let count =
        |n: i64, one: &str, many: &str| format!("há {n} {}", if n == 1 { one } else { many });
    match seconds {
        ..60 => "agora".into(),
        60..3600 => count(seconds / 60, "minuto", "minutos"),
        3600..86400 => count(seconds / 3600, "hora", "horas"),
        _ => count(seconds / 86400, "dia", "dias"),
    }
}

/// What the list is, whose games it has and since when.
fn results_head(s: &State, k: &Kit) -> El {
    let chess = &s.import.chess;
    let mut lines = col()
        .grow(1.0)
        .w(0.0)
        .gap(2.0)
        .child(ui::card_title("Partidas no Chess.com", k));
    if !chess.listing() {
        return row().w_full().child(lines);
    }
    let state = if chess.refreshing() {
        Some("atualizando…".to_owned())
    } else {
        chess
            .updated
            .map(|at| format!("atualizado {}", ago(crate::state::unix_now() - at)))
    };
    let about = [Some(chess.searched_username.clone()), state]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    lines = lines.child(
        ui::label(about, 13.0, k.c.text_muted)
            .key("chess-about")
            .truncate(),
    );
    let refresh = (!chess.loading).then(|| {
        ui::ghost_button("chess-refresh", "Atualizar", ControlSize::Large, k)
            .help("Busca as partidas mais novas. Exige internet.")
            .on_press(State::refresh_chesscom)
    });
    // A first search has nothing to forget yet: its only way out is to cancel.
    let searching = chess.loading && chess.games.is_empty();
    let forget = (!searching).then(|| {
        ui::icon_feedback(
            IconButton::new(&icons::CLOSE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Large)
                .label("Esquecer usuário")
                .help("Esquecer usuário e apagar esta lista")
                .build(k),
            k,
        )
        .key("chess-forget")
        .on_press(State::forget_chesscom)
    });
    row()
        .w_full()
        .center_y()
        .gap(4.0)
        .child(lines)
        .children(refresh)
        .children(forget)
}

/// The games of the searched username, in a panel with `width` for them.
fn results(s: &State, width: f32, k: &Kit, layers: &mut Vec<El>) -> El {
    let chess = &s.import.chess;
    let note = |text: &str| ui::note(text, k);
    let mut content = col()
        .w_full()
        .gap(12.0)
        .child(results_head(s, k).key("chess-head"));
    if !chess.listing() {
        content = content.child(note(
            "Digite seu usuário do Chess.com no campo acima. As partidas ficam guardadas aqui para a próxima vez.",
        ).key("chess-hint"));
        let user = s.preferences.chess_username.clone();
        if !user.is_empty() {
            content = content.child(
                row().child(
                    ui::secondary_button(
                        "study-suggestion",
                        &format!("Buscar partidas de {user}"),
                        k,
                    )
                    .help("Busca no Chess.com. Exige internet.")
                    .on_press(move |s: &mut State| s.search_username(&user)),
                ),
            );
        }
        return ui::card(content, k).key("source-chesscom");
    }
    let games = visible_games(s);
    if !chess.games.is_empty() {
        content = content.child(filters(s, width, k, layers));
    }
    if let Some(error) = &chess.error {
        content = content.child(ui::error_callout(error, k).w_full().key("chess-error"));
    } else if let Some(warning) = &chess.warning {
        content = content.child(
            ui::warning_callout(warning, k)
                .w_full()
                .key("chess-warning"),
        );
    } else if chess.loading && chess.games.is_empty() {
        content = content
            .child(
                ui::analysis_label(
                    "Buscando partidas no Chess.com…",
                    rune::TextStyle::new(13.0, 400.0),
                    s,
                    k,
                )
                .role("status")
                .key("chess-loading"),
            )
            .child(ui::loading_rows(5, ui::ROW_HEIGHT, k));
    } else if chess.games.is_empty() {
        content = content.child(if chess.cursor.is_some() {
            note("Nenhuma partida disponível neste período. Busque nos meses anteriores.")
                .key("chess-older-hint")
        } else {
            note(if chess.skipped.is_none() {
                "Nenhuma partida encontrada. Confira o nome de usuário e tente de novo."
            } else {
                "Nenhuma partida encontrada."
            })
            .key("chess-empty")
        });
    }
    if !chess.loading
        && let Some(info) = &chess.skipped
    {
        content = content.child(note(info).key("chess-skipped"));
    }
    if !chess.games.is_empty() {
        content = content
            .child(
                ui::label(count(s, games.len()), 12.0, k.c.text_muted)
                    .key("chess-count")
                    .wrap()
                    .w_full(),
            )
            .child(if games.is_empty() {
                note("Nenhuma partida corresponde aos filtros nos resultados carregados.")
                    .key("chess-filter-empty")
            } else {
                ui::rows()
                    .key("chess-results")
                    .role("radiogroup")
                    .label("Partidas encontradas")
                    // Filtered many times in a row: the rows land at once.
                    .instant_changes()
                    .children(games.iter().map(|(index, game)| found(s, *index, game, k)))
            });
    }
    let more = chess.cursor.is_some().then(|| {
        let title = if chess.loading {
            "Carregando…"
        } else if chess.error.is_some() || chess.warning.is_some() {
            "Tentar novamente"
        } else {
            "Mais partidas"
        };
        ui::secondary_button("chess-next", title, k)
            .disabled(chess.loading)
            .opacity(if chess.loading { 0.45 } else { 1.0 })
            .on_press(State::next_chesscom)
    });
    let cancel = chess.loading.then(|| {
        ui::ghost_button("chess-cancel", "Cancelar", ControlSize::ExtraLarge, k)
            .on_press(State::cancel_chesscom)
    });
    if more.is_some() || cancel.is_some() {
        content = content.child(
            row()
                .key("chess-next-row")
                .gap(8.0)
                .children(more)
                .children(cancel),
        );
    }
    ui::card(content, k).key("source-chesscom")
}

fn count(s: &State, visible: usize) -> String {
    let chess = &s.import.chess;
    let loaded = chess.games.len();
    let range = if chess.offset > 0 {
        format!("Partidas {}–{} · ", chess.offset + 1, chess.offset + loaded)
    } else {
        String::new()
    };
    let noun = if loaded == 1 { "partida" } else { "partidas" };
    if visible == loaded {
        format!("{range}{loaded} {noun}")
    } else {
        format!("{range}{visible} de {loaded} {noun}")
    }
}

/// Panel width from which the filters fit in one line.
const FILTER_LINE: f32 = 480.0;

fn filters(s: &State, width: f32, k: &Kit, layers: &mut Vec<El>) -> El {
    let chess = &s.import.chess;
    let line = width >= FILTER_LINE;
    let menu = if line {
        148.0
    } else {
        ((width - 8.0) / 2.0).floor()
    };
    let speed = Select::new("chess-speed", &SPEEDS)
        .label("Filtrar por ritmo")
        .width(menu)
        .current(Some(SPEEDS[chess.speed.min(4)]))
        .open(chess.speed_open)
        .on_toggle(|s: &mut State| s.import.chess.speed_open = !s.import.chess.speed_open)
        .on_close(|s: &mut State| s.import.chess.speed_open = false)
        .on_choose(|s: &mut State, name, _| {
            let chess = &mut s.import.chess;
            chess.speed_open = false;
            chess.speed = SPEEDS
                .iter()
                .position(|speed| *speed == name)
                .unwrap_or_default();
            chess.sync_selection();
        })
        .build(k, layers);
    let current = OUTCOMES
        .iter()
        .find(|(_, outcome)| *outcome == chess.outcome)
        .map(|(name, _)| *name);
    let ended = Select::new("chess-outcome", &OUTCOMES.map(|(name, _)| name))
        .label("Filtrar por resultado")
        .width(menu)
        .current(current)
        .open(chess.outcome_open)
        .on_toggle(|s: &mut State| s.import.chess.outcome_open = !s.import.chess.outcome_open)
        .on_close(|s: &mut State| s.import.chess.outcome_open = false)
        .on_choose(|s: &mut State, name, _| {
            let chess = &mut s.import.chess;
            chess.outcome_open = false;
            chess.outcome = OUTCOMES
                .iter()
                .find(|(shown, _)| *shown == name)
                .and_then(|(_, outcome)| *outcome);
            chess.sync_selection();
        })
        .build(k, layers);
    let name = col().key("chess-filter-name").child(
        ui::search_field(
            &chess.filter,
            "Filtrar partidas por jogador",
            "Filtrar por jogador",
            |s: &mut State| &mut s.import.chess.filter,
            |s| s.import.chess.sync_selection(),
        )
        .build(&ui::field_kit(k))
        .key("chess-filter"),
    );
    row()
        .key("chess-filters")
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(if line {
            name.grow(1.0).w(0.0)
        } else {
            name.w_full()
        })
        .child(speed)
        .child(ended)
}

/// Color of a result, always beside its name.
fn result_color(outcome: Option<Outcome>, k: &Kit) -> Color {
    match outcome {
        Some(Outcome::Won) => k.c.success.fg,
        Some(Outcome::Lost) => k.c.danger.fg,
        Some(Outcome::Drawn) | None => k.c.text_muted,
    }
}

/// One game of the results, seen from the searched player's side.
fn found(s: &State, index: usize, game: &RemoteGame, k: &Kit) -> El {
    let user = &s.import.chess.searched_username;
    let side = played_white(game, user);
    let outcome = outcome(game, user);
    let (title, rating) = match side {
        Some(white) => {
            let rival = if white { &game.black } else { &game.white };
            (rival.username.clone(), rival.rating)
        }
        None => (
            format!("{} × {}", game.white.username, game.black.username),
            None,
        ),
    };
    let ended = match outcome {
        Some(Outcome::Won) => "Vitória",
        Some(Outcome::Lost) => "Derrota",
        Some(Outcome::Drawn) => "Empate",
        None => &game.result,
    };
    let color = match side {
        Some(true) => "de brancas",
        Some(false) => "de pretas",
        None => "",
    };
    let speed = SPEED_CLASSES
        .iter()
        .position(|class| game.time_class.as_deref() == Some(*class))
        .map_or("Outro ritmo", |index| SPEEDS[index]);
    let date = game
        .pgn
        .lines()
        .find_map(|line| {
            line.strip_prefix("[UTCDate \"")
                .or_else(|| line.strip_prefix("[Date \""))
        })
        .and_then(|line| line.strip_suffix("\"]"))
        .map_or_else(String::new, game_date);
    let selected = s.import.chess.selected == Some(index);
    let detail = [ended, color, speed, &date]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let title = match side {
        Some(_) => format!("contra {title}"),
        None => title,
    };
    let rating = rating.map(|rating| rating.to_string());
    let cell = |text: &str, width: f32, color: Color| {
        row()
            .w(width)
            .center_y()
            .child(ui::label(text, 13.0, color).truncate())
    };
    let muted = k.c.text_muted;
    ui::line(
        row()
            .center_y()
            .gap(12.0)
            .child(
                row()
                    .key("players")
                    .grow(1.0)
                    .w(0.0)
                    .center_y()
                    .gap(6.0)
                    .child(
                        ui::label(
                            title.strip_prefix("contra ").unwrap_or(&title),
                            14.0,
                            k.c.text_base,
                        )
                        .truncate()
                        .min_w(0.0),
                    )
                    .children(rating.map(|rating| ui::label(rating, 13.0, muted).key("rating"))),
            )
            .child(cell(ended, 48.0, result_color(outcome, k)).key("outcome"))
            .child(cell(speed, 48.0, muted).key("speed"))
            .child(cell(&date, 72.0, muted).key("date")),
        selected,
        k,
    )
    .key(format!("chess-game-{}", s.import.chess.offset + index))
    .focusable(true)
    .on_key(move |s: &mut State, event, tx| {
        if event.key != rune::Key::Enter {
            return false;
        }
        if s.import.chess.selected == Some(index) {
            s.analyze_chesscom(index);
        } else {
            tx.settle();
            s.import.chess.select(index);
        }
        true
    })
    .role("radio")
    .checked(selected)
    .label(format!("{title} · {detail}"))
    .help(format!("{title} · {detail}. Clique duplo analisa."))
    .hover_fill(if selected {
        k.c.bg_accent.alpha(0.26)
    } else {
        k.c.layer_01
    })
    .press_fill(k.c.bg_accent.alpha(0.14))
    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
        // Crossfading unrelated positions would show pieces from both games.
        if s.import.chess.selected != Some(index) {
            tx.settle();
        }
        s.press_chesscom(index);
    })
}

/// `2026.11.08`, as PGN writes it, as `08/11/2026`.
fn game_date(stored: &str) -> String {
    let parts: Vec<_> = stored.split('.').collect();
    match parts[..] {
        [year, month, day] if !stored.contains('?') => format!("{day}/{month}/{year}"),
        _ => String::new(),
    }
}

/// The review page once a finished match chose the game.
pub fn configure(s: &State, k: &Kit, layout: Layout) -> El {
    let padding = layout.padding();
    let width = (layout.width - padding * 2.0).min((ui::PANEL_WIDTH - ui::PANEL_GAP) / 2.0);
    // The row naming the page's game sits over the board.
    let room = layout.height - engineroom_ui::BAR_HEIGHT - padding * 2.0 - 48.0;
    let back = ui::action(
        "import-back",
        ui::escape_button("Trocar partida")
            .variant(rune_kit::ButtonVariant::Ghost)
            .control_size(ControlSize::Large),
        k,
    )
    .on_press(|s: &mut State| s.navigate(Page::Home));
    let action = ui::primary_button("start-review", "Analisar partida", k)
        .on_press(|s: &mut State| s.start_review());
    let panel = game_panel(
        s,
        Some(Chosen {
            game: s.game(),
            flipped: s.flipped(),
            caption: study::summary(s.game()),
        }),
        board_size(s, width, room, MAX_BOARD),
        Some(back),
        action,
        k,
    );
    ui::screen(
        ui::bar("Revisar", None, k),
        ui::page("configure-page", panel, padding, width),
    )
}

#[cfg(test)]
mod tests {
    use super::{ago, game_date};

    #[test]
    fn pgn_dates_read_in_local_order() {
        assert_eq!(game_date("2026.11.08"), "08/11/2026");
        assert_eq!(game_date("2026.??.??"), "");
        assert_eq!(game_date("ontem"), "");
    }

    #[test]
    fn the_age_of_a_listing_uses_the_largest_unit() {
        assert_eq!(ago(-5), "agora", "a clock set back");
        assert_eq!(ago(60), "há 1 minuto");
        assert_eq!(ago(7300), "há 2 horas");
        assert_eq!(ago(86_400), "há 1 dia");
        assert_eq!(ago(864_000), "há 10 dias");
    }
}

#[cfg(test)]
#[test]
fn switching_games_shows_one_complete_preview_immediately() {
    let mut rt = crate::tests::runtime();
    crate::fixtures::chess_listing(&mut rt.state);
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    for index in [2, 0, 1] {
        let (x, y) = rt.find(&format!("chess-game-{index}")).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.import.chess.selected, Some(index));
        let mut count = 0;
        for square in 0..64 {
            if let Some((_, opacity)) = rt.presented(&format!("preview-body-{square}")) {
                assert_eq!(opacity, 1.0, "game {index}, square {square}");
                count += 1;
            }
        }
        assert!(count > 0);
    }
}
