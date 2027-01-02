use super::*;
use rune::{Env, Runtime};
pub(crate) fn runtime() -> Runtime<State> {
    let mut rt = app().headless_runtime(
        (1220.0, 900.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.state = State::fixture();
    rt.invalidate();
    rt.frame(0.0);
    rt
}
fn tap(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("interactive element {key} must exist"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}
fn leave_settings(rt: &mut Runtime<State>) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}
#[test]
fn imports_configures_reviews_and_returns_to_the_draft() {
    let mut rt = runtime();
    tap(&mut rt, "start-review");
    assert_eq!(rt.state.page, Page::Home, "nothing to analyze yet");
    rt.state.load_fixture();
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "profile-manual");
    assert_eq!(rt.state.profile(), state::Profile::Manual);
    assert_eq!(rt.state.page, Page::Home, "source and profile share a page");
    tap(&mut rt, "start-review");
    assert_eq!(rt.state.profile(), state::Profile::Manual);
    rt.state.data_mut().set_result(Some(fixtures::result()));
    rt.state.bridge_error = None;
    rt.invalidate();
    rt.frame(0.0);
    assert_eq!(rt.state.page, Page::Review);
    tap(&mut rt, "next");
    assert_eq!(rt.state.ply(), 1);
    tap(&mut rt, "move-16");
    assert_eq!(rt.state.ply(), 16);
    tap(&mut rt, "flip");
    assert!(rt.state.flipped());
    tap(&mut rt, "review-tabs/segment1");
    assert_eq!(rt.state.review_tab(), state::ReviewTab::Summary);
    tap(&mut rt, "home-nav");
    assert_eq!(rt.state.import.pgn.text, game::DEMO_PGN);
}
#[test]
fn settings_change_theme_and_remember_preferences_across_navigation() {
    let mut rt = runtime();
    tap(&mut rt, "settings-nav");
    tap(&mut rt, "appearance/segment1");
    assert_eq!(rt.state.preferences.appearance, Appearance::Light);
    tap(&mut rt, "sound");
    assert!(!rt.state.preferences.sound);
    let volume = rt.state.preferences.volume;
    tap(&mut rt, "volume");
    assert_eq!(
        rt.state.preferences.volume, volume,
        "disabled volume does not change"
    );
    tap(&mut rt, "reduce-motion");
    assert!(rt.state.preferences.reduced_motion);
    tap(&mut rt, "settings-tabs/segment1");
    tap(&mut rt, "live-engine");
    assert!(!rt.state.preferences.live_engine);
    tap(&mut rt, "lines-trigger");
    tap(&mut rt, "option4");
    assert_eq!(rt.state.preferences.lines, 5);
    leave_settings(&mut rt);
    assert_eq!(rt.state.page, Page::Home);
    tap(&mut rt, "settings-nav");
    assert!(!rt.state.preferences.sound);
    // The modal shields the session list until explicitly dismissed.
    tap(&mut rt, "history-nav");
    assert_eq!(rt.state.page, Page::Settings);
    leave_settings(&mut rt);
    tap(&mut rt, "history-nav");
    assert_eq!(rt.state.page, Page::History);
    tap(&mut rt, "session-1");
    assert_eq!(rt.state.page, Page::Review);
}
#[test]
fn invalid_import_stays_on_the_form() {
    let mut rt = runtime();
    tap(&mut rt, "pgn-editor/scroll/input");
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("1. e4 e5 2. Ke5 *".into()),
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    tap(&mut rt, "start-review");
    assert_eq!(rt.state.page, Page::Home);
    assert!(
        rt.find("import-error").is_some(),
        "the parse error is presented before the disabled start action"
    );
}

#[test]
fn chesscom_empty_first_page_with_cursor_still_offers_more_games() {
    let mut rt = runtime();
    rt.state.import.chess.searched_username = "jogador".into();
    rt.state.import.chess.searched = true;
    rt.state.import.chess.skipped = Some("Uma partida inválida.".into());
    rt.state.import.chess.cursor = Some(engineroom_backend::imports::Cursor {
        username: "jogador".into(),
        year: 2026,
        month: 11,
        before: None,
    });
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("chess-next").is_some(),
        "a zero-game page with a cursor must keep loading older games reachable"
    );
    assert!(rt.find("chess-older-hint").is_some());
    assert!(rt.find("chess-skipped").is_some());
    assert!(rt.find("chess-warning").is_none());
    assert!(
        rt.find("chess-empty").is_none(),
        "the exhausted-search empty state must not replace the pagination retry"
    );
    rt.state.import.chess.cursor = None;
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("chess-empty").is_some(),
        "an exhausted zero-game search shows the empty state"
    );
    assert!(rt.find("chess-next").is_none());
}

#[test]
fn resizing_reflows_the_board_without_resetting_navigation() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-16");
    for size in [
        (1440.0, 1080.0),
        (1024.0, 768.0),
        (720.0, 560.0),
        (1220.0, 900.0),
    ] {
        rt.set_viewport(size, 1.0);
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let rect = |key: &str| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("{key} exists at {size:?}"))
                .0
        };
        let board = rect("chessboard");
        let body = rect("page-body");
        let inspector = rt.presented("review-inspector").map(|p| p.0);
        assert_eq!(board[2], board[3], "square board at {size:?}");
        assert_eq!(board[2] % 8.0, 0.0, "whole-point squares at {size:?}");
        assert!(
            board[0] >= body[0] && board[0] + board[2] <= body[0] + body[2] + 0.5,
            "board fits horizontally at {size:?}"
        );
        if size.0 == 720.0 {
            assert!(
                inspector.is_none(),
                "narrow layout initially prioritizes the board"
            );
            tap(&mut rt, "compact-review-tabs/segment1");
            let inspector = rt
                .presented("review-inspector")
                .expect("inspector remains mounted")
                .0;
            assert!(
                inspector[1] < size.1,
                "analysis shortcut reveals the compact inspector"
            );
        } else {
            assert!(
                inspector.unwrap()[0] >= board[0] + board[2],
                "wide layout keeps the inspector alongside"
            );
        }
        assert_eq!(rt.state.ply(), 16, "resizing preserves the selected move");
    }
}

#[test]
fn evaluation_layout_stays_aligned_for_scores_and_orientation() {
    #[derive(Clone, Copy)]
    enum Case {
        Scored { cp: i32, preliminary: bool },
        Loading,
        Unavailable,
    }

    fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"] == key {
            return Some(node);
        }
        node["children"]
            .as_array()?
            .iter()
            .find_map(|child| find(child, key))
    }
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    let original_positions = rt
        .state
        .real_result()
        .as_ref()
        .expect("fixture result")
        .positions
        .clone();
    let original = original_positions[0].clone();
    let cases = [
        Case::Scored {
            cp: 142,
            preliminary: false,
        },
        Case::Scored {
            cp: -142,
            preliminary: false,
        },
        Case::Scored {
            cp: 99_997,
            preliminary: false,
        },
        Case::Scored {
            cp: -99_997,
            preliminary: false,
        },
        Case::Scored {
            cp: 142,
            preliminary: true,
        },
        Case::Loading,
        Case::Unavailable,
    ];
    for size in [(720.0, 560.0), (900.0, 700.0), (1920.0, 1080.0)] {
        rt.set_viewport(size, 1.0);
        for flipped in [false, true] {
            let mut first_board = None;
            for case in cases {
                rt.state.board_mut().flipped = flipped;
                rt.state.data_mut().real_progress = None;
                rt.state.data_mut().live_running = false;
                {
                    let result = rt.state.data_mut().result_mut().expect("fixture result");
                    match case {
                        Case::Scored { cp, preliminary } => {
                            let mut position = original.clone();
                            position.cp = cp;
                            position.search =
                                preliminary.then(|| engineroom_backend::review::types::Search {
                                    purpose: "playback".into(),
                                    movetime_ms: 500,
                                    multipv: 1,
                                });
                            result.positions[0] = position;
                        }
                        Case::Loading => {
                            result.positions.remove(0);
                            rt.state.data_mut().real_progress = Some((1, 17));
                        }
                        Case::Unavailable => {
                            result.positions.remove(0);
                        }
                    }
                }
                rt.invalidate();
                rt.frame(0.0);
                let rect = |key: &str| rt.presented(key).expect(key).0;
                let board = rect("chessboard");
                if let Some(first) = first_board {
                    assert_eq!(board, first, "score must not shift board at {size:?}");
                } else {
                    first_board = Some(board);
                }
                let meter = rect("evaluation-meter");
                let score = rect("evaluation-score");
                assert!(
                    (meter[2] - crate::components::review_graph::METER_WIDTH).abs() < 0.5,
                    "meter width {size:?}"
                );
                assert!(
                    (meter[1] - board[1]).abs() < 0.5 && (meter[3] - board[3]).abs() < 0.5,
                    "meter edges {size:?}"
                );
                assert!(
                    (board[0] - meter[0] - meter[2] - crate::components::review_graph::METER_GAP)
                        .abs()
                        < 0.5,
                    "meter gap {size:?}"
                );
                assert!(
                    score[0] >= meter[0]
                        && score[0] + score[2] <= meter[0] + meter[2]
                        && score[1] >= meter[1]
                        && score[1] + score[3] <= meter[1] + meter[3],
                    "score stays inside the meter {size:?}: {score:?} {meter:?}"
                );
                if let Case::Scored { cp, .. } = case {
                    let above = score[1] < board[1] + board[3] / 2.0;
                    assert_eq!(above, (cp < 0) != flipped, "score sits on the leading side");
                }
                let tree = rt.accessibility_json();
                let expected = match case {
                    Case::Scored { cp, preliminary } => {
                        let score = crate::components::review_graph::score(cp);
                        let side = if cp > 0 {
                            "vantagem das brancas"
                        } else {
                            "vantagem das pretas"
                        };
                        format!(
                            "{} {score}, {side}",
                            if preliminary {
                                "Avaliação preliminar"
                            } else {
                                "Avaliação"
                            }
                        )
                    }
                    Case::Loading => "Avaliação em andamento".into(),
                    Case::Unavailable => "Avaliação indisponível".into(),
                };
                let label = find(&tree, "evaluation-score").expect("accessible score")["name"]
                    .as_str()
                    .expect("score label");
                assert_eq!(label, expected, "{size:?} {flipped}");
                let meter_label =
                    find(&tree, "evaluation-meter").expect("accessible meter")["name"]
                        .as_str()
                        .expect("meter label");
                assert_eq!(
                    meter_label, "Barra de avaliação",
                    "the meter must not repeat the score label at {size:?} {flipped}"
                );
                rt.state
                    .data_mut()
                    .result_mut()
                    .expect("fixture result")
                    .positions = original_positions.clone();
                rt.state.data_mut().real_progress = None;
                rt.state.data_mut().live_running = false;
            }
        }
    }
    // The fixture's black-to-move positions keep their raw side-to-move score;
    // presentation must still report White's perspective when the board flips.
    rt.set_viewport((900.0, 700.0), 1.0);
    for (ply, expected) in [
        (11, "Avaliação +1.42, vantagem das brancas"),
        (12, "Avaliação −0.88, vantagem das pretas"),
    ] {
        rt.state.go_to(ply);
        for flipped in [false, true] {
            rt.state.board_mut().flipped = flipped;
            rt.invalidate();
            rt.frame(0.0);
            let tree = rt.accessibility_json();
            let label = find(&tree, "evaluation-score").expect("accessible score")["name"]
                .as_str()
                .expect("score label");
            assert_eq!(label, expected, "ply {ply}, flipped {flipped}");
        }
    }
}

