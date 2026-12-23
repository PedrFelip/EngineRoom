//! Import and configure flows, composed from Rune controls.
use super::{position_preview, ui};
use crate::{
    game,
    layout::Layout,
    state::{ImportSource, Page, Profile, State},
};
use rune::{El, ScrollSpec, col, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl, TextArea, TextInput};

/// Where the user is in the two-step import flow.
fn steps(configure: bool, k: &Kit) -> El {
    let step = |number: &str, title: &str, done: bool, current: bool| {
        let (fill, ink) = if current {
            (k.c.bg_accent, k.c.text_inverse)
        } else {
            (k.c.layer_02, k.c.text_muted)
        };
        let marker = el().size(20.0, 20.0).radius(10.0).fill(fill).center();
        row()
            .gap(8.0)
            .center_y()
            .child(if done {
                marker.child(icon(&super::icons::CHECK, 12.0).color(ink).a11y_hidden())
            } else {
                marker.child(ui::label(number, 12.0, ink))
            })
            .child(ui::label(
                title,
                12.0,
                if current {
                    k.c.text_base
                } else {
                    k.c.text_muted
                },
            ))
    };
    row()
        .gap(12.0)
        .center_y()
        .child(step("1", "Importar partida", configure, !configure))
        .child(el().size(24.0, 1.0).fill(k.c.border_base).a11y_hidden())
        .child(step("2", "Configurar análise", false, configure))
}

/// The game the import form currently describes, and whether to show it from
/// Black's side because the searched player had Black.
fn previewed_game(s: &State, chess_selected: Option<usize>) -> Option<(game::Game, bool)> {
    match s.import.source {
        ImportSource::Paste => game::parse(&s.import.pgn.text).ok().map(|g| (g, false)),
        ImportSource::ChessCom => {
            let game = s.import.chess.games.get(chess_selected?)?;
            let user = s.import.chess.username.text.trim();
            let black = game.black.username.eq_ignore_ascii_case(user);
            game::parse(&game.pgn).ok().map(|g| (g, black))
        }
        ImportSource::File => None,
    }
}

