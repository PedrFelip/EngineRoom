//! The study field: one place for a PGN, a file or a Chess.com username.
use super::ui;
use crate::{
    features::study::StudyInput,
    game::Game,
    state::{Profile, State},
};
use rune::{El, col, icon, row};
use rune_kit::{
    ControlSize, IconButton, IconButtonVariant, Kit, SegmentedControl, Select, TextArea,
};

const PROFILES: [(Profile, &str, &str); 3] = [
    (Profile::Fast, "Rápida", "Menos tempo em cada posição"),
    (
        Profile::Deep,
        "Profunda",
        "Mais tempo nas posições críticas",
    ),
    (Profile::Manual, "Manual", "Você escolhe os limites"),
];

/// Where the field stands, which decides what else confirms it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The start page below a session: the field confirms itself, quietly.
    Start,
    /// The start page with nothing to resume: the field is the main action.
    StartEmpty,
    /// The review page, whose analysis button is beside the board.
    Review,
}

/// The length of a game, in moves of both sides.
pub(super) fn length(game: &Game) -> String {
    let moves = game.moves.len().div_ceil(2);
    format!("{moves} {}", if moves == 1 { "lance" } else { "lances" })
}

/// What a game is, in a line: its event and length.
pub(super) fn summary(game: &Game) -> String {
    if game.event.is_empty() {
        length(game)
    } else {
        format!("{} · {}", game.event, length(game))
    }
}

pub(super) fn field(s: &State, place: Place, width: f32, k: &Kit, layers: &mut Vec<El>) -> El {
    let input = s.import.study();
    let multiline = s.import.pgn.text.contains('\n');
    // One line with its buttons at the end, until it holds more than a name.
    let one_line = match place {
        Place::Start => 760.0,
        // Without the profile menu and the analysis button.
        Place::Review => 420.0,
        Place::StartEmpty => f32::INFINITY,
    };
    let line = width >= one_line && matches!(*input, StudyInput::Empty | StudyInput::Username(_));
    let (rows, max_rows) = match place {
        Place::StartEmpty => (3, 8),
        _ if line => (1, 5),
        _ => (2, 6),
    };
    let error = s.import.error.as_ref();
    let mut editor_kit = ui::field_kit(k);
    if multiline {
        editor_kit.ty.ui = k.ty.mono;
    }
    let editor = TextArea::new(&s.import.pgn)
        .label("PGN ou usuário do Chess.com")
        .placeholder(if place == Place::Review {
            "PGN ou usuário do Chess.com"
        } else {
            "Cole um PGN ou digite um usuário do Chess.com"
        })
        .auto_grow(rows, max_rows)
        .width(None)
        .plain()
        .invalid(error.is_some())
        // Return confirms one line; a longer PGN needs Ctrl+Return.
        .return_inserts_newline(multiline)
        .on_submit(|s: &mut State, _| s.confirm_study())
        .on_edit(|s: &mut State| &mut s.import.pgn)
        .on_change(|s: &mut State, _| s.study_edited())
        .build(&editor_kit)
        .key("pgn-editor");
    // The same elements either way, so the editor keeps its focus.
    let editor = col().key("study-editor").child(editor);
    let mut content = row().w_full().flex_wrap().center_y().gap(10.0);
    content = content.child(if line {
        editor.grow(1.0).w(0.0)
    } else {
        editor.w_full()
    });
    let controls = actions(s, &input, place, k, layers).key("study-actions");
    let controls = if line { controls } else { controls.w_full() };
    if let Some(error) = error {
        content = content.child(ui::error_callout(error, k).key("import-error").w_full());
    }
    let notice = notice(s, &input, place, k).map(|notice| notice.key("study-notice"));
    content = if line {
        content.child(controls).children(notice)
    } else {
        content.children(notice).child(controls)
    }
    .children(
        (place != Place::Review)
            .then(|| manual_limits(s, k))
            .flatten(),
    );
    ui::group(content, k)
        .padding(12.0)
        .border(
            1.0,
            if s.import.file.drag_over {
                k.c.text_base
            } else {
                k.c.border_muted
            },
        )
        .focus_ring_for("pgn-editor/scroll/input", 1.0, 0.0, k.c.text_base)
        .key("pgn-drop-zone")
        .on_drop_hover(|s: &mut State, over, _| s.import.file.drag_over = over)
        .on_drop_files(|s: &mut State, files, _| {
            s.import.file.drag_over = false;
            s.drop_pgn_files(files);
        })
}