#[test]
fn board_lines_follow_toggle_and_variation_feedback_is_visible() {
    let mut rt = runtime();
    rt.state.page = Page::Review;
    rt.state.data_mut().review_tab = state::ReviewTab::Moves;
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("candidate-arrow-0").is_some(),
        "lines must be visible on the board outside the analysis tab"
    );
    tap(&mut rt, "review-menu-trigger");
    tap(&mut rt, "review-menu-settings");
    tap(&mut rt, "dialog-live-engine");
    rt.state.review.settings_open = false;
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.preferences.live_engine);
    assert!(
        rt.find("candidate-arrow-0").is_none(),
        "turning lines off must hide arrows"
    );
    rt.state.preferences.live_engine = true;
    rt.state.click_square(52);
    rt.state.click_square(36);
    let i = rt.state.active_variation().unwrap();
    rt.state.data_mut().variations.set_class(
        i,
        1,
        Some(engineroom_backend::review::types::Classification::Bom),
    );
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("move-feedback").is_some(),
        "variation feedback should appear in the inspector"
    );
    assert_eq!(
        rt.state.displayed_classification(),
        Some(review_data::Classification::Good)
    );
}

#[test]
fn analyzed_feedback_graph_and_critical_navigation_are_interactive() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-11");
    assert!(rt.presented("move-feedback").is_some());
    tap(&mut rt, "review-tabs/segment1");
    tap(&mut rt, "evaluation-graph");
    assert_eq!(
        rt.state.ply(),
        8,
        "chart click selects the midpoint position"
    );
    rt.key(rune::KeyEvent {
        key: rune::Key::Right,
        mods: rune::Mods {
            shift: true,
            ..Default::default()
        },
    });
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.state.ply(),
        11,
        "Shift+Right finds the next critical analyzed move"
    );
    rt.state.data_mut().set_result(None);
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("move-feedback").is_none());
}
#[test]
fn candidates_play_legal_variations_without_changing_the_mainline() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-8");
    let original = rt.state.game().board(8);
    tap(&mut rt, "review-tabs/segment0");
    tap(&mut rt, "candidate-1");
    assert!(rt.state.active_variation().is_some());
    for _ in 0..240 {
        rt.frame(1.0 / 60.0);
    }
    let i = rt
        .state
        .active_variation()
        .expect("candidate creates a variation");
    assert_eq!(
        rt.state.variations()[i].cursor,
        rt.state.variations()[i].len()
    );
    assert!(!rt.state.review.playing);
    assert_eq!(rt.state.game().board(8), original);
    tap(&mut rt, "return-mainline");
    assert!(rt.state.active_variation().is_none());
    assert_eq!(rt.state.ply(), 8);
}
#[test]
fn board_moves_create_a_legal_branch_and_reject_illegal_destinations() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "square-g1");
    tap(&mut rt, "square-f5");
    assert!(
        rt.state.active_variation().is_none(),
        "illegal move rejected"
    );
    tap(&mut rt, "square-g1");
    tap(&mut rt, "square-f3");
    assert!(rt.state.active_variation().is_some());
    assert_eq!(crate::variation::board(rt.state.position())[45], 'N');
    assert_eq!(rt.state.game().board(0)[62], 'N', "mainline unchanged");
    tap(&mut rt, "previous");
    assert_eq!(crate::variation::board(rt.state.position())[62], 'N');
}
#[test]
fn variation_moves_navigate_directly_and_restore_their_origin() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-8");
    tap(&mut rt, "review-tabs/segment0");
    tap(&mut rt, "candidate-0");
    let index = rt.state.active_variation().expect("candidate variation");
    assert!(rt.state.variations()[index].len() > 0);
    tap(&mut rt, "review-tabs/segment0");
    tap(&mut rt, "move-2");
    tap(&mut rt, "variation-0-move-1");
    assert_eq!(rt.state.active_variation(), Some(index));
    assert_eq!(rt.state.variations()[index].cursor, 1);
    assert_eq!(rt.state.ply(), 8);
    assert!(!rt.state.review.playing);
    tap(&mut rt, "return-mainline");
    assert_eq!(rt.state.ply(), 8);
    assert_eq!(rt.state.active_variation(), None);
}
#[test]
fn branching_from_variation_preserves_the_original_continuation() {
    let mut state = State::fixture();
    state.click_square(52); // e2
    state.click_square(36); // e4
    state.click_square(12); // e7
    state.click_square(28); // e5
    state.previous();
    state.click_square(10); // c7
    state.click_square(26); // c5
    assert_eq!(state.variations().len(), 2);
    assert_eq!(state.variations().san(0), ["e4", "e5"]);
    assert_eq!(state.variations().san(1), ["e4", "c5"]);
    assert_eq!(state.variations()[1].branch_from, Some((0, 1)));
    assert_eq!(state.active_variation(), Some(1));
    state.board_mut().selected_square = Some(0);
    state.first();
    assert_eq!(state.selected_square(), None);
    assert_eq!(state.variations()[1].cursor, 1);
    assert_eq!(state.visible_variation_cursor(), Some((0, 1)));
    state.data_mut().variations.set_class(
        0,
        1,
        Some(engineroom_backend::review::types::Classification::Bom),
    );
    assert_eq!(
        state.displayed_classification(),
        Some(crate::review_data::Classification::Good)
    );
    state.previous();
    assert_eq!(state.active_variation(), Some(0));
    assert_eq!(state.variations()[0].cursor, 0);
    state.go_to_variation(1, 0);
    state.board_mut().selected_square = Some(0);
    state.last();
    assert_eq!(state.selected_square(), None);
}
#[test]
fn playback_waits_for_feedback_but_manual_navigation_remains_available() {
    let mut state = State::fixture();
    state.click_square(52);
    state.click_square(36);
    let i = state.active_variation().unwrap();
    state.first();
    state.review.playing = true;
    state.review.next_step = 0.0;
    state.data_mut().live_running = true;
    state.preferences.live_engine = true;
    assert!(!state.tick(1.0));
    assert_eq!(state.variations()[i].cursor, 0);
    state.next();
    assert_eq!(state.variations()[i].cursor, 1);
    assert!(!state.review.playing);
}
#[test]
fn board_squares_accept_keyboard_activation() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    rt.set_tab_visits_controls(true);
    for target in ["square-e2", "square-e4"] {
        let mut found = false;
        for _ in 0..150 {
            if rt
                .elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(target))
            {
                found = true;
                break;
            }
            rt.key(rune::KeyEvent {
                key: rune::Key::Tab,
                mods: Default::default(),
            });
            rt.frame(1.0 / 60.0);
        }
        assert!(found, "{target} should be reachable by keyboard");
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(" ".into()),
            mods: Default::default(),
        });
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.variations().san(0), ["e4"]);
}
#[test]
fn board_drag_still_creates_a_variation() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    let from = rt.find("square-e2").unwrap();
    let to = rt.find("square-e4").unwrap();
    rt.pointer_down(from.0, from.1);
    rt.pointer_move(to.0, to.1);
    rt.pointer_up(to.0, to.1);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.variations().san(0), ["e4"]);
}
#[test]
fn promotion_choice_preserves_all_legal_options_and_cancel_is_safe() {
    for (role, notation) in [
        (shakmaty::Role::Queen, "a8=Q+"),
        (shakmaty::Role::Rook, "a8=R+"),
        (shakmaty::Role::Bishop, "a8=B"),
        (shakmaty::Role::Knight, "a8=N"),
    ] {
        let mut state = State::fixture();
        state.data_mut().game =
            game::parse("[SetUp \"1\"]\n[FEN \"7k/P7/8/8/8/8/4K3/8 w - - 0 1\"]\n\n1. a8=Q+ *")
                .unwrap();
        state.go_to(0);
        state.data_mut().variations.clear();
        state.click_square(8);
        state.click_square(0);
        assert_eq!(state.promotion_pending(), Some((8, 0)));
        assert!(state.variations().is_empty());
        state.promote(role);
        assert_eq!(state.variations().san(0), [notation]);
        assert_eq!(state.promotion_pending(), None);
    }
    let mut state = State::fixture();
    state.board_mut().promotion = Some((8, 0));
    state.go_to(0);
    assert_eq!(state.promotion_pending(), None);
}
#[test]
fn promotion_dialog_applies_selected_piece() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    rt.state.data_mut().game =
        game::parse("[SetUp \"1\"]\n[FEN \"7k/P7/8/8/8/8/4K3/8 w - - 0 1\"]\n\n1. a8=Q+ *")
            .unwrap();
    rt.state.go_to(0);
    rt.state.data_mut().variations.clear();
    rt.state.click_square(8);
    rt.state.click_square(0);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "promote-Cavalo");
    assert_eq!(rt.state.variations().san(0), ["a8=N"]);
    assert_eq!(rt.state.promotion_pending(), None);
}
#[test]
fn promotion_keyboard_cancels_then_underpromotes_and_exits_the_variation() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    rt.state.data_mut().game =
        game::parse("[SetUp \"1\"]\n[FEN \"7k/P7/8/8/8/8/4K3/8 w - - 0 1\"]\n\n1. a8=Q+ *")
            .unwrap();
    rt.state.go_to(0);
    rt.state.data_mut().variations.clear();
    rt.state.click_square(8);
    rt.state.click_square(0);
    rt.invalidate();
    rt.frame(0.0);
    let key = |key| rune::KeyEvent {
        key,
        mods: Default::default(),
    };
    rt.key(key(rune::Key::Escape));
    rt.frame(0.);
    assert_eq!(rt.state.promotion_pending(), None);
    assert!(rt.state.variations().is_empty());
    rt.state.click_square(8);
    rt.state.click_square(0);
    rt.invalidate();
    rt.frame(0.);
    rt.key(key(rune::Key::Text("4".into())));
    rt.frame(0.);
    assert_eq!(rt.state.variations().san(0), ["a8=N"]);
    rt.key(key(rune::Key::Escape));
    rt.frame(0.);
    assert!(rt.state.active_variation().is_none());
}
#[test]
fn review_settings_and_analysis_states_work() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "review-menu-trigger");
    tap(&mut rt, "review-menu-settings");
    tap(&mut rt, "dialog-feedback");
    assert!(!rt.state.preferences.feedback);
    tap(&mut rt, "dialog-lines/segment2");
    assert_eq!(rt.state.preferences.lines, 3);
    tap(&mut rt, "close");
    fixtures::analysing(&mut rt.state, 2);
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("analysis-progress").is_some());
    // The curve grows where the finished graph will be.
    assert!(rt.presented("evaluation-graph").is_some());
    assert!(!rt.state.awaits_analysis(1));
    assert!(rt.state.awaits_analysis(2));
    // So does the evaluation bar, on positions already read only.
    rt.state.go_to(1);
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("evaluation-fill").is_some());
    rt.state.go_to(2);
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("evaluation-fill").is_none());
    tap(&mut rt, "cancel-analysis");
    assert!(rt.state.real_progress().is_none());
    assert!(!rt.state.awaits_analysis(2));
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("resume-analysis").is_some());
    assert!(rt.presented("evaluation-graph").is_none());
    rt.state.bridge_error = Some("Falha de teste".into());
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("analysis-error").is_some());
    assert!(rt.presented("retry-analysis").is_some());
}