fn import_preview(s: &State, chess_selected: Option<usize>, size: f32, k: &Kit) -> El {
    match previewed_game(s, chess_selected).filter(|(game, _)| !game.moves.is_empty()) {
        Some((game, flipped)) => position_preview::game(
            &game,
            flipped,
            size,
            &format!(
                "Posição final · {} · {} meios-lances",
                game.event,
                game.moves.len()
            ),
            k,
        ),
        None => position_preview::game(
            &game::Game::empty(),
            false,
            size,
            "A posição final aparece aqui quando você escolher uma partida.",
            k,
        ),
    }
}
pub fn view(s: &State, k: &Kit, layout: Layout) -> El {
    let board_size = position_preview::board_size(layout);
    let mut editor_kit = k.clone();
    editor_kit.ty.ui = k.ty.mono;
    let editor = TextArea::new(&s.import.pgn)
        .label("PGN da partida")
        .placeholder("Cole o PGN da sua partida…\n\n1. e4 e5 2. Nf3 Nc6 …")
        .rows(if layout.height < 650.0 { 6 } else { 9 })
        .max_height(260.0)
        .width(None)
        .on_edit(|s: &mut State| &mut s.import.pgn)
        .on_change(|s: &mut State, _| s.import.error = None)
        .build(&editor_kit)
        .key("pgn-editor");
    let source = match s.import.source {
        ImportSource::File => 0,
        ImportSource::Paste => 1,
        ImportSource::ChessCom => 2,
    };
    let sources = SegmentedControl::new(&["Arquivo PGN", "Colar PGN", "Chess.com"], Some(source))
        .label("Origem da partida")
        .width(None)
        .on_pick(|s: &mut State, index, _| {
            s.select_import_source(match index {
                0 => ImportSource::File,
                1 => ImportSource::Paste,
                _ => ImportSource::ChessCom,
            });
        })
        .build(k)
        .key("import-source");
    let paste_invalid = s.import.source == ImportSource::Paste
        && !s.import.pgn.text.trim().is_empty()
        && game::parse(&s.import.pgn.text).is_err();
    let chess_selected_visible = (s.import.source == ImportSource::ChessCom).then(|| {
        let speeds = ["Todos", "bullet", "blitz", "rapid", "daily"];
        let query = s.import.chess.filter.text.trim().to_lowercase();
        s.import
            .chess
            .games
            .iter()
            .enumerate()
            .find_map(|(index, game)| {
                (s.import.chess.selected == Some(index)
                    && (s.import.chess.speed == 0
                        || game.time_class.as_deref() == Some(speeds[s.import.chess.speed]))
                    && (query.is_empty()
                        || game.white.username.to_lowercase().contains(&query)
                        || game.black.username.to_lowercase().contains(&query)))
                .then_some(index)
            })
    });
    let chess_selected_visible = chess_selected_visible.flatten();
    let preview = if s.import.source != ImportSource::Paste || s.import.pgn.text.trim().is_empty() {
        el()
    } else {
        match game::parse(&s.import.pgn.text) {
            // The board beside the form already names the game.
            Ok(_) if board_size.is_some() => el(),
            Ok(game) => col()
                .gap(6.0)
                .w_full()
                .child(
                    ui::label(
                        format!("{} × {}", game.white, game.black),
                        14.0,
                        k.c.text_base,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    ui::label(
                        format!("{} · {} meios-lances", game.event, game.moves.len()),
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                ),
            Err(error) => ui::error_callout(s.import.error.as_deref().unwrap_or(&error), k)
                .key("import-error")
                .w_full(),
        }
    };
    let source_content = match s.import.source {
        ImportSource::Paste => col()
            .gap(14.0)
            .child(ui::label("Cole a notação da partida", 14.0, k.c.text_base))
            .child(
                ui::label(
                    "Inclua os lances e, se quiser, os dados dos jogadores.",
                    12.0,
                    k.c.text_muted,
                )
                .wrap()
                .w_full(),
            )
            .child(editor)
            .child(preview)
            .key("source-paste"),
        ImportSource::File => col()
            .gap(12.0)
            .child(ui::label("Importar arquivo PGN", 14.0, k.c.text_base))
            .child(
                col()
                    .w_full()
                    .padding(28.0)
                    .gap(12.0)
                    .radius(12.0)
                    .border(
                        1.0,
                        if s.import.file.drag_over {
                            k.c.text_base
                        } else {
                            k.c.border_strong
                        },
                    )
                    .fill(k.c.bg_base)
                    .child(
                        ui::label(
                            "Solte seu arquivo .pgn ou .txt nesta área",
                            16.0,
                            k.c.text_base,
                        )
                        .wrap()
                        .w_full(),
                    )
                    .child(
                        ui::label(
                            "Arraste um arquivo para dentro desta caixa ou use o botão abaixo.",
                            12.0,
                            k.c.text_muted,
                        )
                        .wrap()
                        .w_full(),
                    )
                    .on_drop_hover(|s: &mut State, over, _| s.import.file.drag_over = over)
                    .on_drop_files(|s: &mut State, files, _| {
                        s.import.file.drag_over = false;
                        s.drop_pgn_files(files);
                    })
                    .child(
                        Button::new(if s.import.file.pending_picks > 0 {
                            "Escolhendo arquivo…"
                        } else if s.import.file.loading {
                            "Lendo arquivo…"
                        } else {
                            "Escolher arquivo…"
                        })
                        .control_size(ControlSize::ExtraLarge)
                        .variant(ButtonVariant::Contrast)
                        .disabled(s.import.file.loading || s.import.file.pending_picks > 0 || !s.file_picker_available())
                        .on_press(State::pick_pgn_file)
                        .build(k)
                        .key("choose-file")
                        .opacity(
                            if s.import.file.loading || s.import.file.pending_picks > 0 || !s.file_picker_available() {
                                0.45
                            } else {
                                1.0
                            },
                        ),
                    )
                    .key("pgn-drop-zone"),
            )
            .child(if !s.file_picker_available() {
                ui::label("Seletor de arquivos indisponível. Arraste um arquivo para a área acima ou cole o PGN.", 12.0, k.c.text_muted).wrap().w_full()
            } else { el() })
            .child(s.import.error.as_ref().map_or_else(el, |error| {
                ui::error_callout(error, k).w_full()
            }))
            .key("source-file"),
        ImportSource::ChessCom => {
            let mut results = col().gap(8.0);
            let speeds = ["Todos", "bullet", "blitz", "rapid", "daily"];
            let mut visible = 0;
            let query = s.import.chess.filter.text.trim().to_lowercase();
            let mut selected_visible = None;
            for (index, game) in s.import.chess.games.iter().enumerate() {
                if s.import.chess.speed != 0 && game.time_class.as_deref() != Some(speeds[s.import.chess.speed]) {
                    continue;
                }
                if !query.is_empty()
                    && !game.white.username.to_lowercase().contains(&query)
                    && !game.black.username.to_lowercase().contains(&query)
                {
                    continue;
                }
                visible += 1;
                if s.import.chess.selected == Some(index) {
                    selected_visible = Some(index);
                }
                let username = s.import.chess.username.text.trim();
                let side = if game.white.username.eq_ignore_ascii_case(username) {
                    Some(true)
                } else if game.black.username.eq_ignore_ascii_case(username) {
                    Some(false)
                } else {
                    None
                };
                let opponent = match side {
                    Some(true) => game.black.username.clone(),
                    Some(false) => game.white.username.clone(),
                    None => format!("{} × {}", game.white.username, game.black.username),
                };
                let outcome = match (side, game.result.as_str()) {
                    (Some(true), "1-0") | (Some(false), "0-1") => "Vitória",
                    (Some(false), "1-0") | (Some(true), "0-1") => "Derrota",
                    (Some(_), "1/2-1/2") => "Empate",
                    _ => &game.result,
                };
                let date = game
                    .pgn
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("[UTCDate \"")
                            .or_else(|| line.strip_prefix("[Date \""))
                    })
                    .and_then(|line| line.strip_suffix("\"]"))
                    .unwrap_or("Data desconhecida");
                let selected = s.import.chess.selected == Some(index);
                let title = if side.is_some() {
                    format!("vs {opponent}")
                } else {
                    opponent
                };
                let color = match side {
                    Some(true) => "Brancas · ",
                    Some(false) => "Pretas · ",
                    None => "",
                };
                let detail = format!(
                    "{color}{} · {date} · {outcome}",
                    game.time_class.as_deref().unwrap_or("Ritmo desconhecido"),
                );
                let accessible = format!(
                    "{} · {}{}",
                    title,
                    detail,
                    if selected { " · Selecionada" } else { "" }
                );
                let row_button = Button::new(accessible)
                    .variant(ButtonVariant::Outline)
                    .label_with(move |_font, ink| {
                        let mut line = row()
                            .w_full()
                            .center_y()
                            .gap(8.0)
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(4.0)
                                    .child(ui::label(title, 14.0, ink).wrap().w_full())
                                    .child(ui::label(detail, 12.0, ink).wrap().w_full()),
                            );
                        if selected {
                            line = line.child(icon(&super::icons::CHECK, 16.0).color(ink));
                        }
                        line
                    })
                    .on_press(move |s: &mut State| s.chess_select(index))
                    .build(k)
                    .role("radio")
                    .checked(selected)
                    .h(64.0)
                    .w_full()
                    .key(format!("chess-game-{}", s.import.chess.offset + index));
                let row_button = if selected {
                    row_button.border(2.0, k.c.border_focus)
                } else {
                    row_button
                };
                results = results.child(row_button);
            }
            let back = if s.import.chess.loading {
                Some(
                    ui::ghost_button(
                        "chess-cancel",
                        if s.import.chess.games.is_empty() {
                            "Cancelar busca"
                        } else {
                            "Cancelar carregamento"
                        },
                        ControlSize::Large,
                        k,
                    )
                    .on_press(State::cancel_chesscom),
                )
            } else if !s.preferences.chess_username.is_empty() {
                Some(
                    ui::ghost_button(
                        "chess-forget",
                        "Esquecer usuário salvo",
                        ControlSize::Large,
                        k,
                    )
                    .on_press(State::forget_chesscom),
                )
            } else {
                None
            };
            let mut search_block = col()
                .key("chess-search-block")
                .gap(8.0)
                .child(
                    ui::label(
                        "A busca exige internet; a análise da partida acontece neste computador.",
                        12.0,
                        k.c.text_muted,
                    )
                    .wrap()
                    .w_full(),
                )
                .child(
                    TextInput::new(&s.import.chess.username)
                        .label("Nome de usuário no Chess.com")
                        .placeholder("Seu nome de usuário")
                        .height(40.0)
                        .width(None)
                        .on_edit(|s: &mut State| &mut s.import.chess.username)
                        .on_change(|s: &mut State, _| s.chess_username_changed())
                        .build(k)
                        .key("chess-username"),
                )
                .child(ui::page_actions(
                    back,
                    ui::secondary_button(
                        "chess-search",
                        if s.import.chess.loading {
                            "Buscando…"
                        } else if s.import.chess.offset > 0 {
                            "Mais recentes"
                        } else {
                            "Buscar partidas"
                        },
                        k,
                    )
                    .disabled(s.import.chess.username.text.trim().is_empty() || s.import.chess.loading)
                    .opacity(
                        if s.import.chess.username.text.trim().is_empty() || s.import.chess.loading {
                            0.45
                        } else {
                            1.0
                        },
                    )
                    .on_press(State::search_chesscom),
                ));
            if let Some(error) = &s.import.error {
                search_block =
                    search_block.child(ui::error_callout(error, k).w_full().key("chess-error"));
            } else if let Some(warning) = &s.import.chess.warning {
                search_block =
                    search_block.child(ui::warning_callout(warning, k).w_full().key("chess-warning"));
            } else if s.import.chess.searched && s.import.chess.games.is_empty() && s.import.chess.cursor.is_some() && !s.import.chess.loading {
                search_block = search_block.child(
                    ui::label("Nenhuma partida disponível neste período. Busque nos meses anteriores.", 12.0, k.c.text_muted)
                        .wrap().w_full().key("chess-older-hint"),
                );
            } else if s.import.chess.searched
                && s.import.chess.games.is_empty()
                && s.import.chess.cursor.is_none()
                && !s.import.chess.loading
            {
                search_block = search_block.child(
                    ui::empty_state(
                        "Nenhuma partida encontrada",
                        s.import.chess.skipped.is_none().then_some("Confira o nome de usuário e tente de novo."),
                        None,
                        None,
                        k,
                    )
                    .key("chess-empty"),
                );
            }
            if !s.import.chess.loading && let Some(info) = &s.import.chess.skipped {
                search_block = search_block.child(
                    ui::label(info, 12.0, k.c.text_muted).wrap().w_full().key("chess-skipped"),
                );
            }
            let mut chess_content = col()
                .key("source-chesscom")
                .gap(16.0)
                .child(search_block);
            if !s.import.chess.games.is_empty() {
                let mut block = col()
                    .key("chess-results-block")
                    .gap(12.0)
                    .child(ui::rule(k))
                    .child(
                        col()
                            .key("chess-filters")
                            .gap(8.0)
                            .child(
                                SegmentedControl::new(
                                    &["Todos", "Bullet", "Blitz", "Rapid", "Diário"],
                                    Some(s.import.chess.speed),
                                )
                                .label("Filtrar por ritmo")
                                .width(None)
                                .on_pick(|s: &mut State, i, _| {
                                    s.import.chess.speed = i;
                                    let query = s.import.chess.filter.text.clone();
                                    s.chess_sync_selection(i, &query);
                                })
                                .build(k)
                                .key("chess-speed"),
                            )
                            .child(
                                TextInput::new(&s.import.chess.filter)
                                    .label("Filtrar partidas por jogador")
                                    .placeholder("Filtrar por jogador")
                                    .height(36.0)
                                    .width(None)
                                    .on_edit(|s: &mut State| &mut s.import.chess.filter)
                                    .on_change(|s: &mut State, _| {
                                        s.chess_sync_selection(
                                            s.import.chess.speed,
                                            &s.import.chess.filter.text.clone(),
                                        )
                                    })
                                    .build(k)
                                    .key("chess-filter"),
                            ),
                    )
                    .child(
                        ui::label(
                            format!(
                                "{}{} de {} partidas · {}{}",
                                if s.import.chess.offset > 0 {
                                    format!("Partidas {}–{} · ", s.import.chess.offset + 1, s.import.chess.offset + s.import.chess.games.len())
                                } else {
                                    String::new()
                                },
                                visible,
                                s.import.chess.games.len(),
                                if selected_visible.is_some() {
                                    "partida selecionada"
                                } else if visible > 0 {
                                    "escolha uma partida"
                                } else {
                                    "nenhuma partida visível"
                                },
                                if visible > if layout.height < 1000.0 { 3 } else { 4 } {
                                    " · role a lista para ver mais"
                                } else {
                                    ""
                                }
                            ),
                            12.0,
                            k.c.text_muted,
                        )
                        .key("chess-count")
                        .wrap()
                        .w_full(),
                    );
                if visible > 0 {
                    block = block.child(
                        col()
                            .key("chess-results-scroll")
                            .h(if layout.height < 1000.0 { 208.0 } else { 280.0 })
                            .w_full()
                            .scroll(ScrollSpec {
                                stick_bottom: false,
                            })
                            .child(results),
                    );
                } else {
                    block = block.child(
                        ui::label(
                            "Nenhuma partida corresponde aos filtros nos resultados carregados.",
                            12.0,
                            k.c.text_muted,
                        )
                        .key("chess-filter-empty")
                        .wrap()
                        .w_full(),
                    );
                }
                chess_content = chess_content.child(block);
            }
            if s.import.chess.cursor.is_some() {
                chess_content = chess_content.child(row().w_full().key("chess-next-row").child(
                    ui::secondary_button("chess-next", if s.import.chess.loading {
                        "Carregando…"
                    } else if s.import.error.is_some() || s.import.chess.warning.is_some() {
                        "Tentar novamente"
                    } else {
                        "Mais partidas"
                    }, k)
                        .disabled(s.import.chess.loading)
                        .opacity(if s.import.chess.loading { 0.45 } else { 1.0 })
                        .on_press(State::next_chesscom),
                ));
            }
            chess_content
        }
    };
    let content = col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(steps(false, k))
        .child(ui::page_header(
            "Importar partida",
            Some("Escolha uma fonte para começar sua revisão."),
            None,
            k,
        ))
        .child(ui::section(
            "Fonte da partida",
            col()
                .gap(20.0)
                .child(sources)
                .child(ui::rule(k))
                .child(source_content),
            k,
        ));
    let content = content.child(
        ui::label("Análise local com Stockfish.", 12.0, k.c.text_muted)
            .key("import-note")
            .wrap()
            .w_full(),
    );
    let content = match s.import.source {
        ImportSource::Paste => content.child(
            ui::page_actions(
                None,
                ui::primary_button("continue", "Continuar", k)
                    .disabled(s.import.pgn.text.trim().is_empty() || paste_invalid)
                    .opacity(if s.import.pgn.text.trim().is_empty() || paste_invalid {
                        0.45
                    } else {
                        1.0
                    })
                    .on_press(State::prepare),
            )
            .key("import-actions"),
        ),
        ImportSource::ChessCom => match chess_selected_visible {
            Some(index) => content.child(
                ui::page_actions(
                    None,
                    ui::primary_button("chess-continue", "Continuar", k)
                        .on_press(move |s: &mut State| s.select_chesscom(index)),
                )
                .key("import-actions"),
            ),
            None => content,
        },
        ImportSource::File => content,
    };
    let preview = board_size.map(|size| (size, import_preview(s, chess_selected_visible, size, k)));
    position_preview::page("import-page", content, 800.0, preview, layout)
}

