//! Preferences and engine settings, each shown on what it changes.
use super::super::{board, icons, review_feedback, ui};
use crate::{
    audio::Sound,
    engine_probe::Status,
    review_data::{self, Classification},
    state::{Appearance, State},
    theme,
};
use rune::{Anim, Color, Curve, Easing, El, Transition, col, el, icon, oklch, row};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Kit, Select,
    headless::{Segmented, SegmentedItem},
};

/// Width of every slider, so that their tracks and values line up in a group.
const SLIDER: f32 = 140.0;
/// Room for the widest value beside a slider, `1024 MB`.
const VALUE: f32 = 54.0;

/// A slider with what it is set to beside it, where the eyes are while it moves.
/// The value keeps its room, so the track never shifts under the pointer.
fn valued(slider: El, value: String, k: &Kit) -> El {
    row().gap(8.0).center_y().child(slider).child(
        row()
            .w(VALUE)
            .justify_end()
            .child(ui::mono(value, 12.0, k.c.text_base).a11y_hidden()),
    )
}

/// Something of a preview that a preference shows or hides: it only fades.
fn shown(part: El) -> El {
    part.transition(Transition::opacity())
        .transition_motion(Curve::tween(0.16, Easing::ENTER), Anim::INSTANT)
}

pub(super) fn preferences(s: &State, k: &Kit) -> El {
    let audible = s.preferences.sound && s.preferences.volume > 0.0;
    let sound = row()
        .gap(12.0)
        .center_y()
        .child(
            ui::action(
                "sound-preview",
                Button::new("Ouvir")
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Regular)
                    .icon(&icons::PLAY)
                    .disabled(!audible),
                k,
            )
            .on_press(|s: &mut State| s.audio.play(Sound::Move, s.preferences.volume)),
        )
        .child(ui::switch::<State>(
            "sound",
            "Som ao avançar lance",
            s.preferences.sound,
            |s| s.preferences.sound = !s.preferences.sound,
            k,
        ));
    let volume = ui::sized_slider::<State>(
        "volume",
        "Volume do som",
        s.preferences.volume,
        |s| s.preferences.volume,
        |s, v| {
            if s.preferences.sound {
                s.preferences.volume = v;
            }
        },
        SLIDER,
        k,
    );
    let volume = valued(
        volume.disabled(!s.preferences.sound),
        format!("{:.0}%", s.preferences.volume * 100.0),
        k,
    );
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(ui::section("Aparência", themes(s, k), k))
        .child(ui::section(
            "Som",
            ui::setting_list(
                [
                    ui::setting(
                        "Som ao avançar lance",
                        "Toca ao avançar pela partida.",
                        sound,
                        k,
                    ),
                    ui::setting(
                        "Volume",
                        "Intensidade dos sons.",
                        if s.preferences.sound {
                            volume
                        } else {
                            volume.opacity(0.4)
                        },
                        k,
                    ),
                ],
                k,
            ),
            k,
        ))
        .child(ui::section(
            "Movimento",
            ui::setting(
                "Reduzir animações",
                "Troca deslocamentos por transições discretas.",
                ui::switch::<State>(
                    "reduce-motion",
                    "Reduzir animações",
                    s.preferences.reduced_motion,
                    |s| s.preferences.reduced_motion = !s.preferences.reduced_motion,
                    k,
                ),
                k,
            ),
            k,
        ))
}