#[test]
fn the_export_dialog_chooses_a_policy_and_owns_the_keyboard() {
    use crate::features::export::PolicyChoice;
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    assert!(rt.presented("export-run").is_none());
    tap(&mut rt, "export-annotated-pgn");
    assert!(rt.presented("export-run").is_some());
    let ply = rt.state.ply();
    rt.key(rune::KeyEvent {
        key: rune::Key::Right,
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.ply(), ply);
    // Without a script there is nothing to export yet, but the dialog stays reachable.
    tap(&mut rt, "export-policy/segment3");
    assert_eq!(rt.state.export_choice().policy, PolicyChoice::Custom);
    assert!(!rt.state.can_export_pgn());
    tap(&mut rt, "close");
    assert!(!rt.state.review.export_open);
    tap(&mut rt, "export-annotated-pgn");
    tap(&mut rt, "export-policy/segment1");
    tap(&mut rt, "export-preview");
    assert!(rt.state.preview_open());
    assert!(!rt.state.review.export_open);
}

#[test]
fn focus_layout_and_sidebar_toggle_keep_navigation_intact() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-11");
    tap(&mut rt, "sidebar-toggle");
    assert!(!rt.state.sidebar.is_open());
    tap(&mut rt, "focus-board");
    assert!(!rt.state.review_sidebar.is_open());
    assert!(rt.presented("review-inspector").is_none());
    tap(&mut rt, "focus-board");
    assert!(rt.state.review_sidebar.is_open());
    assert_eq!(rt.state.ply(), 11);
}

#[test]
fn sidebar_navigation_preserves_draft_and_settings_return_target() {
    let mut rt = runtime();
    rt.state.load_fixture();
    rt.invalidate();
    rt.frame(0.0);
    rt.state.prepare();
    rt.invalidate();
    tap(&mut rt, "import-back");
    assert_eq!(rt.state.page, Page::Home, "the chosen game can be swapped");
    assert_eq!(rt.state.import.pgn.text, game::DEMO_PGN);
    rt.state.prepare();
    rt.invalidate();
    tap(&mut rt, "settings-nav");
    tap(&mut rt, "settings-nav");
    leave_settings(&mut rt);
    assert_eq!(rt.state.page, Page::Configure);
    tap(&mut rt, "history-nav");
    tap(&mut rt, "home-nav");
    assert_eq!(rt.state.import.pgn.text, game::DEMO_PGN);
}

#[test]
fn sidebar_width_and_visibility_survive_navigation() {
    let mut rt = runtime();
    rt.state.sidebar.set_width(290.0);
    rt.state.sidebar.set_open(false);
    rt.state.navigate(Page::History);
    assert!(!rt.state.sidebar.is_open());
    rt.state.sidebar.set_open(true);
    assert_eq!(rt.state.sidebar.width(), 290.0);
    rt.state.sidebar.set_width(999.0);
    assert_eq!(rt.state.sidebar.width(), 290.0);
    rt.state.sidebar.reset_width();
    assert_eq!(rt.state.sidebar.width(), 218.0);
}

#[test]
fn sidebar_toggles_with_command_b() {
    let mut rt = runtime();
    let key = rune::KeyEvent {
        key: rune::Key::Command('b'),
        mods: rune::Mods {
            cmd: true,
            ..Default::default()
        },
    };
    rt.key(key.clone());
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.sidebar.is_open());
    rt.key(key);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.sidebar.is_open());
}

fn toggle_review_key() -> rune::KeyEvent {
    rune::KeyEvent {
        key: rune::Key::Command('b'),
        mods: rune::Mods {
            ctrl: true,
            cmd: !cfg!(target_os = "macos"),
            alt: true,
            ..Default::default()
        },
    }
}

#[test]
fn right_sidebar_shortcut_is_scoped_and_independent() {
    let mut rt = runtime();
    rt.key(toggle_review_key());
    assert!(
        rt.state.review_sidebar.is_open(),
        "home does not toggle review panels"
    );
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-11");
    tap(&mut rt, "review-tabs/segment0");
    let orientation = rt.state.flipped();
    for opened in [false, true, false, true] {
        rt.key(toggle_review_key());
        rt.frame(1.0);
        assert_eq!(rt.state.review_sidebar.is_open(), opened);
        assert!(
            rt.state.sidebar.is_open(),
            "right shortcut must leave left sidebar open"
        );
        assert_eq!(rt.state.ply(), 11);
        assert_eq!(rt.state.review_tab(), state::ReviewTab::Moves);
        assert_eq!(rt.state.flipped(), orientation);
    }
    let mut shifted = toggle_review_key();
    shifted.mods.shift = true;
    rt.key(shifted);
    rt.frame(1.0);
    assert!(
        rt.state.review_sidebar.is_open(),
        "extra Shift must not toggle right sidebar"
    );
    tap(&mut rt, "review-menu-trigger");
    tap(&mut rt, "review-menu-settings");
    rt.key(toggle_review_key());
    rt.frame(1.0);
    assert!(
        rt.state.review_sidebar.is_open(),
        "modal owns keyboard while open"
    );
}

#[test]
fn right_sidebar_width_survives_visibility_and_navigation() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    rt.state.review_sidebar.set_width(392.0);
    rt.key(toggle_review_key());
    rt.frame(1.0);
    tap(&mut rt, "home-nav");
    tap(&mut rt, "session-1");
    assert!(!rt.state.review_sidebar.is_open());
    rt.key(toggle_review_key());
    rt.frame(1.0);
    assert_eq!(rt.state.review_sidebar.width(), 392.0);
    assert!(rt.presented("review-sidebar-grip").is_some());
    rt.state.review_sidebar.set_width(1000.0);
    assert_eq!(rt.state.review_sidebar.width(), 392.0);
    rt.state.review_sidebar.reset_width();
    assert_eq!(rt.state.review_sidebar.width(), 352.0);
    rt.state.review_sidebar.set_width(392.0);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "review-sidebar-grip");
    let ply = rt.state.ply();
    rt.key(rune::KeyEvent {
        key: rune::Key::Left,
        mods: Default::default(),
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.review_sidebar.width(), 384.0);
    assert_eq!(
        rt.state.ply(),
        ply,
        "resizing the sidebar must not navigate the game"
    );
}

#[test]
fn toggling_review_panels_keeps_the_active_variation() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-8");
    tap(&mut rt, "review-tabs/segment0");
    rt.state.explore_candidate();
    rt.state.review.playing = false;
    let active = rt
        .state
        .active_variation()
        .expect("candidate creates a branch");
    let cursor = rt.state.variations()[active].cursor;
    let moves = rt.state.variations().san(active);
    for _ in 0..2 {
        rt.key(toggle_review_key());
        rt.frame(1.0);
        assert_eq!(rt.state.active_variation(), Some(active));
        assert_eq!(rt.state.variations()[active].cursor, cursor);
        assert_eq!(rt.state.variations().san(active), moves);
        assert_eq!(rt.state.review_tab(), state::ReviewTab::Moves);
    }
}

