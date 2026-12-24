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

/// What a game is, in a line: its event and length.
pub(super) fn summary(game: &Game) -> String {
    let moves = game.moves.len().div_ceil(2);
    let noun = if moves == 1 { "lance" } else { "lances" };
    if game.event.is_empty() {
        format!("{moves} {noun}")
    } else {
        format!("{} · {moves} {noun}", game.event)
    }
}

pub(super) fn field(s: &State, place: Place, k: &Kit, layers: &mut Vec<El>) -> El {
    let input = s.import.study();
    let multiline = s.import.pgn.text.contains('\n');
    let (rows, max_rows) = if place == Place::Review {
        (3, 8)
    } else {
        (2, 5)
    };
    let error = s.import.error.as_ref().filter(|_| !s.import.shows_chess());
    let mut editor_kit = ui::field_kit(k);
    if multiline {
        editor_kit.ty.ui = k.ty.mono;
    }
    let editor = TextArea::new(&s.import.pgn)
        .label("PGN ou usuário do Chess.com")
        .placeholder("Cole um PGN ou digite um usuário do Chess.com")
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
    let mut content = col().w_full().gap(10.0).child(editor);
    if let Some(error) = error {
        content = content.child(ui::error_callout(error, k).key("import-error").w_full());
    }
    content = content
        .children(notice(s, &input, k).map(|notice| notice.key("study-notice")))
        .child(actions(s, &input, place, k, layers).key("study-actions"))
        .children(manual_limits(s, k));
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
fn notice(s: &State, input: &StudyInput, k: &Kit) -> Option<El> {
    let line = || row().w_full().min_h(28.0).center_y().gap(8.0);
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
                .child(
                    ui::ghost_button("study-clear", "Trocar partida", ControlSize::Large, k)
                        .on_press(|s: &mut State, tx: &mut rune::Tx| {
                            s.clear_study();
                            tx.focus("pgn-editor/scroll/input", true);
                        }),
                ),
        ),
        StudyInput::Username(_) if !s.import.shows_chess() => Some(line().child(ui::label(
            "Buscar no Chess.com. Exige internet.",
            13.0,
            k.c.text_muted,
        ))),
        StudyInput::Empty if !s.preferences.chess_username.is_empty() => {
            let name = s.preferences.chess_username.clone();
            Some(
                line()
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
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(file)
        .child(profile(s, k, layers))
        .child(rune::el().key("study-space").grow(1.0))
        .children(confirm)
}

/// The menu of analysis profiles.
pub(super) fn profile(s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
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
        settings
    })
}
