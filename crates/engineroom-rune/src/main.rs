//! EngineRoom's native desktop frontend, composed with Rune and OpenCode's kit.
mod audio;
mod avatar;
mod bridge;
mod checkpoint_entries;
mod components;
mod desktop_paths;
mod engine_probe;
mod features;
mod file_dialog;
mod fixtures;
mod game;
mod layout;
mod play;
mod positions;
mod preference_migration;
mod preferences;
mod puzzle_motion;
mod puzzles;
mod review_data;
mod review_session;
mod session_store;
mod session_style;
mod shortcuts;
mod startup;
mod state;
mod theme;
mod updater;
mod variation;

use rune::{AppSpec, Cx, El};
use state::{Appearance, FrameAnalysis, Page, Profile, SettingsSection, State};
fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.reduced_motion(s.preferences.reduced_motion);
    if s.page == Page::Puzzles {
        // Enter is also a shortcut of the page: a focused control goes first.
        cx.press_on_return();
    }
    let k = &theme::kit(s.preferences.appearance);
    if s.startup.enabled() && !s.startup.loaded {
        return components::ui::label("Restaurando sessões…", 14.0, k.c.text_muted).padding(16.0);
    }
    let mut layers = Vec::new();
    let shell_size = cx.layout_size("shell").unwrap_or([1220.0, 900.0]);
    let review_size = [
        shell_size[0]
            - if s.sidebar.is_open() {
                s.sidebar.width()
            } else {
                36.0
            }
            - 16.0,
        shell_size[1] - 16.0,
    ];
    let settings = s.page == Page::Settings;
    let visible_page = if settings { s.previous_page } else { s.page };
    let layout = layout::Layout::new(
        if visible_page == Page::Review || (visible_page == Page::Play && s.play.game().is_some()) {
            review_size
        } else {
            cx.layout_size("page-body").unwrap_or(review_size)
        },
    )
    .with_inspector_width(s.review_sidebar.width());
    // One shared borrowed lookup for the whole frame: board arrows, eval
    // readout/meter, and the analysis panel all resolve against this.
    let frame = FrameAnalysis::new(s);
    let content = match visible_page {
        Page::Play => components::play::view(s, k, layout, &mut layers, &frame),
        Page::Puzzles => components::puzzles::view(s, k, layout, &mut layers, &frame),
        Page::Start | Page::Settings => components::start::view(s, k, layout, &mut layers),
        Page::Home => components::home::view(s, k, layout, &mut layers),
        Page::Configure => components::home::configure(s, k, layout),
        Page::Review => components::review::view(s, k, layout, &mut layers, &frame),
        Page::History => components::history::view(s, k, layout, &mut layers),
    };
    let content = if let Some(error) = &s.startup.error {
        rune::col()
            .grow(1.0)
            .min_h(0.0)
            .child(
                components::ui::label(format!("Sessões: {error}"), 12.0, k.c.text_muted)
                    .wrap()
                    .w_full()
                    .padding(12.0),
            )
            .child(content)
    } else {
        content
    };
    let trailing = ((visible_page == Page::Review
        || (visible_page == Page::Play && s.play.game().is_some()))
        && s.review_sidebar.is_open()
        && !layout.stacked_review()
        && !(s.training_active() && s.training.is_full_page()))
    .then(|| components::review::docked_sidebar(s, k, layout, &frame));
    let shell = components::shell::view(
        s,
        cx,
        content.key("page-body").fill(k.c.page),
        trailing,
        k,
        &mut layers,
    )
    .on_key(review_shortcut);
    if settings {
        layers.clear();
        components::settings::dialog(s, k, shell_size, &mut layers);
    }
    components::palette::view(s, k, &mut layers);
    rune_kit::root(shell, layers).on_drop_files(|s: &mut State, files, _| {
        if matches!(s.page, Page::Home | Page::Start) {
            s.import.file.drag_over = false;
            s.drop_pgn_files(files);
        }
    })
}
fn review_shortcut(s: &mut State, key: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    if tx.text_focused()
        || key.key == rune::Key::Escape
        || !matches!(s.page, Page::Review | Page::Play | Page::Puzzles)
        || (s.page == Page::Play && s.play.game().is_none())
        || shortcuts::layer_open(s)
        || s.sessions.drag.is_some()
        || s.promotion_pending().is_some()
        || s.training_active()
        || s.preview_open()
        || key.mods.ctrl
        || key.mods.alt
        || key.mods.logo
    {
        return false;
    }
    // Puzzles use no arrows, so a focused grip keeps its keys. Rune moves focus
    // there when the pressed button leaves the page.
    if s.page == Page::Puzzles {
        // This handler hears a key before the focused control presses.
        if tx.key_repeat() || (key.key == rune::Key::Enter && tx.focused().is_some()) {
            return false;
        }
        let flipped = s.puzzles.round.flipped;
        // The training leaves this key alone under reduced motion.
        if s.preferences.reduced_motion
            && s.puzzles.training()
            && s.puzzles.round.done()
            && matches!(&key.key, rune::Key::Text(text) if text.eq_ignore_ascii_case(shortcuts::REPLAY))
        {
            components::puzzles::replay(s, tx);
            return true;
        }
        let asking = s.puzzles.round.promotion.is_some();
        let used = s.puzzles.key(&key.key, s.preferences.reduced_motion);
        if asking && s.puzzles.round.promotion.is_none() {
            components::puzzles::promoted(s, tx);
        }
        // Turning the board rebuilds its rows, so the focused square is asked back.
        if s.puzzles.training()
            && s.puzzles.round.flipped != flipped
            && let Some(square) = tx.focused().filter(|key| key.starts_with("square-"))
        {
            let square = square.to_owned();
            tx.focus(square, true);
        }
        return used;
    }
    if matches!(tx.focused(), Some("review-sidebar-grip" | "sidebar-grip")) {
        return false;
    }
    match &key.key {
        rune::Key::Right if key.mods.shift && s.page == Page::Review => s.next_critical(),
        rune::Key::Left if key.mods.shift && s.page == Page::Review => s.previous_critical(),
        rune::Key::Right => s.next(),
        rune::Key::Left => s.previous(),
        rune::Key::Home if !key.mods.shift => s.first(),
        rune::Key::End if !key.mods.shift => s.last(),
        rune::Key::Text(text) if !key.mods.shift && text.eq_ignore_ascii_case(shortcuts::FLIP) => {
            if !tx.key_repeat() {
                components::board::flip(s, tx);
            }
        }
        _ => return false,
    }
    reveal_move(s, tx);
    true
}