fn summary(id: i64) -> engineroom_backend::db::games::GameSummary {
    engineroom_backend::db::games::GameSummary {
        id,
        white: "White".into(),
        black: "Black".into(),
        result: "1-0".into(),
        plies: 40,
        engine_tier: "custom".into(),
        mode: engineroom_backend::db::mode::Mode::Depth,
        analysis_kind: "manual".into(),
        depth: 20,
        multipv: 2,
        accuracy_white: 80.0,
        accuracy_black: 70.0,
        created_at: format!("2026-11-0{}T00:00:00Z", id + 1),
    }
}

#[test]
fn history_actions_remain_available_at_desktop_and_small_sizes() {
    for size in [(1920.0, 1080.0), (1024.0, 768.0), (720.0, 560.0)] {
        let mut rt = app().headless_runtime(
            size,
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state.page = Page::History;
        rt.state.history.items.push(summary(1));
        rt.state.history.total = 1;
        rt.invalidate();
        rt.frame(0.0);
        for key in [
            "open-1",
            "more-1",
            "history-search",
            "history-period-trigger",
        ] {
            let at = rt
                .find(key)
                .unwrap_or_else(|| panic!("{key} missing at {size:?}"));
            assert!(
                at.0 >= 0.0 && at.0 < size.0 && at.1 >= 0.0 && at.1 < size.1,
                "{key} outside viewport at {size:?}: {at:?}"
            );
        }
    }
}

#[test]
fn history_pages_append_without_duplicates_and_track_total() {
    use engineroom_backend::db::games::{GameCursor, GamePage};
    let mut state = State::default();
    state.history.loading = true;
    state.history.apply_page(
        GamePage {
            games: vec![summary(2), summary(1)],
            total: 3,
            next_cursor: Some(GameCursor {
                created_at: "2026-11-02T00:00:00Z".into(),
                id: 1,
            }),
        },
        false,
    );
    assert_eq!(state.history.total, 3);
    assert_eq!(
        state.history.items.iter().map(|g| g.id).collect::<Vec<_>>(),
        [2, 1]
    );
    assert!(state.history.cursor.is_some());
    assert!(!state.history.loading);
    state.history.apply_page(
        GamePage {
            games: vec![summary(1), summary(0)],
            total: 3,
            next_cursor: None,
        },
        true,
    );
    assert_eq!(
        state.history.items.iter().map(|g| g.id).collect::<Vec<_>>(),
        [2, 1, 0],
        "appending a page must not duplicate a boundary review"
    );
    assert!(state.history.cursor.is_none());
    assert_eq!(state.history.total, 3);
}

#[test]
fn file_drop_zone_works_at_desktop_and_small_sizes() {
    for size in [(1920.0, 1080.0), (1024.0, 768.0), (720.0, 560.0)] {
        let mut rt = app().headless_runtime(
            size,
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.invalidate();
        rt.frame(0.0);
        let at = rt
            .find("pgn-drop-zone")
            .expect("drop zone must be available");
        assert!(
            at.0 >= 0.0 && at.0 < size.0 && at.1 >= 0.0 && at.1 < size.1,
            "drop zone outside viewport at {size:?}: {at:?}"
        );
        rt.drag_files(vec!["game.txt".into()], Some(at));
        rt.frame(0.02);
        assert!(
            rt.state.import.file.drag_over,
            "drag must highlight zone at {size:?}"
        );
        rt.drop_files(vec!["game.txt".into()], Some(at));
        rt.frame(0.02);
        assert!(!rt.state.import.file.drag_over);
        assert!(
            rt.state
                .import
                .error
                .as_deref()
                .unwrap()
                .contains("indisponível")
        );
    }
}

#[test]
fn file_drop_without_pointer_position_reaches_import_screen() {
    let mut rt = runtime();
    rt.invalidate();
    rt.frame(0.0);
    rt.drop_files(vec!["game.txt".into()], None);
    rt.frame(0.02);
    assert!(
        rt.state
            .import
            .error
            .as_deref()
            .is_some_and(|e| e.contains("indisponível"))
    );
}

#[test]
fn dropped_files_require_one_pgn() {
    let mut state = State::default();
    state.drop_pgn_files(&["game.txt".into()]);
    assert!(
        state
            .import
            .error
            .as_deref()
            .unwrap()
            .contains("indisponível")
    );
    state.drop_pgn_files(&["one.pgn".into(), "two.pgn".into()]);
    assert!(state.import.error.as_deref().unwrap().contains("apenas um"));
}

#[test]
fn native_file_picker_is_available_before_its_worker_starts() {
    let mut state = State::default();
    assert!(!state.file_picker_available());
    state.startup.wake = Some(std::sync::Arc::new(|| {}));
    assert!(state.file_picker_available());
    assert!(state.import.file.dialog.is_none());
}

#[test]
fn missing_file_picker_is_reported_without_io() {
    let mut state = State::default();
    state.pick_pgn_file();
    assert!(
        state
            .import
            .error
            .as_deref()
            .is_some_and(|error| error.contains("Seletor de arquivos")),
        "headless scenes have no native picker"
    );
}

#[test]
fn history_clear_confirmation_is_dismissed_by_navigation() {
    let mut state = State::default();
    state.request_clear_history();
    assert!(state.storage.confirm_clear_history);
    state.navigate(Page::History);
    assert!(!state.storage.confirm_clear_history);
}

#[test]
fn production_starts_without_sample_or_synthetic_analysis() {
    let state = State::default();
    assert!(state.game().moves.is_empty());
    assert!(state.real_result().is_none());
    assert!(state.workspace.reviews.is_empty());
    assert!(state.candidates().is_empty());
}

#[test]
fn workspace_switch_restores_board_variations_and_result_without_losing_other_reviews() {
    let mut state = State::fixture();
    let first = state.workspace.reviews[0].key;
    state.go_to(8);
    state.explore_candidate();
    state.review.playing = false;
    let variations = state.variations().len();
    state.page = Page::Review;
    state.navigate(Page::Home);
    state.import.pgn.replace_text("1. d4 d5 2. c4 e6 *");
    state.prepare();
    state.start_review();
    let second = state.workspace.active.unwrap();
    assert_ne!(first, second);
    state.go_to(3);
    state.board_mut().flipped = true;
    state.activate_review(first);
    assert_eq!(state.ply(), 8);
    assert_eq!(state.variations().len(), variations);
    assert!(state.real_result().is_some());
    assert!(!state.flipped());
    state.activate_review(second);
    assert_eq!(state.ply(), 3);
    assert!(state.flipped());
    assert_eq!(state.game().moves.len(), 4);
    state.close_review(first);
    assert_eq!(state.workspace.active, Some(second));
    state.close_review(second);
    assert!(state.workspace.reviews.is_empty());
    assert!(state.real_result().is_none());
    assert_eq!(state.page, Page::Home);
}

#[test]
fn production_ui_has_no_demo_controls_and_session_close_is_keyboard_accessible() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    for key in ["mock-toggle", "mock-scenario", "load-demo", "open-demo"] {
        assert!(
            rt.presented(key).is_none(),
            "removed scaffold control {key}"
        );
    }
    assert!(rt.presented("close-session-1").is_some());
    tap(&mut rt, "close-session-1");
    assert!(rt.state.workspace.reviews.is_empty());
    assert_eq!(rt.state.page, Page::Home);
}

#[test]
fn session_close_requires_explicit_keyboard_activation() {
    let mut rt = runtime();
    rt.set_tab_visits_controls(true);
    for _ in 0..16 {
        rt.key(rune::KeyEvent {
            key: rune::Key::Tab,
            mods: Default::default(),
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.workspace.reviews.len(),
            1,
            "focusing an action must not close the review"
        );
        if rt
            .elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("close-session-1"))
        {
            rt.key(rune::KeyEvent {
                key: rune::Key::Text(" ".into()),
                mods: Default::default(),
            });
            rt.frame(1.0 / 60.0);
            assert!(rt.state.workspace.reviews.is_empty());
            return;
        }
    }
    panic!("session close could not be reached with Tab");
}

#[test]
fn board_navigation_is_compact_and_disables_boundary_actions() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    let elements = rt.elements();
    let bar = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("playback"))
        .unwrap();
    assert!(
        bar.rect[3] <= 36.0,
        "navigation consumes too much vertical space"
    );
    for key in ["first", "previous"] {
        let button = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap();
        assert!(!button.focusable, "boundary action {key} must be disabled");
    }
    for key in ["next", "last", "flip"] {
        let button = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap();
        assert!(button.focusable && button.label.is_some());
        assert!(button.rect[2] >= 32.0 && button.rect[3] >= 32.0);
    }
    tap(&mut rt, "last");
    assert_eq!(rt.state.ply(), rt.state.game().moves.len());
    assert!(
        !rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("next"))
            .unwrap()
            .focusable
    );
}

#[test]
fn compact_review_keeps_board_navigation_and_tools_inside_the_viewport() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    rt.set_viewport((720.0, 560.0), 1.0);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let board = rt.presented("chessboard").unwrap().0;
    assert!(board[2] >= 280.0);
    let playback = rt.presented("playback").unwrap().0;
    assert!(playback[1] + playback[3] <= 560.0);
    tap(&mut rt, "compact-review-tabs/segment1");
    assert!(rt.presented("chessboard").is_none());
    let panel = rt.presented("review-inspector").unwrap().0;
    assert!(panel[3] >= 200.0 && panel[1] + panel[3] <= 560.0);
    tap(&mut rt, "next");
    assert_eq!(rt.state.ply(), 1);
    rt.key(toggle_review_key());
    rt.frame(1.0);
    assert!(rt.presented("chessboard").is_some());
    rt.key(toggle_review_key());
    rt.frame(1.0);
    assert_eq!(rt.state.review_tab(), state::ReviewTab::Moves);
    assert!(rt.presented("review-inspector").is_some());
    tap(&mut rt, "compact-review-tabs/segment0");
    assert!(rt.presented("chessboard").is_some());
    assert_eq!(rt.state.ply(), 1);
}