/// What the field understood, or whom it searched last time.
fn notice(s: &State, input: &StudyInput, place: Place, k: &Kit) -> Option<El> {
    // Lines up with the text of the editor above.
    let line = || row().w_full().min_h(28.0).px(8.0).center_y().gap(8.0);
    match input {
        StudyInput::Game(game) => Some(
            line()
                .child(icon(&super::icons::CHECK, ui::icon_size::ACTION).color(k.c.success.fg))
                .child(
                    col()
                        .grow(1.0)
                        .w(0.0)
                        .child(
                            ui::label(
                                format!("{} × {}", game.white, game.black),
                                14.0,
                                k.c.text_base,
                            )
                            .truncate(),
                        )
                        .child(ui::label(summary(game), 12.0, k.c.text_muted).truncate()),
                )
                .children(s.import.chess.selected.map(|_| {
                    ui::ghost_button("study-use", "Usar esta", ControlSize::Large, k)
                        .on_press(State::study_edited)
                }))
                .child(
                    ui::ghost_button("study-clear", "Trocar partida", ControlSize::Large, k)
                        .on_press(|s: &mut State, tx: &mut rune::Tx| {
                            s.clear_study();
                            tx.focus("pgn-editor/scroll/input", true);
                        }),
                ),
        ),
        StudyInput::Username(_) if !s.import.chess.loading => Some(line().child(ui::label(
            "Buscar no Chess.com. Exige internet.",
            13.0,
            k.c.text_muted,
        ))),
        StudyInput::Empty if place != Place::Review && !s.preferences.chess_username.is_empty() => {
            let name = s.preferences.chess_username.clone();
            Some(
                line()
                    .px(0.0)
                    .gap(2.0)
                    .child(
                        ui::ghost_button(
                            "study-suggestion",
                            &format!("Buscar partidas de {name}"),
                            ControlSize::Large,
                            k,
                        )
                        .help("Busca no Chess.com. Exige internet.")
                        .on_press(move |s: &mut State| s.search_username(&name)),
                    )
                    .child(
                        ui::icon_feedback(
                            IconButton::new(&super::icons::CLOSE)
                                .variant(IconButtonVariant::GhostMuted)
                                .control_size(ControlSize::Small)
                                .label("Esquecer usuário")
                                .help("Esquecer usuário")
                                .build(k),
                            k,
                        )
                        .key("chess-forget")
                        .on_press(State::forget_chesscom),
                    ),
            )
        }
        _ => None,
    }
}

fn actions(s: &State, input: &StudyInput, place: Place, k: &Kit, layers: &mut Vec<El>) -> El {
    let blocked = s.import.file.busy() || !s.file_picker_available();
    let file = ui::ghost_button(
        "choose-file",
        if s.import.file.pending_picks > 0 {
            "Escolhendo arquivo…"
        } else if s.import.file.loading {
            "Lendo arquivo…"
        } else {
            "Abrir arquivo"
        },
        ControlSize::ExtraLarge,
        k,
    )
    .help(if s.file_picker_available() {
        "Abrir um arquivo .pgn ou .txt. Você também pode soltá-lo aqui."
    } else {
        "Seletor de arquivos indisponível. Solte o arquivo aqui ou cole o PGN."
    })
    .disabled(blocked)
    .opacity(if blocked { 0.45 } else { 1.0 })
    .on_press(State::pick_pgn_file);
    let searching = s.import.chess.loading;
    let title = match input {
        StudyInput::Username(_) if searching => Some("Buscando…"),
        StudyInput::Username(_) => Some("Buscar partidas"),
        // The review page starts the analysis beside the board.
        _ if place == Place::Review => None,
        _ => Some("Analisar partida"),
    };
    let confirm = title.map(|title| {
        let blocked = searching || matches!(input, StudyInput::Empty);
        let button = if place == Place::StartEmpty {
            ui::primary_button("study-confirm", title, k)
        } else {
            ui::secondary_button("study-confirm", title, k)
        };
        button
            .disabled(blocked)
            .opacity(if blocked { 0.45 } else { 1.0 })
            .on_press(State::confirm_study)
    });
    row()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(file)
        // The review page has the profiles beside the board.
        .children((place != Place::Review).then(|| profile(s, k, layers)))
        .child(rune::el().key("study-space").grow(1.0))
        .children(confirm)
}