/// Keys owned by the annotation preview and by training, which replace the
/// review's navigation while they are open.
fn mode_key(s: &mut State, key: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    use features::training::Phase;
    if s.page != Page::Review {
        return false;
    }
    // Preview arrows walk annotated rows in preview-only state, Escape
    // exits, and no key reaches the review's ply/tab/variation shortcuts.
    if s.preview_open() {
        let worksheet = s
            .preview()
            .is_some_and(|p| p.policy == features::export::PolicyChoice::Worksheet);
        match &key.key {
            rune::Key::Text(t)
                if !key.mods.ctrl
                    && !key.mods.alt
                    && !key.mods.logo
                    && t.eq_ignore_ascii_case(shortcuts::FLIP) =>
            {
                if !tx.key_repeat()
                    && let Some(preview) = &mut s.export.preview
                {
                    preview.flipped = !preview.flipped;
                }
            }
            // Worksheet is a question sheet: no keyboard move navigation.
            rune::Key::Right if !worksheet && !tx.key_repeat() => s.preview_step(true),
            rune::Key::Left if !worksheet && !tx.key_repeat() => s.preview_step(false),
            rune::Key::Right | rune::Key::Left | rune::Key::Home | rune::Key::End => {}
            _ => return false,
        }
        return true;
    }
    if !s.training_active() {
        return false;
    }
    // While the entry replay runs every key is consumed so no shortcut can
    // navigate, toggle the pane or mutate the challenge. Escape still exits.
    if s.training.intro_running() {
        return true;
    }
    if s.promotion_pending().is_some() {
        return false;
    }
    let plain = !key.mods.ctrl && !key.mods.alt && !key.mods.logo;
    let revealed = s.training.phase == Phase::Revealed;
    let action: fn(&mut State) = match &key.key {
        rune::Key::Text(text) if plain && text.eq_ignore_ascii_case(shortcuts::FLIP) => {
            if !tx.key_repeat() {
                components::board::flip(s, tx);
            }
            return true;
        }
        rune::Key::Text(text) if plain && text.eq_ignore_ascii_case(shortcuts::SOLUTION) => {
            State::training_reveal
        }
        rune::Key::Text(text) if plain && text.eq_ignore_ascii_case(shortcuts::SKIP) => {
            State::training_skip
        }
        rune::Key::Text(text) if plain && text.eq_ignore_ascii_case(shortcuts::NEXT) => {
            State::training_next
        }
        rune::Key::Right if revealed => State::training_pv_next,
        rune::Key::Left if revealed => State::training_pv_previous,
        rune::Key::Home if revealed => State::training_pv_reset,
        _ => return false,
    };
    if !tx.key_repeat() {
        action(s);
    }
    true
}

/// Reveals the current move in the virtual move list: by the key of the row
/// that holds it, which also mounts a row that is not built yet.
fn reveal_move(s: &State, tx: &mut rune::Tx) {
    if s.page == Page::Puzzles {
        return;
    }
    let row = |ply| components::review::move_row_key(s, ply).unwrap_or_else(|| "move-list".into());
    if s.page == Page::Play {
        tx.scroll_into_view(row(s.play.cursor().max(1)));
        return;
    }
    let data = s.data();
    match data.visible_variation_cursor() {
        Some((i, cursor)) => {
            // Mount the variation block first, then reveal the move inside it.
            tx.scroll_into_view(format!("branches-{}", data.variations[i].root_ply));
            if cursor > 0 {
                tx.scroll_into_view(format!("variation-{i}-move-{cursor}"));
            }
        }
        // The start reveals the first row: the whole list already fills the
        // view, so asking for the list itself would not scroll.
        None => tx.scroll_into_view(row(data.ply.max(1))),
    }
}