#[test]
fn review_shortcuts_work_from_inspector_and_respect_dialogs() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "review-tabs/segment1");
    let key = |key| rune::KeyEvent {
        key,
        mods: Default::default(),
    };
    rt.key(key(rune::Key::Right));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.ply(),
        1,
        "arrow moves the board with a tab focused"
    );
    assert_eq!(rt.state.review_tab(), state::ReviewTab::Summary);
    tap(&mut rt, "evaluation-graph");
    rt.key(key(rune::Key::Left));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.ply(), 7, "graph focus moves exactly one position");
    rt.key(key(rune::Key::Text("f".into())));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.flipped(), "F flips while the inspector has focus");
    rt.key(key(rune::Key::Home));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.ply(), 0);
    rt.key(key(rune::Key::End));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.ply(), rt.state.game().moves.len());
    tap(&mut rt, "review-menu-trigger");
    tap(&mut rt, "review-menu-settings");
    assert!(rt.state.review.settings_open);
    let ply = rt.state.ply();
    rt.key(key(rune::Key::Left));
    rt.frame(1.0 / 60.0);
    rt.key(key(rune::Key::Text("f".into())));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.ply(), ply, "dialog retains keyboard ownership");
    assert!(rt.state.flipped());
}

#[test]
fn history_menu_and_delete_confirmation_handle_errors_and_escape() {
    let mut rt = runtime();
    rt.state.page = Page::History;
    let mut game = summary(1);
    game.white = "José".into();
    rt.state.history.items.push(game);
    rt.state.history.total = 1;
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "more-1");
    tap(&mut rt, "history-menu-delete");
    assert_eq!(rt.state.history.confirm_delete, Some(1));
    tap(&mut rt, "history-delete-confirm");
    assert!(rt.state.history.delete_error.is_some());
    assert_eq!(rt.state.history.confirm_delete, Some(1));
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(rt.state.history.confirm_delete, None);
    rt.state.request_history_delete(1);
    rt.state.history.delete_pending = true;
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    rt.frame(0.0);
    assert_eq!(
        rt.state.history.confirm_delete,
        Some(1),
        "pending deletion cannot be cancelled"
    );
}

#[test]
fn history_delete_confirmation_and_error_are_visible_at_minimum_size() {
    let mut rt = app().headless_runtime(
        (720.0, 560.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.state.page = Page::History;
    rt.state.history.items.push(summary(1));
    rt.state.history.total = 1;
    rt.state.request_history_delete(1);
    rt.invalidate();
    rt.frame(0.0);
    for key in ["history-delete-cancel", "history-delete-confirm"] {
        let (_, y) = rt.find(key).expect("confirmation action exists");
        assert!(y < 540.0, "{key} must be visible at minimum height: {y}");
    }
    tap(&mut rt, "history-delete-confirm");
    assert!(rt.state.history.delete_error.is_some());
    for key in ["history-delete-cancel", "history-delete-confirm"] {
        let (_, y) = rt.find(key).expect("confirmation action remains available");
        assert!(y < 540.0, "{key} must remain visible after an error: {y}");
    }
    tap(&mut rt, "history-delete-cancel");
    assert!(rt.state.history.confirm_delete.is_none());
}

#[test]
fn text_file_drop_accepts_extension_and_rejects_other_formats() {
    let mut state = State::default();
    state.drop_pgn_files(&["game.TXT".into()]);
    assert_eq!(
        state.import.error.as_deref(),
        Some("Serviço de importação indisponível.")
    );
    state.drop_pgn_files(&["game.pdf".into()]);
    assert!(
        state
            .import
            .error
            .as_deref()
            .is_some_and(|error| error.contains(".txt"))
    );
}

#[test]
fn analysis_glare_only_animates_while_running_and_motion_is_enabled() {
    let mut rt = runtime();
    rt.state.page = Page::Review;
    rt.state.data_mut().set_result(None);
    rt.state.data_mut().real_progress = Some((3, 17));
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("glare-strip-0").is_some(),
        "running analysis has a text sweep"
    );

    rt.state.preferences.reduced_motion = true;
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("glare-strip-0").is_none(),
        "reduced motion removes the sweep"
    );

    rt.state.preferences.reduced_motion = false;
    rt.state.data_mut().real_progress = None;
    rt.invalidate();
    rt.frame(0.0);
    assert!(
        rt.find("glare-strip-0").is_none(),
        "idle analysis has no sweep"
    );
}

#[test]
fn board_candidate_roots_match_playable_lines() {
    let mut state = State::fixture();
    for ply in 0..=state.game().moves.len() {
        state.go_to(ply);
        let expected: Vec<_> = state
            .candidates()
            .iter()
            .take(state.preferences.lines)
            .map(|line| line.moves.first().copied())
            .collect();
        assert_eq!(
            state.candidate_roots(),
            expected,
            "candidate roots at ply {ply}"
        );
    }
}

#[test]
fn plays_stockfish_and_opens_the_completed_game_for_review_at_minimum_size() {
    let mut rt = app().headless_runtime(
        (720.0, 560.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.state = State::fixture();
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "play-nav");
    tap(&mut rt, "play-color/segment1");
    tap(&mut rt, "play-start");
    assert!(rt.state.flipped());
    assert!(
        !rt.state.play_can_move(),
        "Stockfish opens when human chooses black"
    );
    tap(&mut rt, "play-resign");
    tap(&mut rt, "play-resign-confirm");
    tap(&mut rt, "play-new");
    tap(&mut rt, "play-color/segment0");
    tap(&mut rt, "play-start");
    tap(&mut rt, "square-e2");
    tap(&mut rt, "square-e4");
    assert_eq!(rt.state.play.game().expect("match").game.moves, ["e4"]);
    tap(&mut rt, "play-resign");
    tap(&mut rt, "play-resign-confirm");
    tap(&mut rt, "play-analyze");
    assert_eq!(rt.state.page, Page::Configure);
    assert_eq!(rt.state.game().moves, ["e4"]);
    assert!(rt.state.import.pgn.text.contains("[BlackElo \"1500\"]"));
    assert!(rt.find("start-review").is_some());
}

#[test]
fn play_move_list_navigates_without_overwriting_the_match_in_small_and_large_windows() {
    for size in [(720.0, 560.0), (1440.0, 1080.0)] {
        let mut rt = app().headless_runtime(
            size,
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.state = fixtures::play_scene(1);
        rt.invalidate();
        rt.frame(0.0);
        if size.0 < 1000.0 {
            tap(&mut rt, "play-panels/segment1");
        }
        tap(&mut rt, "move-2");
        assert_eq!(rt.state.play.cursor(), 2);
        assert!(!rt.state.play_can_move());
        assert_eq!(rt.state.play.game().expect("game").moves.len(), 8);
        tap(&mut rt, "play-current");
        assert_eq!(rt.state.play.cursor(), 8);
        assert!(rt.state.play_can_move());
        tap(&mut rt, "play-add");
        tap(&mut rt, "play-start");
        assert_eq!(rt.state.play.sessions.len(), 2);
        tap(&mut rt, "play-session-1");
        assert_eq!(rt.state.play.game().expect("first game").moves.len(), 8);
        tap(&mut rt, "close-play-2");
        assert_eq!(rt.state.play.sessions.len(), 1);
        assert_eq!(rt.state.play.active, Some(1));
    }
}

#[test]
fn newly_created_fifteenth_game_is_visible_in_the_scrolling_session_list() {
    let mut rt = runtime();
    rt.state = fixtures::play_scene(14);
    rt.invalidate();
    rt.frame(0.0);
    tap(&mut rt, "play-add");
    tap(&mut rt, "play-start");
    assert_eq!(rt.state.play.sessions.len(), 15);
    let (_, y) = rt.find("play-session-15").expect("new game session");
    assert!(
        (0.0..900.0).contains(&y),
        "newly selected game must scroll into view: {y}"
    );
    tap(&mut rt, "play-session-15");
    assert_eq!(rt.state.play.active, Some(15));
}

#[test]
fn play_aids_are_opt_in_and_locked_to_each_match() {
    let mut rt = runtime();
    rt.state.open_play_setup();
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(!rt.state.play.show_eval && !rt.state.play.show_feedback);
    tap(&mut rt, "play-show-eval");
    tap(&mut rt, "play-show-feedback");
    tap(&mut rt, "play-start");
    assert!(
        rt.state
            .play
            .game()
            .is_some_and(|g| g.show_eval && g.show_feedback)
    );
    assert!(rt.presented("evaluation-meter").is_some());
    assert!(rt.find("play-show-eval").is_none());
    let assisted = rt.state.play.active.expect("assisted match");
    rt.state.open_play_setup();
    assert!(!rt.state.play.show_eval && !rt.state.play.show_feedback);
    rt.state.start_play();
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.presented("evaluation-meter").is_none());
    rt.state.activate_play(assisted);
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.presented("evaluation-meter").is_some());
}

#[test]
fn normal_game_levels_set_rating_without_removing_the_slider() {
    let mut rt = runtime();
    rt.state.open_play_setup();
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    tap(&mut rt, "play-level/segment2");
    assert_eq!(rt.state.play.rating, 2500);
    assert!(rt.presented("play-rating").is_some());
    assert!(rt.presented("play-rating-label").is_some());
    tap(&mut rt, "play-level/segment0");
    assert_eq!(rt.state.play.rating, 1400);
}

#[test]
fn consulting_an_old_move_offers_a_return_to_the_live_position() {
    let mut rt = runtime();
    rt.state = fixtures::play_scene(1);
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.presented("play-history-banner").is_none());
    tap(&mut rt, "move-2");
    assert_eq!(rt.state.play.cursor(), 2);
    assert!(rt.presented("play-history-banner").is_some());
    tap(&mut rt, "play-return-live");
    assert_eq!(rt.state.play.cursor(), 8);
    assert!(rt.presented("play-history-banner").is_none());
}

#[test]
fn resigning_shows_the_result_before_analysis() {
    let mut rt = runtime();
    rt.state = fixtures::play_scene(1);
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    tap(&mut rt, "play-resign");
    tap(&mut rt, "play-resign-confirm");
    assert!(rt.presented("play-result-banner").is_some());
    assert!(rt.presented("play-analyze").is_some());
}

