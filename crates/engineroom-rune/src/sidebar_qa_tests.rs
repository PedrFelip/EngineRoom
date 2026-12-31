//! Keyboard, focus and data-loss checks of the sidebar and its sessions.
use super::*;
use rune::{Key, KeyEvent, Mods, Runtime};
use session_style::{SessionColor, SessionKey};

fn runtime(state: State, size: (f32, f32)) -> Runtime<State> {
    let mut rt = tests::runtime();
    rt.set_viewport(size, 1.0);
    rt.set_tab_visits_controls(true);
    rt.state = state;
    rt.invalidate();
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn press(rt: &mut Runtime<State>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn letter(rt: &mut Runtime<State>, text: &str) {
    press(rt, Key::Text(text.into()));
}

fn command(letter: char) -> KeyEvent {
    KeyEvent {
        key: Key::Command(letter),
        mods: Mods {
            ctrl: true,
            cmd: true,
            ..Mods::default()
        },
    }
}

fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..60 {
        if focused(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab);
    }
    panic!("{key} is out of Tab's reach");
}

const WIDE: (f32, f32) = (1220.0, 900.0);

#[test]
fn arrows_move_focus_without_opening_what_they_pass() {
    let mut rt = runtime(fixtures::workspace_scene(), WIDE);
    tap(&mut rt, "start-nav");
    for expected in ["play-nav", "home-nav", "puzzles-nav", "history-nav"] {
        press(&mut rt, Key::Down);
        assert_eq!(focused(&rt).as_deref(), Some(expected));
        assert_eq!(rt.state.page, Page::Start);
    }
    press(&mut rt, Key::Home);
    assert_eq!(focused(&rt).as_deref(), Some("search-nav"));
    assert!(!rt.state.palette.open);
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.page, Page::History, "Enter opens the focused row");

    // Tab reaches the sessions, and arrows walk them.
    let rows: Vec<String> = rt
        .state
        .session_groups()
        .iter()
        .flat_map(|group| &group.entries)
        .map(|key| format!("session-{key}"))
        .collect();
    assert!(rows.len() > 1);
    tab_to(&mut rt, &rows[0]);
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(rows[1].clone()));
    assert_eq!(rt.state.page, Page::History);
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.page, Page::Review);
    assert_eq!(
        rt.state
            .workspace
            .active
            .map(|key| format!("session-{key}")),
        Some(rows[1].clone())
    );
}

#[test]
fn letters_keep_the_shortcuts_of_the_page() {
    let mut rt = runtime(fixtures::workspace_scene(), WIDE);
    let key = rt.state.workspace.reviews[0].key;
    tap(&mut rt, &format!("session-{key}"));
    for text in ["j", "r", "p", "h", "i"] {
        letter(&mut rt, text);
        assert_eq!(rt.state.page, Page::Review, "{text}");
        assert_eq!(rt.state.workspace.active, Some(key), "{text}");
    }
    let flipped = rt.state.flipped();
    letter(&mut rt, "f");
    assert_ne!(rt.state.flipped(), flipped);

    // H belongs to the puzzle, not to Histórico.
    let mut rt = runtime(State::fixture(), WIDE);
    rt.state.navigate(Page::Puzzles);
    rt.state.puzzles = puzzles::Training::fixture();
    rt.state.puzzles.open_adaptive();
    rt.invalidate();
    settle(&mut rt);
    tab_to(&mut rt, "puzzles-nav");
    letter(&mut rt, "h");
    assert_eq!(rt.state.puzzles.round.hint, 1);
    assert_eq!(focused(&rt).as_deref(), Some("puzzles-nav"));
}

#[test]
fn an_unfinished_match_asks_before_closing() {
    let mut rt = runtime(fixtures::play_scene(3), WIDE);
    let keys: Vec<u64> = rt.state.play.sessions.iter().map(|e| e.key).collect();
    for entry in keys.iter() {
        assert!(rt.state.session_unfinished(SessionKey::Play(*entry)));
    }
    let close = format!("close-play-{}", keys[1]);
    tab_to(&mut rt, &close);
    letter(&mut rt, " ");
    assert!(rt.presented("close-session-confirm").is_some());
    assert_eq!(focused(&rt).as_deref(), Some("close-session-cancel"));
    // The page behind hears nothing.
    let flipped = rt.state.flipped();
    letter(&mut rt, "f");
    assert_eq!(rt.state.flipped(), flipped);
    for key in [Key::Enter, Key::Escape] {
        press(&mut rt, key);
        assert_eq!(rt.state.sessions.closing, None);
        assert_eq!(rt.state.play.sessions.len(), 3);
        assert_eq!(focused(&rt), Some(close.clone()));
        letter(&mut rt, " ");
    }
    tab_to(&mut rt, "close-session-confirm");
    press(&mut rt, Key::Enter);
    assert!(rt.state.play.sessions.iter().all(|e| e.key != keys[1]));
    assert_eq!(rt.state.sessions.closing, None);
    let row = focused(&rt).expect("focus stays in the list");
    assert!(row.starts_with("play-session-"), "{row}");
}