fn initial_state() -> State {
    if std::env::args_os().any(|arg| {
        matches!(
            arg.to_str(),
            Some("--snap" | "--tree" | "--scene" | "--script")
        )
    }) {
        State::fixture()
    } else {
        State::default()
    }
}
fn spec() -> AppSpec<State> {
    AppSpec::<State> {
        min_size: Some((720.0, 560.0)),
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        scenes: &[
            ("start", |s| {
                fixtures::start_scene(s, fixtures::play_scene(2));
            }),
            ("start-light", |s| {
                fixtures::start_scene(s, fixtures::play_scene(2));
                s.preferences.appearance = Appearance::Light;
            }),
            ("start-review", |s| {
                fixtures::start_scene(s, fixtures::workspace_scene());
                s.sessions.last_visited = s
                    .workspace
                    .reviews
                    .last()
                    .map(|entry| session_style::SessionKey::Review(entry.key));
            }),
            ("start-empty", |s| {
                *s = State::default();
                s.page = Page::Start;
                s.puzzles = puzzles::Training::fixture();
            }),
            ("start-goal", |s| {
                fixtures::start_scene(s, State::fixture());
                if let Some(o) = &mut s.puzzles.overview {
                    o.progress.solved_today = o.goal;
                }
            }),
            ("start-puzzles-failed", |s| {
                fixtures::start_scene(s, fixtures::play_scene(1));
                s.puzzles = Default::default();
                s.puzzles.unavailable("sem dados");
            }),
            ("puzzles", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture();
                s.puzzles.open_adaptive();
            }),
            ("puzzles-home", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture_with_progress();
            }),
            ("puzzles-home-light", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture_with_progress();
                s.preferences.appearance = Appearance::Light;
            }),
            ("puzzles-home-new", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture();
            }),
            ("puzzles-home-records", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture_with_progress();
                s.puzzles.records_open = true;
            }),
            ("puzzles-home-empty", |s| {
                s.page = Page::Puzzles;
                s.puzzles = Default::default();
                s.puzzles.unavailable("sem dados");
            }),
            ("puzzles-daily", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture();
                s.puzzles.open_daily();
            }),
            ("puzzles-promotion", |s| {
                fixtures::promotion_puzzle(s);
                for square in [12, 4] {
                    s.puzzles.click(square, None);
                }
            }),
            ("puzzles-progress", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture_with_progress();
                s.puzzles.open_adaptive();
            }),
            ("puzzles-history", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture_with_progress();
                s.puzzles.show_history(0);
            }),
            ("puzzles-history-empty", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture();
                s.puzzles.show_history(0);
            }),
            ("puzzles-celebration", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture_celebrating();
            }),
            ("puzzles-library", |s| {
                s.page = Page::Puzzles;
                s.puzzles = puzzles::Training::fixture();
                s.puzzles.show_library();
            }),
            ("play", |s| s.page = Page::Play),
            ("play-special", |s| {
                s.page = Page::Play;
                s.play.setup = play::PlaySetup::SpecialModes;
            }),
            ("play-draw-preview", |s| {
                s.page = Page::Play;
                s.play.setup = play::PlaySetup::Draw;
            }),
            ("play-draw-game", |s| {
                *s = fixtures::play_scene(1);
                if let Some(game) = s.play.game_mut() {
                    game.set_mode(play::PlayMode::Draw);
                }
            }),
            ("play-assisted", |s| {
                *s = fixtures::play_scene(1);
                if let Some(game) = s.play.game_mut() {
                    game.show_eval = true;
                    game.show_feedback = true;
                    game.evaluations = vec![
                        Some(20),
                        Some(15),
                        Some(20),
                        Some(25),
                        Some(18),
                        Some(15),
                        Some(20),
                        Some(10),
                        Some(35),
                    ];
                }
            }),
            ("play-game", |s| *s = fixtures::play_scene(1)),
            ("play-many", |s| *s = fixtures::play_scene(15)),
            ("sessions", |s| *s = fixtures::workspace_scene()),
            ("sessions-colors", |s| {
                *s = fixtures::workspace_scene();
                let keys: Vec<u64> = s.workspace.reviews.iter().map(|e| e.key).collect();
                for (index, key) in keys.into_iter().enumerate() {
                    let color = match index % 3 {
                        0 => session_style::SessionColor::Blue,
                        1 => session_style::SessionColor::Amber,
                        _ => session_style::SessionColor::Violet,
                    };
                    fixtures::file_session(s, key, color);
                }
            }),
            ("sessions-grouped", |s| {
                *s = fixtures::workspace_scene();
                s.import.pgn.replace_text("1. d4 d5 2. c4 e6 *");
                s.prepare();
                s.start_review();
                s.clear_review_error();
                let keys: Vec<u64> = s.workspace.reviews.iter().map(|e| e.key).collect();
                for (index, key) in keys.into_iter().enumerate() {
                    let color = match index % 3 {
                        0 => session_style::SessionColor::Blue,
                        1 => session_style::SessionColor::Amber,
                        _ => session_style::SessionColor::None,
                    };
                    fixtures::file_session(s, key, color);
                }
            }),
            ("sessions-drag", |s| {
                *s = fixtures::workspace_scene();
                let first = s.workspace.reviews[0].key;
                let second = s.workspace.reviews[1].key;
                fixtures::file_session(s, first, session_style::SessionColor::Blue);
                fixtures::file_session(s, second, session_style::SessionColor::Amber);
                s.sessions.drag = Some(session_style::SessionDrag {
                    item: session_style::DragItem::Session(session_style::SessionKey::Review(
                        second,
                    )),
                    point: [100.0, 238.0],
                    target: Some(session_style::SessionDropTarget::Folder(
                        "fixture-blue".into(),
                    )),
                });
            }),
            ("play-grouped", |s| {
                *s = fixtures::play_scene(3);
                let keys: Vec<u64> = s.play.sessions.iter().map(|entry| entry.key).collect();
                for (index, key) in keys.into_iter().enumerate() {
                    let color = match index % 3 {
                        0 => session_style::SessionColor::Blue,
                        1 => session_style::SessionColor::Amber,
                        _ => session_style::SessionColor::None,
                    };
                    fixtures::file_play_session(s, key, color);
                }
            }),
            ("play-drag", |s| {
                *s = fixtures::play_scene(2);
                let first = s.play.sessions[0].key;
                let second = s.play.sessions[1].key;
                fixtures::file_play_session(s, first, session_style::SessionColor::Blue);
                fixtures::file_play_session(s, second, session_style::SessionColor::Amber);
                s.sessions.drag = Some(session_style::SessionDrag {
                    item: session_style::DragItem::Session(session_style::SessionKey::Play(second)),
                    point: [100.0, 238.0],
                    target: Some(session_style::SessionDropTarget::Folder(
                        "fixture-blue".into(),
                    )),
                });
            }),
            ("folder-editor", |s| {
                *s = fixtures::workspace_scene();
                s.edit_folder(None, None);
            }),
            ("folder-menu", |s| {
                *s = fixtures::workspace_scene();
                let key = s.workspace.reviews[0].key;
                fixtures::file_session(s, key, session_style::SessionColor::Blue);
                s.open_folder_menu(
                    "fixture-blue".into(),
                    rune::PointerPress { x: 100.0, y: 235.0 },
                );
            }),
            ("sessions-menu", |s| {
                *s = fixtures::workspace_scene();
                let key = s.workspace.reviews[0].key;
                fixtures::file_session(s, key, session_style::SessionColor::Blue);
                s.open_session_menu(
                    session_style::SessionKey::Review(key),
                    rune::PointerPress { x: 40.0, y: 300.0 },
                );
            }),
            ("sessions-grouped-light", |s| {
                *s = fixtures::workspace_scene();
                s.preferences.appearance = Appearance::Light;
                let keys: Vec<u64> = s.workspace.reviews.iter().map(|e| e.key).collect();
                for (index, key) in keys.into_iter().enumerate() {
                    let color = if index == 0 {
                        session_style::SessionColor::Violet
                    } else {
                        session_style::SessionColor::Green
                    };
                    fixtures::file_session(s, key, color);
                }
            }),
            ("home-empty", |s| s.import.pgn.replace_text("")),
            ("home-chesscom", |s| s.import.pgn.replace_text("jogador")),
            ("home-chesscom-results", |s| fixtures::chess_listing(s)),
            ("home-chesscom-light", |s| {
                s.preferences.appearance = Appearance::Light;
                fixtures::chess_listing(s);
            }),
            ("home-chesscom-loading", |s| {
                s.import.chess.searched_username = "jogador".into();
                s.import.chess.loading = true;
            }),
            ("home-chesscom-filtered", |s| {
                fixtures::chess_listing(s);
                s.import.chess.outcome = Some(features::import::Outcome::Lost);
                s.import.chess.sync_selection();
            }),
            ("home-refresh-error", |s| {
                fixtures::chess_listing(s);
                s.import.chess.error = Some("Não foi possível buscar partidas.".into());
            }),
            ("home-known-user", |s| {
                s.import.pgn.replace_text("");
                s.preferences.chess_username = "jogador".into();
            }),
            ("home-manual", |s| {
                fixtures::chess_listing(s);
                s.set_profile(Profile::Manual);
            }),
            ("home-valid", |s| s.load_fixture()),
            ("home-invalid", |s| {
                s.import.pgn.replace_text("1. e4 e5 2. Invalid");
                s.confirm_study();
            }),
            ("home-light", |s| {
                s.preferences.appearance = Appearance::Light
            }),
            ("configure-deep", |s| {
                s.load_fixture();
                s.prepare();
                s.set_profile(Profile::Deep);
            }),
            ("training", |s| {
                *s = fixtures::training_scene(features::training::Phase::Concealed);
            }),
            ("training-evaluating", |s| {
                *s = fixtures::training_scene(features::training::Phase::Evaluating);
            }),
            ("training-feedback", |s| {
                *s = fixtures::training_scene(features::training::Phase::Feedback);
            }),
            ("training-feedback-light", |s| {
                *s = fixtures::training_scene(features::training::Phase::Feedback);
                s.preferences.appearance = Appearance::Light;
            }),
            ("training-feedback-miss", |s| {
                *s = fixtures::training_scene(features::training::Phase::Feedback);
                s.training.attempt_san = Some(
                    s.training
                        .challenge()
                        .map_or_else(String::new, |c| c.played_san.clone()),
                );
                s.training.feedback = Some(engineroom_backend::review::training::AttemptFeedback {
                    success: false,
                    message: "Ainda não. Esse lance perde vantagem; procure algo melhor.".into(),
                    grade: engineroom_backend::review::training::Grade::Miss,
                });
            }),
            ("training-feedback-close", |s| {
                *s = fixtures::training_scene(features::training::Phase::Feedback);
                s.training.feedback = Some(engineroom_backend::review::training::AttemptFeedback {
                    success: false,
                    message: "Boa ideia! Seu lance é bem melhor que o da partida, mas existe um lance ainda mais forte.".into(),
                    grade: engineroom_backend::review::training::Grade::Improvement,
                });
            }),
            ("training-revealed", |s| {
                *s = fixtures::training_scene(features::training::Phase::Revealed);
            }),
            ("training-summary", |s| {
                *s = fixtures::training_scene(features::training::Phase::Revealed);
                s.training.phase = features::training::Phase::Summary;
            }),
            ("training-identity", |s| {
                *s = fixtures::training_scene(features::training::Phase::Concealed);
                s.choose_player(engineroom_backend::review::types::FocusSide::White);
            }),
            ("training-ready", |s| {
                *s = State::training_fixture();
                s.page = Page::Review;
            }),
            ("training-empty", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.data_mut().set_result(None);
                s.start_training();
            }),
            ("preview-coach", |s| {
                *s = fixtures::preview_scene(
                    features::export::PolicyChoice::Coach,
                    features::export::PreviewStatus::Ready,
                );
            }),
            ("preview-worksheet", |s| {
                *s = fixtures::preview_scene(
                    features::export::PolicyChoice::Worksheet,
                    features::export::PreviewStatus::Ready,
                );
            }),
            ("preview-loading", |s| {
                *s = fixtures::preview_scene(
                    features::export::PolicyChoice::Coach,
                    features::export::PreviewStatus::Loading,
                );
            }),
            ("preview-error", |s| {
                *s = fixtures::preview_scene(
                    features::export::PolicyChoice::Custom,
                    features::export::PreviewStatus::Error,
                );
            }),
            ("preview-empty", |s| {
                *s = fixtures::preview_scene(
                    features::export::PolicyChoice::Custom,
                    features::export::PreviewStatus::Ready,
                );
            }),
            ("preview-exporting", |s| {
                *s = fixtures::preview_scene(
                    features::export::PolicyChoice::Worksheet,
                    features::export::PreviewStatus::Ready,
                );
                let key = s.workspace.active.expect("fixture review");
                let snapshot = features::export::Snapshot {
                    pgn: game::DEMO_PGN.into(),
                    review: Box::new(s.real_result().clone().expect("fixture result")),
                    policy: s.export_policy().expect("worksheet policy"),
                };
                s.export.begin(key, snapshot);
            }),
            ("preview-export-error", |s| {
                *s = fixtures::preview_scene(
                    features::export::PolicyChoice::Worksheet,
                    features::export::PreviewStatus::Ready,
                );
                let key = s.workspace.active.expect("fixture review");
                let snapshot = features::export::Snapshot {
                    pgn: game::DEMO_PGN.into(),
                    review: Box::new(s.real_result().clone().expect("fixture result")),
                    policy: s.export_policy().expect("worksheet policy"),
                };
                s.export.begin(key, snapshot);
                s.export.picked(Err("permissão negada".into()));
            }),
            ("review-export-coach", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.set_review_tab(state::ReviewTab::Summary);
                s.export_select_policy(features::export::PolicyChoice::Coach);
                s.review.export_open = true;
            }),
            ("review-export-custom", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.set_review_tab(state::ReviewTab::Summary);
                s.export_select_policy(features::export::PolicyChoice::Custom);
                s.review.export_open = true;
            }),
            ("review", |s| {
                *s = State::fixture();
                s.page = Page::Review
            }),
            ("review-negative", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.go_to(12);
            }),
            ("review-mate", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.data_mut().result_mut().expect("fixture result").positions[0].cp = 99_997;
            }),
            ("review-flipped", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.data_mut().board.flipped = true;
            }),
            ("review-preliminary", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.data_mut().result_mut().expect("fixture result").positions[0].search =
                    Some(engineroom_backend::review::types::Search {
                        purpose: "playback".into(),
                        movetime_ms: 500,
                        multipv: 1,
                    });
            }),
            ("review-loading", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                fixtures::analysing(s, 5);
            }),
            ("review-loading-light", |s| {
                *s = State::fixture();
                s.preferences.appearance = Appearance::Light;
                s.page = Page::Review;
                fixtures::analysing(s, 11);
            }),
            ("review-opening", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                fixtures::analysing(s, 0);
            }),
            ("review-loading-summary", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.set_review_tab(state::ReviewTab::Summary);
                fixtures::analysing(s, 11);
            }),
            ("review-refining", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                fixtures::analysing(s, 17);
                s.data_mut().partial.refining = true;
                s.data_mut().real_progress = Some((2, 6));
            }),
            ("review-variation-feedback", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.click_square(52);
                s.click_square(36);
                if let Some(i) = s.data().active_variation {
                    s.data_mut().variations.set_class(
                        i,
                        1,
                        Some(engineroom_backend::review::types::Classification::Bom),
                    );
                }
            }),
            ("review-avatars", |s| {
                *s = State::fixture();
                s.fixture_avatars();
                s.data_mut().game.white = "Jogador de brancas com nome muito longo".into();
                s.page = Page::Review;
            }),
            ("review-light", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.preferences.appearance = Appearance::Light;
            }),
            ("review-light-variation", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.preferences.appearance = Appearance::Light;
                s.go_to(8);
                s.explore_candidate();
            }),
            ("review-white-variation", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.go_to(7);
                s.explore_candidate();
            }),
            ("review-branches", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                for square in [52, 36, 12, 28] {
                    s.click_square(square);
                }
                s.previous();
                for square in [10, 26] {
                    s.click_square(square);
                }
            }),
            ("review-promotion", |s| {
                *s = State::fixture();
                s.data_mut().game = game::parse(
                    "[SetUp \"1\"]\n[FEN \"7k/P7/8/8/8/8/4K3/8 w - - 0 1\"]\n\n1. a8=Q+ *",
                )
                .expect("promotion fixture");
                s.go_to(0);
                s.page = Page::Review;
                s.click_square(8);
                s.click_square(0);
            }),
            ("opening", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.data_mut().ply = s.game().moves.len();
            }),
            ("summary", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.data_mut().ply = s.game().moves.len();
                s.data_mut().review_tab = state::ReviewTab::Summary;
            }),
            ("demo-analysis", |s| {
                *s = State::fixture();
                s.data_mut().board.compact_panel = true;
                s.page = Page::Review;
                s.go_to(8);
                s.data_mut().review_tab = state::ReviewTab::Moves;
            }),
            ("demo-summary", |s| {
                *s = State::fixture();
                s.data_mut().board.compact_panel = true;
                s.page = Page::Review;
                s.go_to(11);
                s.data_mut().review_tab = state::ReviewTab::Summary;
            }),
            ("demo-collapsed", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.go_to(11);
                s.sidebar.set_open(false);
            }),
            ("review-long", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                let pgn = format!("{} *", "Nf3 Nf6 Ng1 Ng8 ".repeat(50));
                s.data_mut().game = game::parse(&pgn).expect("long headless game is legal");
                s.data_mut().set_result(None);
            }),
            ("demo-progress", |s| {
                *s = State::fixture();
                s.data_mut().board.compact_panel = true;
                s.page = Page::Review;
                fixtures::analysing(s, 10);
            }),
            ("demo-error", |s| {
                *s = State::fixture();
                s.data_mut().board.compact_panel = true;
                s.page = Page::Review;
                s.data_mut().set_result(None);
                s.set_review_error(Some("É necessário tentar novamente.".into()));
            }),
            ("preview", |s| {
                *s = State::fixture();
                s.page = Page::Review;
                s.data_mut().set_result(None);
            }),
            ("home-search-error", |s| {
                s.import.pgn.replace_text("");
                s.import.chess.searched_username = "jogador".into();
                s.import.chess.error = Some("Não foi possível buscar partidas.".into());
            }),
            ("history-loading", |s| {
                s.page = Page::History;
                s.history.loading = true;
            }),
            ("history-error", |s| {
                s.page = Page::History;
                s.history.error = Some("Banco de dados ocupado.".into());
            }),
            ("history-no-results", |s| {
                s.page = Page::History;
                s.history.filter.replace_text("sem resultados");
                s.history.shown = Some(s.history.query());
            }),
            ("history-delete-pending", |s| {
                s.page = Page::History;
                s.history
                    .items
                    .push(engineroom_backend::db::games::GameSummary {
                        id: 1,
                        white: "José Silva".into(),
                        black: "Ana Costa".into(),
                        result: "1-0".into(),
                        plies: 40,
                        engine_tier: "custom".into(),
                        mode: engineroom_backend::db::mode::Mode::Depth,
                        analysis_kind: "manual".into(),
                        depth: 20,
                        multipv: 2,
                        accuracy_white: 80.0,
                        accuracy_black: 70.0,
                        created_at: "2026-11-10".into(),
                    });
                s.history.total = 1;
                s.history.confirm_delete = Some(1);
                s.history.delete_pending = true;
            }),
            ("settings-probe-running", |s| {
                s.open_settings();
                s.section = SettingsSection::Analysis;
                s.engine_probe = engine_probe::Status::Running;
            }),
            ("settings-probe-success", |s| {
                s.open_settings();
                s.section = SettingsSection::Analysis;
                s.engine_probe = engine_probe::Status::Success(Some("Stockfish 19".into()));
            }),
            ("history", |s| s.page = Page::History),
            ("history-list", |s| {
                s.page = Page::History;
                s.history.items = fixtures::saved_reviews().into();
                s.history.total = 3;
            }),
            ("history-search-delete", |s| {
                s.page = Page::History;
                s.history
                    .items
                    .push(engineroom_backend::db::games::GameSummary {
                        id: 1,
                        white: "José Silva".into(),
                        black: "Ana Costa".into(),
                        result: "1-0".into(),
                        plies: 40,
                        engine_tier: "custom".into(),
                        mode: engineroom_backend::db::mode::Mode::Depth,
                        analysis_kind: "manual".into(),
                        depth: 20,
                        multipv: 2,
                        accuracy_white: 80.0,
                        accuracy_black: 70.0,
                        created_at: "2026-11-10".into(),
                    });
                s.history.total = 1;
                s.history.filter.replace_text("jose");
                s.request_history_delete(1);
                s.history.delete_error = Some("Não foi possível excluir a revisão.".into());
            }),
            ("settings-probe-error", |s| {
                s.open_settings();
                s.section = SettingsSection::Analysis;
                s.engine_probe =
                    engine_probe::Status::Error("Não foi possível iniciar o Stockfish.".into());
            }),
            ("configure", |s| {
                s.load_fixture();
                s.prepare();
            }),
            ("manual", |s| {
                s.load_fixture();
                s.prepare();
                s.set_profile(state::Profile::Manual);
            }),
            ("settings", |s| s.open_settings()),
            ("settings-update", |s| {
                s.open_settings();
                s.section = SettingsSection::About;
                s.updater.show_demo(false);
            }),
            ("settings-update-downloading", |s| {
                s.open_settings();
                s.section = SettingsSection::About;
                s.updater.show_demo(true);
            }),
            ("settings-light", |s| {
                s.open_settings();
                s.preferences.appearance = Appearance::Light;
            }),
            ("settings-analysis", |s| {
                s.open_settings();
                s.section = SettingsSection::Analysis;
            }),
            ("palette", |s| {
                fixtures::start_scene(s, fixtures::play_scene(2));
                s.open_palette();
            }),
            ("palette-results", |s| {
                fixtures::start_scene(s, fixtures::workspace_scene());
                s.open_palette();
                s.palette.query.replace_text("jo");
                s.palette_edited();
                s.palette.results = fixtures::saved_reviews();
            }),
            ("palette-loading", |s| {
                s.open_palette();
                s.palette.query.replace_text("silva");
                s.palette_edited();
                s.palette.loading = true;
            }),
            ("palette-none", |s| {
                s.open_palette();
                s.palette.query.replace_text("nada parecido");
                s.palette_edited();
            }),
            ("palette-error", |s| {
                s.preferences.appearance = Appearance::Light;
                s.open_palette();
                s.palette.query.replace_text("hist");
                s.palette_edited();
                s.palette.error = Some("Banco de dados ocupado.".into());
            }),
            ("settings-storage", |s| {
                s.open_settings();
                s.section = SettingsSection::Storage;
            }),
        ],
        setup: Some(|s, wake| {
            if !cfg!(test)
                && !std::env::args_os().any(|arg| {
                    matches!(
                        arg.to_str(),
                        Some("--snap" | "--tree" | "--scene" | "--script")
                    )
                })
            {
                s.setup_preferences(wake.clone());
                if std::env::var_os("ENGINE_ROOM_EAGER_STARTUP").is_some() {
                    s.bridge = bridge::Bridge::from_environment(wake.clone())
                        .map_err(|error| s.bridge_error = Some(error))
                        .ok();
                }
                s.updater.setup(wake.clone());
                s.setup_startup(wake);
            }
        }),
        poll: Some(|s, now, tx| {
            let cursor = |s: &State| {
                let data = s.data();
                data.active_variation
                    .map(|i| (i, data.variations[i].cursor))
            };
            let before = cursor(s);
            let evaluating = s.training.phase == features::training::Phase::Evaluating;
            let changed = s.poll_startup();
            if s.startup.enabled() && !s.startup.loaded {
                return changed;
            }
            let changed = changed
                | s.connect_puzzles()
                | s.tick(now)
                | s.poll_bridge()
                | s.puzzles.poll(
                    s.page == Page::Puzzles,
                    matches!(s.page, Page::Puzzles | Page::Start),
                    tx,
                )
                | s.updater.poll(tx);
            // The engine answers a move the person just made: its verdict
            // arrives with motion, unlike other news from the background.
            if evaluating && s.training.phase == features::training::Phase::Feedback {
                tx.animated();
            }
            let training = s.page == Page::Puzzles && s.puzzles.training();
            let motion = &mut s.puzzles.round.motion;
            let animating = motion.tick(now, training, s.preferences.reduced_motion);
            let changed = changed | animating;
            if animating {
                tx.wake_after(std::time::Duration::from_millis(16));
            }
            if let Some(cue) = motion.cue.take()
                && s.preferences.sound
                && s.bridge.is_some()
            {
                s.audio.play(cue, s.preferences.volume);
            }
            let changed = changed | s.checkpoint_workspace(now, |delay| tx.wake_after(delay));
            match s.puzzles.focus.take() {
                Some(puzzles::Focus::Next) if training => tx.focus("puzzle-next", true),
                // A round opened by the keyboard starts on its board.
                Some(puzzles::Focus::Clear) if training && tx.focus_visible() => {
                    components::board::focus(s, tx)
                }
                Some(puzzles::Focus::Clear) if s.page == Page::Puzzles => tx.blur(),
                _ => {}
            }
            if s.history.focus_after_delete {
                s.history.focus_after_delete = false;
                tx.focus("history-search", true);
            }
            if s.review.blur_focus_after_enter {
                s.review.blur_focus_after_enter = false;
                tx.blur();
            }
            components::shell::reveal_session(s, tx);
            let after = cursor(s);
            if before != after {
                reveal_move(s, tx);
            }
            if s.review.playing {
                tx.wake_after(std::time::Duration::from_millis(50));
            }
            // Keep frames coming through an entry or reveal transition;
            // `tick` settles it, so this is never a busy wait.
            if s.training_active() && s.training.animation_running() {
                tx.wake_after(std::time::Duration::from_millis(16));
            }
            changed
        }),
        on_key: Some(|s, key, tx| {
            if s.startup.enabled() && !s.startup.loaded {
                return false;
            }
            if key.is_command('k') && !key.mods.shift && !key.mods.alt {
                // Holding the keys must not open and close it in turns.
                if tx.key_repeat() {
                } else if s.palette.open {
                    s.palette.close();
                } else {
                    s.open_palette();
                }
                return true;
            }
            if shortcuts::layer_open(s) {
                return false;
            }
            if key.key == rune::Key::Escape {
                return shortcuts::escape(s, tx);
            }
            if tx.text_focused() && !key.mods.ctrl && !key.mods.logo {
                return false;
            }
            if s.page == Page::Settings {
                return false;
            }
            if mode_key(s, key, tx) {
                return true;
            }
            // Control is literal on every platform; cmd is also set with it on Linux/Windows.
            if (s.page == Page::Review || (s.page == Page::Play && s.play.game().is_some()))
                && key.mods.ctrl
                && key.mods.alt
                && !key.mods.shift
                && !key.mods.logo
                && (key.is_command('b')
                    || matches!(&key.key, rune::Key::Text(text) if text.eq_ignore_ascii_case("b"))
                    || tx.key_base() == Some('b'))
            {
                if !s.review.dialog_open()
                    && s.sessions.folder_editor.is_none()
                    && s.promotion_pending().is_none()
                    && !tx.key_repeat()
                {
                    s.review_sidebar.toggle();
                }
                return true;
            }
            if (key.is_command('b') && !key.mods.shift && !key.mods.alt)
                || rune_kit::shell::is_sidebar_toggle(key)
            {
                if !tx.key_repeat() {
                    components::shell::toggle_sidebar(s, tx);
                }
                return true;
            }
            review_shortcut(s, key, tx)
        }),
        ..AppSpec::new("EngineRoom", (1220.0, 900.0), initial_state, view)
    }
}
fn app() -> rune::App<State> {
    rune::App::new(spec())
        .on_key_capture(|s, key, tx| shortcuts::capture(s, key, tx) || sidebar_letter(s, key, tx))
}