#[test]
fn assisted_feedback_and_retry_stay_inside_the_inspector() {
    for (width, height) in [(720.0, 560.0), (1440.0, 1080.0)] {
        let mut rt = runtime();
        rt.state = fixtures::play_scene(1);
        let game = rt.state.play.game_mut().expect("fixture match");
        game.show_feedback = true;
        game.evaluations = vec![Some(0); game.game.positions().len()];
        game.aid_error = Some("temporary failure".into());
        rt.set_viewport((width, height), 1.0);
        rt.invalidate();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        if width == 720.0 {
            tap(&mut rt, "play-panels/segment1");
        }
        for key in ["play-feedback-preliminary", "play-retry-aids"] {
            let rect = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{key} should be presented at {width}"))
                .0;
            assert!(
                rect[0] >= 0.0 && rect[0] + rect[2] <= width,
                "{key}: {rect:?}"
            );
            assert!(
                rect[1] >= 0.0 && rect[1] + rect[3] <= height,
                "{key}: {rect:?}"
            );
        }
        tap(&mut rt, "play-retry-aids");
        assert!(rt.state.play.game().expect("match").aid_error.is_none());
        assert!(rt.state.play.game().expect("match").show_feedback);
        assert!(rt.find("play-show-feedback").is_none());
    }
}

#[test]
fn play_rating_slider_fills_the_form_and_reaches_native_limits() {
    for (width, height) in [(720.0, 560.0), (1440.0, 1080.0)] {
        let mut rt = runtime();
        rt.state.open_play_setup();
        rt.set_viewport((width, height), 1.0);
        rt.invalidate();
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let rect = rt.presented("play-rating").expect("rating slider").0;
        let card = rt.presented("play-setup-card").expect("setup card").0;
        assert!(
            (rect[0] - (card[0] + 16.0)).abs() <= 1.0
                && (rect[0] + rect[2] - (card[0] + card[2] - 16.0)).abs() <= 1.0,
            "slider should fill the card content width: {rect:?} in {card:?}"
        );
        assert!(
            rt.find("play-start").is_some(),
            "the start action should be presented"
        );
        let y = rect[1] + rect[3] / 2.0;
        for (x, expected) in [(rect[0] + 1.0, 1320), (rect[0] + rect[2] - 1.0, 3190)] {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.state.play.rating, expected);
        }
    }
}

#[test]
fn special_mode_starts_a_draw_seeking_match_without_elo() {
    let mut rt = runtime();
    rt.state.open_play_setup();
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.play.setup, play::PlaySetup::Normal);
    tap(&mut rt, "play-special-modes");
    assert_eq!(rt.state.play.setup, play::PlaySetup::SpecialModes);
    assert!(rt.find("play-draw-preview").is_some());
    assert!(rt.find("play-normal-back").is_some());
    tap(&mut rt, "play-draw-preview");
    assert_eq!(rt.state.play.setup, play::PlaySetup::Draw);
    assert!(!rt.state.play.draw_show_eval && !rt.state.play.draw_show_feedback);
    assert!(
        rt.find("play-start").is_some(),
        "the mode offers a real match"
    );
    assert!(
        rt.find("play-rating-label").is_none(),
        "the preview must not offer Elo control"
    );
    assert!(rt.find("play-color").is_some());
    tap(&mut rt, "play-start");
    let game = rt.state.play.game().expect("special match starts");
    assert_eq!(game.mode, play::PlayMode::Draw);
    assert!(!game.show_eval && !game.show_feedback);
    assert!(game.game.black.contains("Busca pelo empate"));
    assert!(!game.pgn().contains("Elo"));
}

#[test]
fn draw_preview_choices_stay_demonstrative_and_preserve_the_normal_setup() {
    use crate::play::Side;
    let mut rt = runtime();
    rt.state.open_play_setup();
    rt.state.play.side = Side::Black;
    rt.state.play.show_eval = true;
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    tap(&mut rt, "play-special-modes");
    tap(&mut rt, "play-draw-preview");
    assert!(!rt.state.play.draw_show_eval && !rt.state.play.draw_show_feedback);
    tap(&mut rt, "play-show-eval");
    tap(&mut rt, "play-show-feedback");
    tap(&mut rt, "play-color/segment0");
    assert!(rt.state.play.draw_show_eval && rt.state.play.draw_show_feedback);
    assert_eq!(rt.state.play.draw_side, Side::White);
    tap(&mut rt, "play-special-back");
    tap(&mut rt, "play-normal-back");
    assert_eq!(rt.state.play.setup, play::PlaySetup::Normal);
    assert_eq!(rt.state.play.side, Side::Black, "normal color survives");
    assert!(rt.state.play.show_eval, "normal aid survives");
    assert!(!rt.state.play.show_feedback);
    // Re-entering the preview resets its own choices, not the normal ones.
    tap(&mut rt, "play-special-modes");
    tap(&mut rt, "play-draw-preview");
    assert_eq!(rt.state.play.draw_side, Side::White);
    assert!(!rt.state.play.draw_show_eval && !rt.state.play.draw_show_feedback);
    assert_eq!(rt.state.play.side, Side::Black);
    assert!(rt.state.play.show_eval);
    tap(&mut rt, "play-special-back");
    tap(&mut rt, "play-normal-back");
    assert_eq!(rt.state.play.setup, play::PlaySetup::Normal);
    rt.state.start_play();
    let game = rt.state.play.game().expect("normal match starts");
    assert_eq!(game.human, shakmaty::Color::Black);
    assert!(game.show_eval && !game.show_feedback);
}

#[test]
fn candidate_preview_follows_selection_and_stops_at_first_illegal_move() {
    let mut state = State::fixture();
    state.go_to(0);
    state.preferences.lines = 2;
    let lines = &mut state.data_mut().result_mut().unwrap().positions[0].lines;
    lines[0].pv = ["e2e4", "e7e5", "g1f3"]
        .map(|s| s.parse().unwrap())
        .to_vec();
    lines[1].pv = ["d2d4", "d7d5", "d2d3", "g1f3"]
        .map(|s| s.parse().unwrap())
        .to_vec();
    for selected in 0..2 {
        state.data_mut().selected_candidate = selected;
        let preview = state.candidate_previews();
        assert_eq!(preview.len(), 2);
        assert_eq!(preview[0].san, ["e4", "e5", "Nf3"]);
        assert_eq!(preview[1].san, ["d4", "d5"]);
    }
    state.explore_candidate();
    assert_eq!(state.variations().san(0), ["d4", "d5"]);
    assert_eq!(state.variations()[0].cursor, 0);
}

#[test]
fn pages_and_switchable_panels_have_stable_identities() {
    // Pages share one scroll container and panels share one slot, so each
    // root is keyed: switching never reuses another page's unkeyed children.
    let mut rt = runtime();
    let present = |rt: &Runtime<State>, key: &str| {
        rt.presented(key)
            .unwrap_or_else(|| panic!("{key} must be keyed and presented"))
            .0
    };
    let contains = |outer: [f32; 4], inner: [f32; 4]| {
        outer[0] <= inner[0] + 0.5
            && outer[1] <= inner[1] + 0.5
            && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
            && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
    };
    present(&rt, "import-page");
    rt.state.load_fixture();
    rt.invalidate();
    rt.frame(0.0);
    rt.state.prepare();
    rt.invalidate();
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    present(&rt, "configure-page");
    assert!(rt.presented("import-page").is_none());
    tap(&mut rt, "history-nav");
    present(&rt, "history-page");
    assert!(rt.presented("configure-page").is_none());
    tap(&mut rt, "settings-nav");
    present(&rt, "settings-page");
    present(&rt, "settings-preferences");
    for (tab, key) in [
        ("settings-tabs/segment1", "settings-analysis"),
        ("settings-tabs/segment2", "settings-shortcuts"),
        ("settings-tabs/segment3", "settings-storage"),
        ("settings-tabs/segment4", "settings-about"),
    ] {
        tap(&mut rt, tab);
        present(&rt, key);
    }
    // The About key is on the tab's root, around the update controls too.
    let about = present(&rt, "settings-about");
    let update = present(&rt, "update-check");
    assert!(contains(about, update), "settings-about keys the whole tab");
    tap(&mut rt, "settings-close");
    tap(&mut rt, "play-nav");
    present(&rt, "play-setup-page");
    tap(&mut rt, "play-special-modes");
    present(&rt, "special-modes-page");
    assert!(rt.presented("play-setup-page").is_none());
    tap(&mut rt, "play-normal-back");
    present(&rt, "play-setup-page");
    tap(&mut rt, "history-nav");
    tap(&mut rt, "session-1");
    present(&rt, "review-page");
    present(&rt, "review-inspector-header");
    present(&rt, "review-moves");
    tap(&mut rt, "review-tabs/segment1");
    present(&rt, "review-summary");
    assert!(rt.presented("review-moves").is_none());
    // The empty summary shares the same keyed root.
    rt.state.data_mut().set_result(None);
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    present(&rt, "review-page");
    present(&rt, "review-summary");
}

#[test]
fn play_page_keeps_its_identity_inside_page_body() {
    // `page-body` is keyed by the shell on whatever the page returns; the
    // match page must stay its own keyed child, like `review-page`.
    let mut rt = runtime();
    rt.state = fixtures::play_scene(2);
    rt.state.page = Page::Play;
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let rect = |rt: &Runtime<State>, key: &str| {
        rt.presented(key)
            .unwrap_or_else(|| panic!("{key} must be keyed and presented"))
            .0
    };
    let body = rect(&rt, "page-body");
    let page = rect(&rt, "play-page");
    assert!(
        body[0] <= page[0] + 0.5
            && body[1] <= page[1] + 0.5
            && page[0] + page[2] <= body[0] + body[2] + 0.5
            && page[1] + page[3] <= body[1] + body[3] + 0.5,
        "play-page sits inside page-body: {body:?} / {page:?}"
    );
    let path = |rt: &Runtime<State>, key: &str| {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .map(|e| e.path.clone())
            .unwrap_or_else(|| panic!("{key} in the element tree"))
    };
    let play_path = path(&rt, "play-page");
    assert!(
        play_path.contains("page-body/") && play_path.ends_with("play-page"),
        "play-page is a keyed descendant of page-body: {play_path}"
    );
    // Switching matches and pages keeps the same keyed root.
    let second = rt.state.play.sessions[1].key;
    rt.state.activate_play(second);
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    assert_eq!(path(&rt, "play-page"), play_path);
    tap(&mut rt, "history-nav");
    assert!(rt.presented("play-page").is_none());
    present_after_play_nav(&mut rt);
    assert_eq!(path(&rt, "play-page"), play_path);
}