#[test]
fn an_analysis_asks_and_a_finished_review_closes_at_once() {
    let mut rt = runtime(fixtures::workspace_scene(), WIDE);
    let running = rt.state.workspace.reviews[1].key;
    assert!(rt.state.workspace.reviews[1].progress().is_some());
    let count = rt.state.workspace.reviews.len();
    tap(&mut rt, &format!("close-session-{running}"));
    assert_eq!(rt.state.workspace.reviews.len(), count);
    tap(&mut rt, "close-session-confirm");
    assert_eq!(rt.state.workspace.reviews.len(), count - 1);

    let mut rt = runtime(State::fixture(), WIDE);
    let done = rt.state.workspace.reviews[0].key;
    assert!(!rt.state.session_unfinished(SessionKey::Review(done)));
    tap(&mut rt, &format!("close-session-{done}"));
    assert!(rt.state.workspace.reviews.is_empty());
}

#[test]
fn closing_a_match_in_the_middle_shows_its_neighbour() {
    let mut s = fixtures::play_scene(4);
    let keys: Vec<u64> = s.play.sessions.iter().map(|entry| entry.key).collect();
    s.activate_play(keys[1]);
    s.close_play(keys[1]);
    assert_eq!(s.play.active, Some(keys[2]));
    s.activate_play(keys[3]);
    s.close_play(keys[3]);
    assert_eq!(s.play.active, Some(keys[2]), "the last one steps back");
}

#[test]
fn a_new_folder_is_named_and_saved_from_the_keyboard() {
    let mut rt = runtime(State::fixture(), WIDE);
    rt.secondary_down(40.0, 700.0);
    rt.secondary_up(40.0, 700.0);
    settle(&mut rt);
    tap(&mut rt, "sidebar-menu-item0");
    assert_eq!(focused(&rt).as_deref(), Some("input"), "the name is ready");
    for _ in 0..81 {
        rt.key(KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods::default(),
        });
    }
    settle(&mut rt);
    assert!(rt.presented("folder-name-limit").is_some());
    press(&mut rt, Key::Enter);
    assert!(rt.state.sessions.folder_editor.is_some());
    press(&mut rt, Key::Backspace);
    assert!(rt.presented("folder-name-limit").is_none());
    press(&mut rt, Key::Enter);
    assert!(rt.state.sessions.folder_editor.is_none());
    assert_eq!(rt.state.preferences.sessions.folders[0].name.len(), 80);
}

#[test]
fn destinations_stay_in_view_beside_many_sessions() {
    let mut rt = runtime(fixtures::play_scene(15), (720.0, 560.0));
    let shown = |rt: &Runtime<State>| {
        let active = rt.state.play.active.unwrap();
        let mut bottom = 0.0;
        for key in ["search-nav", "start-nav", "history-nav"] {
            let [_, y, _, h] = rt.presented(key).expect(key).0;
            assert!(y >= bottom && y + h <= 560.0, "{key}");
            bottom = y + h;
        }
        let [_, y, _, h] = rt.presented(&format!("play-session-{active}")).unwrap().0;
        assert!(y >= bottom && y + h <= 512.0, "the active match shows too");
    };
    shown(&rt);
    tap(&mut rt, "settings-nav");
    press(&mut rt, Key::Escape);
    shown(&rt);
}

#[test]
fn held_commands_toggle_once() {
    let mut rt = runtime(State::fixture(), WIDE);
    for (letter, on) in [
        ('k', (|s: &State| s.palette.open) as fn(&State) -> bool),
        ('b', |s: &State| !s.sidebar.is_open()),
    ] {
        rt.key(command(letter));
        settle(&mut rt);
        assert!(on(&rt.state));
        for _ in 0..3 {
            rt.repeat_key(command(letter));
            settle(&mut rt);
            assert!(on(&rt.state), "{letter} held");
        }
        rt.key(command(letter));
        settle(&mut rt);
        assert!(!on(&rt.state), "{letter} again");
    }
}

#[test]
fn collapsing_the_sidebar_moves_focus_to_its_button_only_from_inside() {
    let mut s = fixtures::workspace_scene();
    let key = s.workspace.reviews[0].key;
    fixtures::file_session(&mut s, key, SessionColor::Blue);
    let mut rt = runtime(s, WIDE);
    tap(&mut rt, &format!("session-{key}"));
    for open in [false, true] {
        rt.key(command('b'));
        settle(&mut rt);
        assert_eq!(rt.state.sidebar.is_open(), open);
        assert_eq!(focused(&rt).as_deref(), Some("sidebar-toggle"));
    }
    tap(&mut rt, "next");
    let before = focused(&rt);
    rt.key(command('b'));
    settle(&mut rt);
    assert_eq!(focused(&rt), before);
}

#[test]
fn home_and_end_take_the_divider_to_its_limits() {
    let mut rt = runtime(State::fixture(), WIDE);
    tab_to(&mut rt, "sidebar-grip");
    press(&mut rt, Key::End);
    assert_eq!(rt.state.sidebar.width(), rt.state.sidebar.max_width());
    press(&mut rt, Key::Home);
    assert_eq!(rt.state.sidebar.width(), rt.state.sidebar.min_width());
}