/// The themes, each drawn in its own colours: one press or arrow key applies it.
fn themes(s: &State, k: &Kit) -> El {
    let choices = [(Appearance::Dark, "Escuro"), (Appearance::Light, "Claro")];
    let items = choices
        .into_iter()
        .enumerate()
        .map(|(i, (appearance, name))| {
            let on = s.preferences.appearance == appearance;
            let key = format!("segment{i}");
            let mark = el().size(16.0, 16.0).radius(8.0).center().a11y_hidden();
            let mark = if on {
                mark.fill(k.c.bg_accent)
                    .child(icon(&icons::CHECK, 12.0).color(k.c.submit_fg))
            } else {
                mark.border(1.0, k.c.border_strong)
            };
            let tile = col()
                .key(key.clone())
                .grow(1.0)
                .w(0.0)
                .padding(6.0)
                .gap(8.0)
                .radius(ui::RADIUS_CONTROL)
                .child(miniature(appearance).a11y_hidden())
                .child(
                    row().px(4.0).pb(2.0).gap(8.0).center_y().child(mark).child(
                        rune::text(name)
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base)
                            .a11y_hidden(),
                    ),
                );
            let tile = if on {
                tile.fill(ui::selected(k))
            } else {
                k.interactive(tile)
            };
            SegmentedItem::new(key, name)
                .visual(k.focus_ring(tile, 2.0, 0.0))
                .on_select(move |s: &mut State| s.set_appearance(appearance))
        });
    Segmented::new("appearance")
        .label("Tema da interface")
        .selected_opt(
            choices
                .iter()
                .position(|(appearance, _)| *appearance == s.preferences.appearance),
        )
        .container(row().w_full().gap(8.0))
        .items(items)
        .build()
}

/// The app at a glance in `appearance`: its sidebar, a board and a card.
fn miniature(appearance: Appearance) -> El {
    const BOARD: f32 = 72.0;
    let k = theme::kit(appearance);
    let line = |width: f32, color: Color| el().size(width, 4.0).radius(2.0).fill(color);
    let sidebar = col()
        .w(34.0)
        .h_full()
        .px(7.0)
        .py(10.0)
        .gap(7.0)
        .fill(k.c.bg_deep)
        .child(line(20.0, k.c.bg_accent))
        .child(line(16.0, k.c.layer_04))
        .child(line(20.0, k.c.layer_04))
        .child(line(13.0, k.c.layer_04));
    let card = col()
        .grow(1.0)
        .w(0.0)
        .h(BOARD)
        .padding(8.0)
        .gap(7.0)
        .radius(ui::RADIUS_DETAIL)
        .fill(k.c.bg_base)
        .child(line(24.0, k.c.text_base))
        .child(line(18.0, k.c.text_muted))
        .child(line(22.0, k.c.text_muted))
        .child(line(14.0, k.c.bg_accent));
    row()
        .w_full()
        .h(BOARD + 20.0)
        .radius(ui::RADIUS_DETAIL + 2.0)
        .clip_rounded(ui::RADIUS_DETAIL + 2.0)
        .fill(k.c.page)
        .border(1.0, k.c.border_base)
        .child(sidebar)
        .child(
            row()
                .grow(1.0)
                .w(0.0)
                .padding(10.0)
                .gap(8.0)
                .child(board::read_only(
                    match appearance {
                        Appearance::Dark => "theme-dark",
                        Appearance::Light => "theme-light",
                    },
                    example_pieces(),
                    None,
                    false,
                    BOARD,
                    "Tabuleiro de exemplo".into(),
                ))
                .child(card),
        )
        .inert()
}