fn present_after_play_nav(rt: &mut Runtime<State>) {
    let key = rt.state.play.sessions[0].key;
    rt.state.activate_play(key);
    rt.state.page = Page::Play;
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn rune_pin_and_patches_stay_consistent_and_used() {
    // Patches Rune applies upstream at this rev that enter EngineRoom's graph.
    // Moving the pin means checking upstream's `[patch.crates-io]` again.
    const PIN: &str = "ec8729ef2605a4ad771a85b986cc357e63b79d62";
    const PATCHES: [&str; 8] = [
        "accesskit_atspi_common",
        "accesskit_macos",
        "accesskit_unix",
        "accesskit_windows",
        "naga",
        "parley_engine",
        "wgpu-hal",
        "winit",
    ];
    const RUNE: &str = "https://github.com/anomalyco/rune";
    use std::collections::BTreeSet;
    use toml::{Table, Value};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &std::path::Path| -> Table {
        std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .parse()
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    };
    // Every Rune dependency of one table: name -> rev (None when missing).
    fn rune_deps(table: Option<&Value>) -> Vec<(String, Option<String>)> {
        table
            .and_then(Value::as_table)
            .into_iter()
            .flatten()
            .filter_map(|(name, spec)| {
                let spec = spec.as_table()?;
                (spec.get("git")?.as_str()?.trim_end_matches(".git") == RUNE).then(|| {
                    let rev = spec.get("rev").and_then(Value::as_str).map(str::to_owned);
                    (name.clone(), rev)
                })
            })
            .collect()
    }
    fn dependency_tables(manifest: &Table) -> Vec<&Value> {
        const KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
        let targets = manifest
            .get("target")
            .and_then(Value::as_table)
            .into_iter()
            .flat_map(|targets| targets.values().filter_map(Value::as_table));
        KINDS
            .iter()
            .filter_map(|kind| manifest.get(*kind))
            .chain(targets.flat_map(|target| KINDS.iter().filter_map(|kind| target.get(*kind))))
            .collect()
    }
    let mut manifests = vec![root.join("Cargo.toml")];
    for entry in std::fs::read_dir(root.join("crates")).expect("crates directory") {
        let path = entry.expect("crate entry").path().join("Cargo.toml");
        if path.is_file() {
            manifests.push(path);
        }
    }
    let mut users = BTreeSet::new();
    for path in &manifests {
        let manifest = read(path);
        let deps: Vec<_> = dependency_tables(&manifest)
            .into_iter()
            .flat_map(|table| rune_deps(Some(table)))
            .collect();
        for (name, rev) in &deps {
            assert_eq!(
                rev.as_deref(),
                Some(PIN),
                "{} pins {name} to the shared Rune rev",
                path.display()
            );
        }
        let names: BTreeSet<_> = deps.iter().map(|(name, _)| name.as_str()).collect();
        if !names.is_empty() {
            assert_eq!(
                names,
                BTreeSet::from(["rune", "rune-kit", "rune-theme-opencode"]),
                "{} uses Rune, rune-kit and rune-theme-opencode together",
                path.display()
            );
            users.insert(path.strip_prefix(root).unwrap().to_owned());
        }
    }
    assert!(
        users.contains(std::path::Path::new("Cargo.toml"))
            && users.contains(std::path::Path::new("crates/engineroom-ui/Cargo.toml")),
        "the app and engineroom-ui depend on Rune: {users:?}"
    );
    let manifest = read(&root.join("Cargo.toml"));
    let patches = rune_deps(
        manifest
            .get("patch")
            .and_then(|patch| patch.get("crates-io")),
    );
    for (name, rev) in &patches {
        assert_eq!(
            rev.as_deref(),
            Some(PIN),
            "patch {name} uses the shared rev"
        );
    }
    let names: BTreeSet<_> = patches.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        BTreeSet::from(PATCHES),
        "active Rune patches at {PIN}"
    );
    let lock = read(&root.join("Cargo.lock"));
    assert!(
        lock.get("patch")
            .and_then(|patch| patch.get("unused"))
            .is_none(),
        "a [patch.crates-io] entry is not in the crate graph; drop it or enable its feature"
    );
    let source = format!("git+{RUNE}?rev={PIN}#{PIN}");
    let locked: BTreeSet<_> = lock["package"]
        .as_array()
        .expect("locked packages")
        .iter()
        .filter(|package| package.get("source").and_then(Value::as_str) == Some(&source))
        .filter_map(|package| package.get("name")?.as_str())
        .collect();
    for name in PATCHES
        .iter()
        .chain(&["rune", "rune-kit", "rune-theme-opencode"])
    {
        assert!(locked.contains(name), "{name} resolves to Rune at {PIN}");
    }
}

#[test]
fn long_move_list_builds_a_window_and_reveals_the_current_move() {
    let mut rt = runtime();
    rt.state = State::fixture_with(&fixtures::long_pgn(480));
    rt.state.page = Page::Review;
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    let cells = |rt: &Runtime<State>| {
        rt.elements()
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .and_then(|k| k.strip_prefix("move-"))
                    .is_some_and(|n| n.parse::<usize>().is_ok())
            })
            .count()
    };
    assert!(rt.find("move-1").is_some());
    assert!(cells(&rt) < 200, "480 moves, {} built", cells(&rt));
    // The keyboard reaches the last move and reveals its row.
    rt.key(rune::KeyEvent {
        key: rune::Key::End,
        mods: Default::default(),
    });
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.ply(), 480);
    let last = rt.find("move-480").expect("the current move is built");
    assert!(rt.presented("move-480").is_some(), "{last:?} is on screen");
    assert!(
        rt.find("move-1").is_none(),
        "the start scrolled out of the window"
    );
    assert!(cells(&rt) < 200);
    // Back home: the first move is revealed again.
    rt.key(rune::KeyEvent {
        key: rune::Key::Home,
        mods: Default::default(),
    });
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.ply(), 0);
    assert!(rt.find("move-1").is_some());
}

#[test]
fn move_index_reuses_navigation_and_invalidates_on_branch() {
    use crate::components::review::{move_index, move_row_key};
    let mut state = State::fixture();
    let initial = move_index(&state);
    state.go_to(3);
    assert!(std::rc::Rc::ptr_eq(&initial, &move_index(&state)));
    assert_eq!(move_row_key(&state, 4).as_deref(), Some("move-row-3"));
    state.explore_candidate();
    assert!(!std::rc::Rc::ptr_eq(&initial, &move_index(&state)));
    assert_eq!(move_row_key(&state, 4).as_deref(), Some("move-row-4"));
    assert_eq!(move_row_key(&state, 0), None);
    assert_eq!(move_row_key(&state, usize::MAX), None);
}

#[test]
fn move_rows_cover_every_ply_once_around_branches() {
    let end = State::fixture().game().moves.len();
    // A branch at the start, after a white move (splitting its row), after a
    // black move and at the last move.
    for roots in [vec![0], vec![3], vec![4], vec![end], vec![0, 3, 4, end]] {
        let mut state = State::fixture();
        for &root in &roots {
            state.go_to(root);
            state.explore_candidate();
        }
        let index = crate::components::review::move_index(&state);
        let rows = index.rows();
        assert!(std::rc::Rc::ptr_eq(
            &index,
            &crate::components::review::move_index(&state)
        ));
        let mut covered = Vec::new();
        for row in rows {
            if let crate::components::review::MoveRow::Line { start, len, .. } = *row {
                covered.extend(start + 1..=start + len);
            }
        }
        assert_eq!(covered, (1..=end).collect::<Vec<_>>(), "{roots:?}");
        let mut keys: Vec<_> = rows.iter().map(|row| row.key()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), rows.len(), "unique row keys for {roots:?}");
        for i in 0..state.variations().len() {
            let branch =
                crate::components::review::MoveRow::Branches(state.variations()[i].root_ply);
            assert!(rows.contains(&branch), "{roots:?}");
        }
        for ply in 1..=end {
            let key = crate::components::review::move_row_key(&state, ply).expect("row");
            let expected = rows
                .iter()
                .find(|row| {
                    matches!(**row,
                crate::components::review::MoveRow::Line { start, len, .. }
                    if start < ply && ply <= start + len)
                })
                .unwrap();
            assert_eq!(key, expected.key());
        }
    }
}

#[test]
fn entering_a_variation_late_in_a_long_game_reveals_its_move() {
    let mut rt = runtime();
    rt.state = State::fixture_with(&fixtures::long_pgn(480));
    rt.state.page = Page::Review;
    rt.invalidate();
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    rt.state.go_to(400);
    rt.state.explore_candidate();
    rt.invalidate();
    // A keyboard step inside the variation runs the reveal from the top of the list.
    rt.key(rune::KeyEvent {
        key: rune::Key::Right,
        mods: Default::default(),
    });
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let (i, cursor) = rt
        .state
        .data()
        .visible_variation_cursor()
        .expect("still inside the variation");
    let key = format!("variation-{i}-move-{cursor}");
    let viewport = rt.presented("move-list").expect("move list").0;
    let cell = rt
        .presented(&key)
        .unwrap_or_else(|| panic!("{key} is built"))
        .0;
    assert!(
        cell[1] >= viewport[1] - 1.0 && cell[1] + cell[3] <= viewport[1] + viewport[3] + 1.0,
        "{key} {cell:?} lies within the move list {viewport:?}"
    );
}

