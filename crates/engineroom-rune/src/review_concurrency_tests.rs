use super::Page;
use engineroom_backend::review::types::{Envelope, Event, Progress};

fn progress_envelope(session: &str, sequence: u64, completed: usize) -> Envelope {
    Envelope {
        session_id: session.into(),
        sequence,
        request_id: None,
        event: Event::Progress {
            progress: Progress {
                stage: "analysis".into(),
                completed,
                total: 10,
                current_ply: completed,
                phase: None,
                cached_positions: 0,
                engine_positions: completed,
                remaining_budget_ms: None,
                update: None,
            },
        },
    }
}

#[test]
fn background_sessions_receive_events_without_changing_visible_workspace() {
    let mut state = crate::fixtures::workspace_scene();
    let first = state.workspace.active.expect("fixture has a workspace");
    state.data_mut().session.open("first".into());
    state.data_mut().real_progress = Some((0, 10));
    state.navigate(Page::Home);
    let config = state.workspace.reviews[0].config.clone();
    state.data_mut().session = Default::default();
    state.register_review(config);
    let second = state.workspace.active.expect("second workspace exists");
    state.data_mut().session.open("second".into());
    state.data_mut().real_progress = Some((1, 10));
    state.page = Page::Review;
    assert!(state.apply_review_envelope(progress_envelope("first", 1, 4)));
    assert_eq!(state.workspace.active, Some(second));
    assert_eq!(state.real_progress(), Some((1, 10)));
    state.activate_review(first);
    assert_eq!(state.data().session.id(), Some("first"));
    assert_eq!(state.real_progress(), Some((4, 10)));
    state.activate_review(second);
    assert_eq!(state.data().session.id(), Some("second"));
    assert_eq!(state.real_progress(), Some((1, 10)));
}

#[test]
fn events_on_home_update_snapshot_and_keep_sequence_order() {
    let mut state = crate::fixtures::workspace_scene();
    let key = state.workspace.active.expect("fixture has a workspace");
    state.data_mut().session.open("background".into());
    state.navigate(Page::Home);
    assert!(state.apply_review_envelope(progress_envelope("background", 2, 6)));
    assert!(state.apply_review_envelope(progress_envelope("background", 1, 2)));
    assert_eq!(state.page, Page::Home);
    assert!(state.workspace.active.is_none());
    state.activate_review(key);
    assert_eq!(state.real_progress(), Some((6, 10)));
}

#[test]
fn review_promotion_survives_switching_sessions_and_settings() {
    let mut state = crate::fixtures::workspace_scene();
    let first = state.workspace.active.expect("review");
    state.board_mut().promotion = Some((8, 0));
    state.board_mut().selected_square = Some(8);
    state.navigate(Page::Settings);
    state.navigate(Page::Review);
    assert_eq!(state.promotion_pending(), Some((8, 0)));
    state.navigate(Page::Home);
    state.activate_review(first);
    assert_eq!(state.promotion_pending(), Some((8, 0)));
    assert_eq!(state.selected_square(), Some(8));
}