pub(super) fn analysis(s: &State, k: &Kit, layers: &mut Vec<El>) -> El {
    let line = s.preferences.lines.to_string();
    let lines = Select::new("lines", &["1", "2", "3", "4", "5"])
        .label("Linhas candidatas")
        .width(72.0)
        .current(Some(&line))
        .open(s.review.select_open)
        .on_toggle(|s: &mut State| s.review.select_open = !s.review.select_open)
        .on_close(|s: &mut State| s.review.select_open = false)
        .on_choose(|s: &mut State, v, _| {
            s.preferences.lines = v.parse().unwrap_or(1);
            s.review.select_open = false;
        })
        .build(k, layers)
        .radius(ui::RADIUS_CONTROL)
        .fill(k.c.bg_button_neutral);
    let review = [
        example(s, k),
        ui::setting(
            "Motor ao vivo",
            "Analisa a posição selecionada durante a navegação.",
            ui::switch::<State>(
                "live-engine",
                "Motor ao vivo",
                s.preferences.live_engine,
                State::toggle_live_engine,
                k,
            ),
            k,
        ),
        ui::setting(
            "Linhas candidatas",
            "Alternativas exibidas pelo motor.",
            lines,
            k,
        ),
        ui::setting(
            "Feedback dos lances",
            "Classifica cada lance ao avançar pela partida.",
            ui::switch::<State>(
                "feedback",
                "Feedback dos lances",
                s.preferences.feedback,
                |s| s.preferences.feedback = !s.preferences.feedback,
                k,
            ),
            k,
        ),
    ];
    col()
        .w_full()
        .gap(ui::PAGE_GAP)
        .child(ui::section(
            "Durante a revisão",
            ui::setting_list(review, k),
            k,
        ))
        .child(ui::section(
            "Stockfish",
            ui::setting_list([resources(s, k), threads(s, k), hash(s, k), probe(s, k)], k),
            k,
        ))
        .child(
            ui::label(
                "As preferências são salvas neste computador.",
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full()
            .px(4.0),
        )
}

/// Who sizes the engine. A session that detected the computer ignores the two
/// sliders below while this is on.
fn resources(s: &State, k: &Kit) -> El {
    let auto = s.preferences.threads_auto;
    ui::setting(
        "Ajuste automático",
        if auto {
            "Escolhe threads e memória pelo seu computador."
        } else {
            "Desligado: valem os valores definidos abaixo."
        },
        ui::switch::<State>(
            "engine-auto",
            "Ajuste automático de threads e memória",
            auto,
            |s| s.preferences.threads_auto = !s.preferences.threads_auto,
            k,
        ),
        k,
    )
}

/// An engine slider and its value, out of use while the engine is sized
/// automatically.
fn manual(slider: El, value: String, s: &State, k: &Kit) -> El {
    if s.preferences.threads_auto {
        let slider = slider.a11y_value("Automático").disabled(true);
        valued(slider, "Auto".into(), k).opacity(0.4)
    } else {
        valued(slider, value, k)
    }
}

fn threads(s: &State, k: &Kit) -> El {
    const MAX: usize = 8;
    const SPAN: f32 = (MAX - 1) as f32;
    let value = |s: &State| (s.preferences.threads as f32 - 1.0) / SPAN;
    let slider = stepped(
        "threads",
        "Threads do motor",
        value(s),
        value,
        |s, v| {
            if !s.preferences.threads_auto {
                s.preferences.threads = (1.0 + v * SPAN).round() as usize;
            }
        },
        SPAN,
        k,
    )
    .range_value(s.preferences.threads as f64, 1.0, MAX as f64)
    .range_step(1.0)
    .a11y_value(format!("{} threads", s.preferences.threads));
    ui::setting(
        "Threads",
        "Núcleos da análise ao vivo.",
        manual(slider, s.preferences.threads.to_string(), s, k),
        k,
    )
}

fn hash(s: &State, k: &Kit) -> El {
    /// Megabytes of one step, and how many steps follow the first.
    const STEP: usize = 64;
    const SPAN: f32 = 15.0;
    let value = |s: &State| (s.preferences.hash_mb as f32 / STEP as f32 - 1.0) / SPAN;
    let slider = stepped(
        "hash",
        "Memória Hash",
        value(s),
        value,
        |s, v| {
            if !s.preferences.threads_auto {
                s.preferences.hash_mb = STEP + (v * SPAN).round() as usize * STEP;
            }
        },
        SPAN,
        k,
    )
    .range_value(s.preferences.hash_mb as f64, STEP as f64, 1024.0)
    .range_step(STEP as f64)
    .a11y_value(format!("{} MB", s.preferences.hash_mb));
    ui::setting(
        "Memória Hash",
        "Guarda posições já calculadas.",
        manual(slider, format!("{} MB", s.preferences.hash_mb), s, k),
        k,
    )
}

/// A slider over `span` equal steps, where one arrow press is always one step.
fn stepped(
    key: &str,
    title: &str,
    value: f32,
    access: fn(&State) -> f32,
    change: fn(&mut State, f32),
    span: f32,
    k: &Kit,
) -> El {
    ui::sized_slider::<State>(key, title, value.clamp(0.0, 1.0), access, change, SLIDER, k)
        .on_step(move |s: &mut State, steps, _| {
            change(s, (access(s) + steps as f32 / span).clamp(0.0, 1.0));
        })
        .on_step_limit(move |s: &mut State, max, _| change(s, if max { 1.0 } else { 0.0 }))
}

/// Whether the engine answers, in the place of the row's description.
fn probe(s: &State, k: &Kit) -> El {
    let running = matches!(s.engine_probe, Status::Running);
    let button = ui::action(
        "test-engine",
        Button::new(if running {
            "Testando…"
        } else {
            "Testar Stockfish"
        })
        .control_size(ControlSize::Large)
        .disabled(running || s.bridge.is_none()),
        k,
    )
    // Naming the running test must not move the button's edge.
    .min_w(140.0)
    .on_press(|s: &mut State| s.start_engine_probe());
    let line = ui::setting(
        "Diagnóstico",
        if running {
            "Aguardando a resposta do motor…"
        } else {
            "Confirma se o motor pode analisar partidas."
        },
        button,
        k,
    );
    let result = match &s.engine_probe {
        Status::Success(name) => Some(ui::success_callout(
            name.as_deref().unwrap_or("Stockfish respondeu"),
            k,
        )),
        Status::Error(error) => Some(ui::error_callout(error, k)),
        Status::Idle | Status::Running => None,
    };
    col()
        .w_full()
        .gap(10.0)
        .child(line)
        .children(result.map(|result| shown(result.w_full().key("probe-result"))))
}

/// A candidate of the example, as Stockfish ranks it at depth 18.
struct Line {
    squares: (usize, usize),
    cp: i32,
    san: &'static str,
    follow: &'static str,
}

/// 1.e4 e5 2.Nf3 f6, a blunder with a clear reply and four calmer ones.
const LINES: [Line; 5] = [
    Line {
        squares: (45, 28),
        cp: 197,
        san: "Nxe5",
        follow: "Qe7 Nf3 d5",
    },
    Line {
        squares: (61, 34),
        cp: 196,
        san: "Bc4",
        follow: "Nc6 d4 d6",
    },
    Line {
        squares: (51, 35),
        cp: 172,
        san: "d4",
        follow: "d5 exd5 e4",
    },
    Line {
        squares: (61, 52),
        cp: 129,
        san: "Be2",
        follow: "Nc6 d4 exd4",
    },
    Line {
        squares: (48, 32),
        cp: 118,
        san: "a4",
        follow: "d5 exd5 c6",
    },
];
/// Squares of 2…f6.
const PLAYED: (usize, usize) = (13, 21);

fn example_pieces() -> [char; 64] {
    let mut pieces = ['.'; 64];
    for (square, piece) in pieces
        .iter_mut()
        .zip("rnbqkbnrpppp..pp.....p......p.......P........N..PPPP.PPPRNBQKB.R".chars())
    {
        *square = piece;
    }
    pieces
}

/// The review of one position under the current preferences: the engine adds
/// its lines and arrows, the feedback its badge and verdict.
fn example(s: &State, k: &Kit) -> El {
    const BOARD: f32 = 168.0;
    const SQUARE: f32 = BOARD / 8.0;
    const BADGE: f32 = 22.0;
    let (live, feedback) = (s.preferences.live_engine, s.preferences.feedback);
    let count = s.preferences.lines.clamp(1, LINES.len());
    let blunder = Classification::Blunder;

    let mut position = el().size(BOARD, BOARD).child(board::read_only(
        "settings-example",
        example_pieces(),
        Some(PLAYED),
        false,
        BOARD,
        "Tabuleiro de exemplo".into(),
    ));
    let mut candidates = col().w_full().gap(2.0);
    if live {
        for (i, line) in LINES.iter().enumerate().take(count).rev() {
            position = position.child(shown(arrow(i, line.squares, BOARD)));
        }
        for (i, line) in LINES.iter().enumerate().take(count) {
            candidates = candidates.child(shown(candidate(line, k).key(format!("example-{i}"))));
        }
    } else {
        candidates = candidates.child(shown(
            ui::label(
                "Sem linhas: o motor ao vivo está desligado.",
                12.0,
                k.c.text_muted,
            )
            .wrap()
            .w_full()
            .key("example-off"),
        ));
    }
    if feedback {
        let (file, rank) = ((PLAYED.1 % 8) as f32, (PLAYED.1 / 8) as f32);
        // On the square the pawn left, so that it hides no piece.
        position = position.child(shown(
            review_feedback::badge(blunder)
                .key("example-badge")
                .absolute(
                    (file + 0.5) * SQUARE - BADGE / 2.0,
                    (rank - 0.5) * SQUARE - BADGE / 2.0,
                ),
        ));
    }
    let verdict = row()
        .h(20.0)
        .gap(6.0)
        .center_y()
        .child(
            rune::text("2… f6")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .children(feedback.then(|| {
            shown(
                rune::text("é um blunder")
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .key("example-verdict"),
            )
        }));
    let described = format!(
        "Exemplo da revisão: {}, {}",
        match (live, count) {
            (false, _) => "sem linhas candidatas".into(),
            (true, 1) => "1 linha candidata".into(),
            (true, count) => format!("{count} linhas candidatas"),
        },
        if feedback {
            "com a classificação do lance"
        } else {
            "sem a classificação do lance"
        }
    );
    // The board sets the height: lines come and go without moving the settings.
    row()
        .key("analysis-example")
        .role("img")
        .label(described)
        .w_full()
        .h(BOARD)
        .mb(6.0)
        .gap(16.0)
        .child(position.inert().a11y_hidden())
        .child(
            col()
                .grow(1.0)
                .w(0.0)
                .h_full()
                .gap(10.0)
                .child(verdict)
                .child(candidates)
                .inert()
                .a11y_hidden(),
        )
}

/// A line of the example as the review lists it.
fn candidate(line: &Line, k: &Kit) -> El {
    row()
        .w_full()
        .h(24.0)
        .gap(8.0)
        .center_y()
        .child(
            row()
                .w(48.0)
                .h(20.0)
                .center()
                .radius(ui::RADIUS_DETAIL)
                .fill(Color::WHITE.alpha(0.92))
                .border(1.0, k.c.border_base)
                .child(ui::mono(review_data::eval(line.cp), 12.0, Color::BLACK)),
        )
        .child(
            rune::text(line.san)
                .font(k.ty.text_small_medium)
                .color(k.c.text_base),
        )
        .child(
            ui::label(line.follow, 12.0, k.c.text_muted)
                .truncate()
                .grow(1.0)
                .w(0.0),
        )
}

/// The arrow of candidate `rank`, as the review board draws it. The board keeps
/// its colours in both themes, so its arrows do too.
fn arrow(rank: usize, (from, to): (usize, usize), size: f32) -> El {
    let square = size / 8.0;
    let color = oklch(0.72, 0.15, 155.0).alpha([0.9, 0.7, 0.5, 0.35, 0.22][rank]);
    let center =
        |index: usize| [(index % 8) as f32 + 0.5, (index / 8) as f32 + 0.5].map(|v| v * square);
    el().key(format!("example-arrow-{rank}"))
        .shape(board::arrow(center(from), center(to), square, 0.0, color))
        .size(size, size)
        .absolute(0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Page, SettingsSection};

    fn settle(rt: &mut rune::Runtime<State>) {
        rt.invalidate();
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn open(section: SettingsSection) -> rune::Runtime<State> {
        let mut rt = crate::tests::runtime();
        rt.state.page = Page::Settings;
        rt.state.section = section;
        settle(&mut rt);
        rt
    }

    #[test]
    fn the_example_is_the_position_its_lines_are_about() {
        let game = crate::game::parse("1. e4 e5 2. Nf3 f6 *").expect("legal opening");
        assert_eq!(game.board(4), example_pieces());
        assert_eq!(game.last_move(4), Some(PLAYED));
        for line in &LINES {
            let pgn = format!("1. e4 e5 2. Nf3 f6 3. {} *", line.san);
            let game = crate::game::parse(&pgn).expect("legal candidate");
            assert_eq!(game.last_move(5), Some(line.squares), "{}", line.san);
        }
    }

    #[test]
    fn the_example_follows_the_analysis_preferences() {
        let mut rt = open(SettingsSection::Analysis);
        rt.state.preferences.lines = 3;
        settle(&mut rt);
        assert!(rt.presented("example-2").is_some());
        assert!(rt.presented("example-arrow-2").is_some());
        assert!(rt.presented("example-3").is_none());
        assert!(rt.presented("example-badge").is_some());
        rt.state.preferences.live_engine = false;
        rt.state.preferences.feedback = false;
        settle(&mut rt);
        assert!(rt.presented("example-0").is_none());
        assert!(rt.presented("example-arrow-0").is_none());
        assert!(rt.presented("example-off").is_some());
        assert!(rt.presented("example-badge").is_none());
    }

    /// The engine's settings, scrolled into view.
    fn open_engine() -> rune::Runtime<State> {
        let mut rt = open(SettingsSection::Analysis);
        let (x, y) = rt.find("analysis-example").expect("example on screen");
        rt.wheel(x, y, -2000.0);
        settle(&mut rt);
        rt
    }

    fn click(rt: &mut rune::Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).expect("control on screen");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    fn press(rt: &mut rune::Runtime<State>, key: rune::Key) {
        rt.key(rune::KeyEvent {
            key,
            mods: Default::default(),
        });
        settle(rt);
    }

    #[test]
    fn arrow_keys_choose_a_theme_and_move_engine_sliders_by_one_step() {
        let mut rt = open(SettingsSection::Preferences);
        click(&mut rt, "appearance/segment0");
        press(&mut rt, rune::Key::Right);
        assert_eq!(rt.state.preferences.appearance, Appearance::Light);

        let mut rt = open_engine();
        rt.state.preferences.threads_auto = false;
        settle(&mut rt);
        click(&mut rt, "threads");
        let threads = rt.state.preferences.threads;
        press(&mut rt, rune::Key::Right);
        assert_eq!(rt.state.preferences.threads, threads + 1);
        click(&mut rt, "hash");
        let hash = rt.state.preferences.hash_mb;
        press(&mut rt, rune::Key::Left);
        assert_eq!(rt.state.preferences.hash_mb, hash - 64);
        press(&mut rt, rune::Key::End);
        assert_eq!(rt.state.preferences.hash_mb, 1024);
    }

    #[test]
    fn engine_sliders_only_answer_once_the_automatic_sizing_is_off() {
        let mut rt = open_engine();
        assert!(rt.state.preferences.threads_auto, "automatic by default");
        let sized = |rt: &rune::Runtime<State>| {
            let preferences = &rt.state.preferences;
            (preferences.threads, preferences.hash_mb)
        };
        let before = sized(&rt);
        click(&mut rt, "threads");
        click(&mut rt, "hash");
        assert_eq!(
            sized(&rt),
            before,
            "automatic sizing keeps the manual values"
        );

        click(&mut rt, "engine-auto");
        assert!(!rt.state.preferences.threads_auto);
        click(&mut rt, "threads");
        click(&mut rt, "hash");
        let (threads, hash) = sized(&rt);
        assert!(threads != before.0 && hash != before.1);

        click(&mut rt, "engine-auto");
        assert!(rt.state.preferences.threads_auto);
        assert_eq!(sized(&rt), (threads, hash), "the manual values are kept");
    }

    #[test]
    fn the_diagnostic_reports_its_result_under_the_action() {
        let mut rt = open(SettingsSection::Analysis);
        assert!(rt.presented("probe-result").is_none());
        for status in [
            Status::Success(Some("Stockfish 18".into())),
            Status::Error("Motor não encontrado.".into()),
        ] {
            rt.state.engine_probe = status;
            settle(&mut rt);
            assert!(rt.presented("probe-result").is_some());
        }
    }
}