#[test]
fn puzzle_shortcuts_survive_the_pressed_button_leaving() {
    let mut rt = runtime();
    rt.state.page = Page::Puzzles;
    rt.state.puzzles = crate::puzzles::Training::fixture();
    rt.frame(1.0 / 60.0);
    let key = |text: &str| rune::KeyEvent {
        key: rune::Key::Text(text.into()),
        mods: Default::default(),
    };
    tap(&mut rt, "puzzle-adaptive");
    rt.key(key("h"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.puzzles.round.hint, 1, "focus left with the button");
    tap(&mut rt, "puzzle-reveal");
    assert!(rt.state.puzzles.round.done());
    rt.key(key("f"));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.puzzles.round.flipped);
    // Enter brings the next puzzle, and then must not reach another control.
    let press = |rt: &mut Runtime<State>, key| {
        rt.key(rune::KeyEvent {
            key,
            mods: Default::default(),
        });
        for _ in 0..40 {
            rt.frame(1.0 / 60.0);
        }
    };
    press(&mut rt, rune::Key::Enter);
    assert!(
        !rt.state.puzzles.round.done(),
        "Enter brings the next puzzle"
    );
    let tries = rt.state.puzzles.score.tries;
    press(&mut rt, rune::Key::Enter);
    assert_eq!(rt.state.puzzles.score.tries, tries);
    assert!(!rt.state.puzzles.auto_next);
    rt.state.puzzles.round.flipped = false;
    // Commands stay with their page and leave modified keys alone.
    let mut ctrl = key("f");
    ctrl.mods.ctrl = true;
    rt.key(ctrl);
    assert!(!rt.state.puzzles.round.flipped);
    rt.state.page = Page::Settings;
    rt.frame(1.0 / 60.0);
    rt.key(key("f"));
    assert!(!rt.state.puzzles.round.flipped);
}

#[test]
fn the_better_move_is_shown_once_and_returns_to_the_mistake() {
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    tap(&mut rt, "move-8");
    let (best, san) = rt
        .state
        .better_move(8)
        .expect("a mistake has a better move");
    tap(&mut rt, "show-better");
    let line = rt.state.active_variation().expect("better line");
    assert_eq!(rt.state.ply(), 7, "the line starts before the mistake");
    assert_eq!(rt.state.variations().node(line, 1).played, Some(best));
    assert_eq!(rt.state.variations().san(line)[0], san);
    assert_eq!(rt.state.variations()[line].cursor, 1);
    assert!(!rt.state.review.playing);
    tap(&mut rt, "card-return");
    assert_eq!(rt.state.ply(), 8, "back on the mistake, not before it");
    assert!(rt.state.active_variation().is_none());
    tap(&mut rt, "show-better");
    assert_eq!(rt.state.variations().len(), 1, "the line is reused");
    tap(&mut rt, "return-mainline");
    assert_eq!(rt.state.ply(), 8);
}

#[test]
fn mistakes_and_quality_counts_lead_to_their_moves() {
    use engineroom_backend::review::types::FocusSide;
    let mut rt = runtime();
    tap(&mut rt, "session-1");
    rt.state.choose_player(FocusSide::Black);
    rt.invalidate();
    rt.frame(0.0);
    for ply in [8, 16, 8] {
        tap(&mut rt, "next-mistake");
        assert_eq!(rt.state.ply(), ply, "mistakes start over at the end");
    }
    tap(&mut rt, "review-tabs/segment1");
    // Blunders are the last category; only White has one.
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("quality-6-b") && !e.focusable)
    );
    tap(&mut rt, "quality-6-w");
    assert_eq!(rt.state.ply(), 11);
    assert_eq!(rt.state.review_tab(), state::ReviewTab::Moves);
}

#[test]
fn a_finished_analysis_opens_its_summary_unless_a_position_is_open() {
    use engineroom_backend::review::types::{Envelope, Event};
    for (ply, tab) in [(0, state::ReviewTab::Summary), (3, state::ReviewTab::Moves)] {
        let mut state = State::fixture();
        let result = state.real_result().clone().expect("fixture result");
        let data = state.data_mut();
        data.set_result(None);
        data.ply = ply;
        data.session.open("done".into());
        let key = state.workspace.active.expect("review");
        let entry = state.review_mut_by_key(key).expect("entry");
        entry.apply_envelope(Envelope {
            session_id: "done".into(),
            sequence: 1,
            request_id: None,
            event: Event::Completed { result },
        });
        assert_eq!(state.review_tab(), tab, "from ply {ply}");
    }
}

#[test]
fn sessions_saved_on_the_former_analysis_tab_open_on_moves() {
    let tab: state::ReviewTab = serde_json::from_str("\"Analysis\"").expect("known tab");
    assert_eq!(tab, state::ReviewTab::Moves);
    assert_eq!(serde_json::to_string(&tab).expect("tab"), "\"Moves\"");
}

#[test]
fn the_puzzle_hub_opens_records_and_a_theme() {
    let mut rt = runtime();
    rt.state.puzzles = puzzles::Training::fixture_with_progress();
    rt.state.page = Page::Puzzles;
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("puzzle-curve").is_some() && rt.find("puzzle-records-list").is_none());
    tap(&mut rt, "puzzle-records");
    assert!(rt.find("puzzle-records-list").is_some());
    tap(&mut rt, "puzzle-records");
    tap(&mut rt, "topic-pin");
    assert_eq!(rt.state.puzzles.mode, puzzles::Mode::Topic);
    assert_eq!(rt.state.puzzles.topic, Some("pin"));
}

#[test]
fn return_analyses_the_selected_game_and_only_selects_another() {
    let mut rt = runtime();
    fixtures::chess_listing(&mut rt.state);
    rt.invalidate();
    rt.frame(0.0);
    let enter = |rt: &mut Runtime<State>| {
        rt.key(rune::KeyEvent {
            key: rune::Key::Enter,
            mods: Default::default(),
        });
        rt.frame(1.0 / 60.0);
    };
    tap(&mut rt, "chess-game-2");
    assert_eq!(rt.state.import.chess.selected, Some(2));
    assert_eq!(rt.state.page, Page::Home);
    rt.state.import.chess.select(0);
    rt.invalidate();
    rt.frame(0.0);
    enter(&mut rt);
    assert_eq!(
        rt.state.page,
        Page::Home,
        "the focused row was not selected"
    );
    assert_eq!(rt.state.import.chess.selected, Some(2));
    enter(&mut rt);
    assert_eq!(rt.state.page, Page::Review);
    assert_eq!(rt.state.game().black, "Torre-Quieta");
}

#[test]
fn an_invalid_game_is_reported_once_until_it_changes() {
    let mut rt = runtime();
    rt.state.navigate(Page::Home);
    rt.state.import.pgn.replace_text("1. e4 e5 2. Invalid");
    rt.invalidate();
    tap(&mut rt, "start-review");
    assert!(rt.state.import.error.is_some());
    // The button is off now: pressing it does not touch the message.
    rt.state.import.error = Some("lido".into());
    rt.invalidate();
    rt.frame(0.0);
    let (x, y) = rt
        .presented("start-review")
        .map(|([x, y, w, h], _)| (x + w / 2.0, y + h / 2.0))
        .expect("start button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    assert_eq!(rt.state.import.error.as_deref(), Some("lido"));
}

#[test]
fn a_first_chesscom_search_has_a_single_way_out() {
    let mut rt = runtime();
    rt.state.navigate(Page::Home);
    rt.state.import.chess.searched_username = "jogador".into();
    rt.state.import.chess.loading = true;
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.presented("chess-cancel").is_some());
    assert!(rt.presented("chess-forget").is_none());
}

#[test]
fn a_failed_annotation_preview_offers_a_way_on() {
    use crate::features::export::{PolicyChoice, PreviewStatus};
    let mut rt = runtime();
    rt.state = fixtures::preview_scene(PolicyChoice::Coach, PreviewStatus::Error);
    rt.state.export_select_policy(PolicyChoice::Coach);
    rt.invalidate();
    let before = rt.state.preview().expect("preview").error.clone();
    tap(&mut rt, "preview-retry");
    // Without a backend the new request fails too, with its own reason.
    assert_ne!(rt.state.preview().expect("preview").error, before);
    rt.state = fixtures::preview_scene(PolicyChoice::Custom, PreviewStatus::Error);
    rt.invalidate();
    tap(&mut rt, "preview-script");
    assert!(rt.state.preview().is_none());
    assert!(rt.state.review.export_open);
}

#[test]
fn settings_sections_search_and_close_at_both_widths() {
    for size in [(720., 560.), (1220., 900.)] {
        let mut rt = runtime();
        let origin = rt.state.page;
        rt.set_viewport(size, 1.);
        rt.state.open_settings();
        rt.invalidate();
        for (idx, key) in ["preferences", "analysis", "shortcuts", "storage", "about"]
            .iter()
            .enumerate()
        {
            tap(&mut rt, &format!("settings-tabs/segment{idx}"));
            assert!(
                rt.presented(&format!("settings-{key}")).is_some(),
                "{size:?} {key}"
            );
            if *key == "shortcuts" {
                rt.state.shortcut_filter.replace_text("zzzzzz");
                rt.invalidate();
                rt.frame(0.);
                assert!(rt.presented("shortcut-empty").is_some());
                let clear = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.label.as_deref() == Some("Limpar busca"))
                    .expect("search clear action");
                let [x, y, w, h] = clear.rect;
                rt.pointer_down(x + w / 2., y + h / 2.);
                rt.pointer_up(x + w / 2., y + h / 2.);
                for _ in 0..60 {
                    rt.frame(1. / 60.);
                }
                assert!(rt.state.shortcut_filter.text.is_empty());
                assert!(rt.presented("shortcut-empty").is_none());
                rt.state.shortcut_filter.replace_text("Esc");
                rt.invalidate();
                rt.frame(0.);
                assert!(rt.presented("shortcut-empty").is_none());
            }
        }
        tap(&mut rt, "settings-close");
        assert_eq!(rt.state.page, origin);
    }
}
