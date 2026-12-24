//! The review page: say which game, choose an analysis profile, start.
//!
//! [`view`] reads the study field; [`configure`] is the same page after a
//! finished match already chose the game.
use super::{icons, position_preview, position_preview::Setup, study, ui};
use crate::{
    features::study::StudyInput,
    game::Game,
    layout::Layout,
    state::{Page, State},
};
use engineroom_backend::imports::RemoteGame;
use rune::{El, col, el, icon, row};
use rune_kit::{ControlSize, Kit, Select, TextInput};

/// Time controls of the results filter: the shown name and the stored one.
const SPEEDS: [(&str, &str); 5] = [
    ("Todos os ritmos", ""),
    ("Bullet", "bullet"),
    ("Blitz", "blitz"),
    ("Rápida", "rapid"),
    ("Diária", "daily"),
];

/// The loaded games the filters show, by their index.
fn visible_games(s: &State) -> Vec<(usize, &RemoteGame)> {
    if !s.import.shows_chess() {
        return Vec::new();
    }
    let chess = &s.import.chess;
    let speed = SPEEDS[chess.speed.min(SPEEDS.len() - 1)].1;
    let query = chess.filter.text.trim().to_lowercase();
    let plays = |name: &str| name.to_lowercase().contains(&query);
    chess
        .games
        .iter()
        .enumerate()
        .filter(|(_, game)| speed.is_empty() || game.time_class.as_deref() == Some(speed))
        .filter(|(_, game)| {
            query.is_empty() || plays(&game.white.username) || plays(&game.black.username)
        })
        .collect()
}

pub fn view(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let input = s.import.study();
    let games = visible_games(s);
    let selected = s
        .import
        .chess
        .selected
        .filter(|selected| games.iter().any(|(index, _)| index == selected));
    let preview = position_preview::board_size(layout).map(|size| {
        let empty = |caption: &str| position_preview::game(&Game::empty(), false, size, caption, k);
        let shown = |game: &Game, flipped: bool| {
            let caption = format!("Posição final · {}", study::summary(game));
            position_preview::game(game, flipped, size, &caption, k)
        };
        let board = match (&*input, selected) {
            (StudyInput::Game(game), _) if !game.moves.is_empty() => shown(game, false),
            (_, Some(index)) => {
                let remote = &s.import.chess.games[index];
                let user = s.import.chess.username.text.trim();
                match crate::game::parse(&remote.pgn) {
                    Ok(game) if !game.moves.is_empty() => {
                        shown(&game, remote.black.username.eq_ignore_ascii_case(user))
                    }
                    _ => empty("Esta partida não tem lances para mostrar."),
                }
            }
            _ => empty("A posição final aparece aqui quando você escolher uma partida."),
        };
        (size, board)
    });
    let button = ui::primary_button("start-review", "Analisar partida", k);
    let action = match (&*input, selected) {
        (StudyInput::Game(_) | StudyInput::Invalid(_), _) => button.on_press(State::confirm_study),
        (_, Some(index)) => button.on_press(move |s: &mut State| s.analyze_chesscom(index)),
        _ => button.disabled(true).opacity(0.45),
    };
    let results = s
        .import
        .shows_chess()
        .then(|| results(s, &games, k, layers));
    ui::screen(
        ui::bar("Revisar", None, k),
        Setup {
            key: "import-page",
            form: study::field(s, study::Place::Review, k, layers),
            preview,
            action,
            tail: results,
        }
        .build(layout),
    )
}