pub fn configure(s: &State, k: &Kit, layout: Layout) -> El {
    let selection = match s.profile() {
        Profile::Fast => 0,
        Profile::Deep => 1,
        Profile::Manual => 2,
    };
    let profiles = SegmentedControl::new(&["Rápido", "Profundo", "Manual"], Some(selection))
        .width(None)
        .label("Perfil de análise")
        .on_pick(|s: &mut State, index, _| {
            s.set_profile(match index {
                0 => Profile::Fast,
                1 => Profile::Deep,
                _ => Profile::Manual,
            })
        })
        .build(k)
        .key("profile");
    let description = match s.profile() {
        Profile::Fast => "Análise automática mais rápida, com menos tempo dedicado às posições.",
        Profile::Deep => {
            "Análise automática mais detalhada, que dedica mais tempo às posições críticas."
        }
        Profile::Manual => "Escolha o limite por posição e o número de linhas candidatas.",
    };
    let mut settings = col()
        .gap(20.0)
        .child(profiles)
        .child(ui::label(
            match s.profile() {
                Profile::Fast => "Uma visão geral, mais rápida",
                Profile::Deep => "Mais atenção aos momentos críticos",
                Profile::Manual => "Ajustes para sua análise",
            },
            16.0,
            k.c.text_base,
        ))
        .child(ui::label(description, 13.0, k.c.text_muted).wrap().w_full());
    if s.profile() == Profile::Manual {
        settings = settings.child(ui::rule(k)).child(
            SegmentedControl::new(
                &["Profundidade", "Tempo"],
                Some(usize::from(s.manual_time())),
            )
            .width(None)
            .label("Limite por posição")
            .on_pick(|s: &mut State, index, _| s.set_manual_time(index == 1))
            .build(k)
            .key("manual-limit"),
        );
        if s.manual_time() {
            settings = settings.child(ui::setting(
                "Tempo por posição",
                &format!("{} segundos", s.preferences.search_seconds),
                ui::integer_slider::<State>(
                    "manual-time",
                    "Tempo por posição",
                    s.preferences.search_seconds,
                    (1, 30, "segundos"),
                    |s| (s.preferences.search_seconds as f32 - 1.0) / 29.0,
                    |s, v| s.preferences.search_seconds = (1.0 + v * 29.0).round() as usize,
                    k,
                ),
                k,
            ));
        } else {
            settings = settings.child(ui::setting(
                "Profundidade",
                &format!("{} níveis", s.depth()),
                ui::integer_slider::<State>(
                    "depth",
                    "Profundidade",
                    s.depth(),
                    (12, 30, "níveis"),
                    |s| (s.depth() as f32 - 12.0) / 18.0,
                    |s, v| s.set_depth((12.0 + v * 18.0).round() as usize),
                    k,
                ),
                k,
            ));
        }
        settings = settings.child(ui::setting(
            "Linhas candidatas",
            &s.preferences.lines.to_string(),
            ui::integer_slider::<State>(
                "manual-lines",
                "Linhas candidatas",
                s.preferences.lines,
                (1, 5, "linhas"),
                |s| (s.preferences.lines as f32 - 1.0) / 4.0,
                |s, v| s.preferences.lines = (1.0 + v * 4.0).round() as usize,
                k,
            ),
            k,
        ));
    }
    let preview = position_preview::board_size(layout).map(|size| {
        let game = s.game();
        let caption = format!(
            "Posição final · {} · {} meios-lances",
            game.event,
            game.moves.len()
        );
        (size, position_preview::game(game, false, size, &caption, k))
    });
    position_preview::page(
        "configure-page",
        col()
            .gap(ui::PAGE_GAP)
            .child(steps(true, k))
            .child(ui::page_header(
                "Prepare sua revisão",
                Some("Escolha como quer explorar esta partida."),
                None,
                k,
            ))
            // Beside the board, the player rows already name the game.
            .children(preview.is_none().then(|| {
                ui::group(
                    col()
                        .gap(10.0)
                        .child(
                            ui::label(
                                format!("{} × {}", s.game().white, s.game().black),
                                18.0,
                                k.c.text_base,
                            )
                            .wrap()
                            .w_full(),
                        )
                        .child(
                            ui::label(
                                format!(
                                    "{}  ·  {} meios-lances",
                                    s.game().event,
                                    s.game().moves.len()
                                ),
                                12.0,
                                k.c.text_muted,
                            )
                            .wrap()
                            .w_full(),
                        ),
                    k,
                )
                .key("configure-game")
            }))
            .child(ui::section("Perfil de análise", settings, k))
            .child(ui::page_actions(
                Some(
                    ui::button_icon("import-back", "Voltar", &super::icons::LEFT, k)
                        .on_press(|s: &mut State| s.navigate(Page::Home)),
                ),
                ui::primary_button("start-review", "Iniciar análise", k)
                    .on_press(|s: &mut State| s.start_review()),
            )),
        800.0,
        preview,
        layout,
    )
}