/// A focused sidebar list jumps to the row a letter names, before `on_key`
/// hears it. The page's own shortcuts come first.
fn sidebar_letter(s: &mut State, key: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    matches!(&key.key, rune::Key::Text(text) if !text.trim().is_empty())
        && !(key.mods.ctrl || key.mods.alt || key.mods.logo)
        && tx.focus_within("sidebar")
        && !shortcuts::layer_open(s)
        && (mode_key(s, key, tx) || review_shortcut(s, key, tx))
}

fn main() {
    #[cfg(any(target_os = "linux", windows))]
    updater::verify_version_request();
    rune::set_app_id("engineroom-rune");
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if let Err(error) =
        rune::set_app_icon(&include_bytes!("../../../assets/icons/engineroom-rune.png")[..])
    {
        eprintln!("EngineRoom icon: {error}");
    }
    // The first drawn frame is a startup milestone for the perf bench: printing it from
    // `on_frame_drawn` times the first present without reading pixels (native Wayland
    // windows refuse `launch.painted`). Desktop windows only; gated on the bench flag.
    let mut drawn_frame_reported = false;
    let draw_metrics = std::env::var_os("ENGINE_ROOM_STARTUP_METRICS").is_some();
    app()
        .on_frame_drawn(move |_| {
            if draw_metrics && !drawn_frame_reported {
                drawn_frame_reported = true;
                println!("ENGINE_ROOM_FIRST_FRAME");
            }
        })
        .on_close(|s, _| s.flush_workspace())
        .on_quit(|s, _| s.flush_workspace())
        .run();
    #[cfg(target_os = "linux")]
    if let Err(error) = updater::launch_appimage() {
        eprintln!("update relaunch: {error}");
    }
    #[cfg(windows)]
    if let Err(error) = updater::finish_windows_update() {
        eprintln!("update installer: {error}");
    }
}
#[cfg(test)]
mod analysis_lookup_bench;
#[cfg(test)]
mod perf_headless;
#[cfg(test)]
mod render_metrics;
// Test binaries count allocations per thread for the opt-in metrics harnesses.
#[cfg(test)]
#[global_allocator]
static ALLOC: engineroom_metrics::alloc::CountingAlloc = engineroom_metrics::alloc::CountingAlloc;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod workspace_bench;

#[cfg(test)]
mod navigation_qa_tests;
#[cfg(test)]
mod sidebar_qa_tests;