/// The games found on Chess.com for the username in the field.
fn results(s: &State, games: &[(usize, &RemoteGame)], k: &Kit, layers: &mut Vec<El>) -> El {
    let chess = &s.import.chess;
    let note = |text: &str| ui::label(text, 13.0, k.c.text_muted).wrap().w_full();
    let mut content = col().key("source-chesscom").w_full().gap(12.0);
    if !chess.games.is_empty() {
        content = content.child(filters(s, k, layers));
    }
    if let Some(error) = &s.import.error {
        content = content.child(ui::error_callout(error, k).w_full().key("chess-error"));
    } else if let Some(warning) = &chess.warning {
        content = content.child(
            ui::warning_callout(warning, k)
                .w_full()
                .key("chess-warning"),
        );
    } else if chess.loading && chess.games.is_empty() {
        content = content.child(
            note("Buscando partidas no Chess.com…")
                .role("status")
                .key("chess-loading"),
        );
    } else if chess.searched && chess.games.is_empty() && !chess.loading {
        content = content.child(if chess.cursor.is_some() {
            note("Nenhuma partida disponível neste período. Busque nos meses anteriores.")
                .key("chess-older-hint")
        } else {
            ui::empty_state(
                "Nenhuma partida encontrada",
                chess
                    .skipped
                    .is_none()
                    .then_some("Confira o nome de usuário e tente de novo."),
                None,
                None,
                k,
            )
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
                    .children(games.iter().map(|(index, game)| found(s, *index, game, k)))
            });
    }
    let more = chess.cursor.is_some().then(|| {
        let title = if chess.loading {
            "Carregando…"
        } else if s.import.error.is_some() || chess.warning.is_some() {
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
    content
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

fn filters(s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let speed = Select::new("chess-speed", &SPEEDS.map(|(name, _)| name))
        .label("Filtrar por ritmo")
        .width(160.0)
        .current(Some(SPEEDS[s.import.chess.speed.min(4)].0))
        .open(s.import.chess.speed_open)
        .on_toggle(|s: &mut State| s.import.chess.speed_open = !s.import.chess.speed_open)
        .on_close(|s: &mut State| s.import.chess.speed_open = false)
        .on_choose(|s: &mut State, name, _| {
            s.import.chess.speed_open = false;
            s.import.chess.speed = SPEEDS
                .iter()
                .position(|(speed, _)| *speed == name)
                .unwrap_or_default();
            sync_selection(s);
        })
        .build(k, layers);
    row()
        .key("chess-filters")
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            col().key("chess-filter-name").grow(1.0).w(0.0).child(
                TextInput::new(&s.import.chess.filter)
                    .label("Filtrar partidas por jogador")
                    .placeholder("Filtrar por jogador")
                    .height(32.0)
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.import.chess.filter)
                    .on_change(|s: &mut State, _| sync_selection(s))
                    .build(&ui::field_kit(k))
                    .key("chess-filter"),
            ),
        )
        .child(speed)
}

fn sync_selection(s: &mut State) {
    let query = s.import.chess.filter.text.clone();
    s.chess_sync_selection(s.import.chess.speed, &query);
}

/// One game of the results, seen from the searched player's side.
fn found(s: &State, index: usize, game: &RemoteGame, k: &Kit) -> El {
    let username = s.import.chess.username.text.trim();
    let side = if game.white.username.eq_ignore_ascii_case(username) {
        Some(true)
    } else if game.black.username.eq_ignore_ascii_case(username) {
        Some(false)
    } else {
        None
    };
    let title = match side {
        Some(true) => format!("contra {}", game.black.username),
        Some(false) => format!("contra {}", game.white.username),
        None => format!("{} × {}", game.white.username, game.black.username),
    };
    let outcome = match (side, game.result.as_str()) {
        (Some(true), "1-0") | (Some(false), "0-1") => "Vitória",
        (Some(false), "1-0") | (Some(true), "0-1") => "Derrota",
        (Some(_), "1/2-1/2") => "Empate",
        (_, result) => result,
    };
    let color = match side {
        Some(true) => "de brancas",
        Some(false) => "de pretas",
        None => "",
    };
    let speed = SPEEDS
        .iter()
        .find(|(_, stored)| game.time_class.as_deref() == Some(*stored))
        .map_or("Outro ritmo", |(name, _)| name);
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
    let detail = [outcome, color, speed, &date]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let cell = |text: &str, width: f32| {
        row()
            .w(width)
            .center_y()
            .child(ui::label(text, 13.0, k.c.text_muted).truncate())
    };
    let mark = if selected {
        icon(&icons::CHECK, ui::icon_size::ACTION).color(k.c.text_base)
    } else {
        el()
    };
    ui::line(
        row()
            .center_y()
            .gap(8.0)
            .child(
                col()
                    .key("players")
                    .grow(1.0)
                    .w(0.0)
                    .child(ui::label(&title, 14.0, k.c.text_base).truncate()),
            )
            .child(cell(outcome, 56.0).key("outcome"))
            .child(cell(speed, 52.0).key("speed"))
            .child(cell(&date, 76.0).key("date"))
            .child(row().key("mark").w(16.0).child(mark)),
        selected,
        k,
    )
    .key(format!("chess-game-{}", s.import.chess.offset + index))
    .focusable(true)
    .press_on_return()
    .role("radio")
    .checked(selected)
    .label(format!("{title} · {detail}"))
    .help(format!("{title} · {detail}"))
    .hover_fill(k.c.layer_01)
    .on_press(move |s: &mut State| s.chess_select(index))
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
pub fn configure(s: &State, k: &Kit, layout: Layout, layers: &mut Vec<El>) -> El {
    let game = s.game();
    let preview = position_preview::board_size(layout).map(|size| {
        let caption = format!("Posição final · {}", study::summary(game));
        (size, position_preview::game(game, false, size, &caption, k))
    });
    let chosen = row()
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(200.0)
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
                .child(
                    ui::label(study::summary(game), 13.0, k.c.text_muted)
                        .wrap()
                        .w_full(),
                ),
        )
        .child(
            ui::secondary_button("import-back", "Trocar partida", k)
                .on_press(|s: &mut State| s.navigate(Page::Home)),
        );
    let form = ui::group(
        col()
            .gap(16.0)
            .child(chosen)
            .child(row().child(study::profile(s, k, layers)))
            .children(study::manual_limits(s, k)),
        k,
    );
    ui::screen(
        ui::bar("Revisar", None, k),
        Setup {
            key: "configure-page",
            form,
            preview,
            action: ui::primary_button("start-review", "Analisar partida", k)
                .on_press(|s: &mut State| s.start_review()),
            tail: None,
        }
        .build(layout),
    )
}

#[cfg(test)]
mod tests {
    use super::game_date;

    #[test]
    fn pgn_dates_read_in_local_order() {
        assert_eq!(game_date("2026.11.08"), "08/11/2026");
        assert_eq!(game_date("2026.??.??"), "");
        assert_eq!(game_date("ontem"), "");
    }
}