/// The analysis profiles side by side, each saying what it is good for.
pub(super) fn profiles(s: &State, k: &Kit) -> El {
    const HINTS: [&str; 3] = ["Visão geral", "Mais precisão", "Você define"];
    let options = PROFILES.iter().zip(HINTS).zip(["fast", "deep", "manual"]);
    row()
        .key("profiles")
        .w_full()
        .gap(8.0)
        .role("radiogroup")
        .label("Perfil de análise")
        .children(options.map(|(((profile, name, detail), hint), key)| {
            let (profile, chosen) = (*profile, s.profile() == *profile);
            let tile = col()
                .key(format!("profile-{key}"))
                .grow(1.0)
                .w(0.0)
                .px(12.0)
                .py(10.0)
                .gap(2.0)
                .radius(ui::RADIUS_CONTROL)
                .border(
                    1.0,
                    if chosen {
                        k.c.text_accent
                    } else {
                        k.c.border_muted
                    },
                )
                .child(ui::label(*name, 14.0, k.c.text_base).truncate())
                .child(ui::label(hint, 12.0, k.c.text_muted).truncate())
                .focusable(true)
                .press_on_return()
                .role("radio")
                .checked(chosen)
                .label(format!("{name}: {detail}"))
                .help(*detail)
                .hover_fill(k.c.layer_01)
                .on_press(move |s: &mut State| s.set_profile(profile));
            if chosen {
                tile.fill(ui::selected(k))
            } else {
                tile
            }
        }))
}

/// The menu of analysis profiles.
fn profile(s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let current = PROFILES
        .iter()
        .find(|(profile, ..)| *profile == s.profile())
        .map_or("", |(_, name, _)| *name);
    Select::new("profile", &PROFILES.map(|(_, name, _)| name))
        .details(&PROFILES.map(|(_, _, detail)| Some(detail)))
        .label("Perfil de análise")
        .width(168.0)
        .menu_min_width(260.0)
        .current(Some(current))
        .current_label(Some(format!("Análise {}", current.to_lowercase())))
        .open(s.import.profile_open)
        .on_toggle(|s: &mut State| s.import.profile_open = !s.import.profile_open)
        .on_close(|s: &mut State| s.import.profile_open = false)
        .on_choose(|s: &mut State, name, _| {
            s.import.profile_open = false;
            if let Some((profile, ..)) = PROFILES.iter().find(|(_, shown, _)| *shown == name) {
                s.set_profile(*profile);
            }
        })
        .build(k, layers)
}

/// The limits of the manual profile, only while it is chosen.
pub(super) fn manual_limits(s: &State, k: &Kit) -> Option<El> {
    (s.profile() == Profile::Manual).then(|| {
        let mut settings = col().key("manual-limits").w_full().gap(16.0).pt(6.0);
        settings = settings.child(
            SegmentedControl::new(
                &["Profundidade", "Tempo"],
                Some(usize::from(s.manual_time())),
            )
            .width(None)
            .label("Limite por posição")
            .on_pick(|s: &mut State, index, _| s.set_manual_time(index == 1))
            .build(&ui::segmented_kit(k))
            .key("manual-limit"),
        );
        if s.manual_time() {
            settings = settings.child(ui::setting(
                "Tempo por posição",
                format!("{} segundos", s.preferences.search_seconds),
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
                format!("{} níveis", s.depth()),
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
            s.preferences.lines.to_string(),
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
        settings
    })
}
