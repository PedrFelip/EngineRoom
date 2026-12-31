//! Puzzle effects of the application state: the link between the training
//! session and the backend.
use super::State;
use crate::state::Page;
use engineroom_backend::runtime::PuzzleEvent;

impl State {
    /// The start page shows today's puzzle and goal.
    fn puzzles_visible(&self) -> bool {
        matches!(self.page, Page::Puzzles | Page::Start)
    }
    /// Hands the backend to the training session the first time it is on
    /// screen. Start-up creates the backend in the background, so until then
    /// the page keeps its loading message.
    pub(crate) fn connect_puzzles(&mut self) -> bool {
        if self.puzzles.started() {
            return self.page == Page::Puzzles && self.puzzles.refresh_starter();
        }
        if !self.puzzles_visible() {
            return false;
        }
        if let Some(bridge) = &self.bridge {
            self.puzzles
                .start(bridge.handle(), self.startup.wake.clone());
            return true;
        }
        self.bridge_error
            .as_ref()
            .is_some_and(|error| self.puzzles.unavailable(error))
    }
    pub fn retry_puzzle_library(&mut self) {
        self.puzzles.retry_library();
    }
    /// Applies one puzzle result. Returns whether it is on screen.
    pub(super) fn apply_puzzle_event(&mut self, event: PuzzleEvent) -> bool {
        self.puzzles.apply(event);
        self.puzzles_visible()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bridge::Bridge, puzzles::Training};
    use std::{path::Path, time::Duration};

    fn session(dir: &Path) -> State {
        // The packaged selection was checked today, so nothing is downloaded.
        std::fs::write(dir.join("puzzles.checked"), []).unwrap();
        let mut state = State::fixture();
        state.puzzles = Training::default();
        state.page = Page::Puzzles;
        state.bridge = Some(Bridge::with_data_dir(dir.to_path_buf()));
        assert!(state.connect_puzzles());
        assert!(!state.connect_puzzles(), "connects only once");
        state
    }
    fn wait(state: &mut State, what: &str, done: impl Fn(&Training) -> bool) {
        for _ in 0..3000 {
            state.poll_bridge();
            if done(&state.puzzles) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out: {what}; status {:?}", state.puzzles.status);
    }
    fn ready(t: &Training) -> bool {
        !t.busy() && !t.waiting() && t.overview.is_some() && t.round.current.is_some()
    }

    #[test]
    fn a_repaired_library_can_be_loaded_without_restarting() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("puzzle-progress.sqlite3");
        std::fs::write(&db, b"invalid database").unwrap();
        let mut state = session(dir.path());
        wait(&mut state, "failed load", Training::unread);
        assert!(state.puzzles.status.contains("biblioteca"));
        std::fs::remove_file(db).unwrap();
        state.retry_puzzle_library();
        assert!(!state.puzzles.unread());
        wait(&mut state, "retry", ready);
        assert!(state.puzzles.status.is_empty());
    }

    #[test]
    fn automatic_update_preserves_a_failed_goal_read_until_retry() {
        let dir = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(dir.path().join("puzzle-progress.sqlite3")).unwrap();
        db.execute_batch(
            "CREATE TABLE goal(id INTEGER PRIMARY KEY, solves INTEGER NOT NULL);
            INSERT INTO goal VALUES(1, 'corrompido');",
        )
        .unwrap();
        let mut state = session(dir.path());
        wait(&mut state, "failed goal", Training::unread);
        assert!(state.connect_puzzles());
        wait(&mut state, "automatic update", |t| !t.importing());
        assert!(state.puzzles.unread());
        assert!(state.puzzles.status.contains("progresso"));
        assert!(state.puzzles.total > 0);
        db.execute("DELETE FROM goal", []).unwrap();
        state.retry_puzzle_library();
        wait(&mut state, "repaired goal", ready);
        assert!(state.puzzles.status.is_empty());
    }

    #[test]
    fn a_session_loads_saves_and_resumes_through_the_backend() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = session(dir.path());
        wait(&mut state, "first load", ready);
        assert_eq!(
            (state.puzzles.total, state.puzzles.starter),
            (100_000, true)
        );
        let id = state.puzzles.round.current.as_ref().unwrap().id.clone();
        state.puzzles.reveal();
        state.puzzles.set_goal(20);
        assert!(state.puzzles.waiting());
        let score = state.puzzles.score;
        // Closing the app right away must not lose the attempt or the goal.
        drop(state);

        let mut state = session(dir.path());
        wait(&mut state, "second load", ready);
        assert_eq!(state.puzzles.score.rating, score.rating);
        assert_eq!(state.puzzles.score.tries, 1);
        assert_eq!(state.puzzles.overview.as_ref().unwrap().goal, 20);
        state.puzzles.show_history(0);
        wait(&mut state, "history", |t| !t.loading_history());
        assert_eq!(state.puzzles.history[0].id, id);
        assert_eq!(state.puzzles.history[0].outcome, "Solução");
    }

    #[test]
    fn the_window_loop_connects_loads_and_advances() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("puzzles.checked"), []).unwrap();
        let mut rt = crate::tests::runtime();
        rt.state.puzzles = Training::default();
        rt.state.page = Page::Puzzles;
        rt.state.bridge = Some(Bridge::with_data_dir(dir.path().to_path_buf()));
        let mut run = |what: &str, act: fn(&mut Training), done: &dyn Fn(&Training) -> bool| {
            act(&mut rt.state.puzzles);
            for _ in 0..3000 {
                rt.frame(1.0 / 60.0);
                if done(&rt.state.puzzles) {
                    return rt.state.puzzles.round.current.as_ref().unwrap().id.clone();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("timed out: {what}");
        };
        let first = run("load", |_| {}, &ready);
        let next = run(
            "next",
            |t| {
                t.open_adaptive();
                t.reveal();
                t.open_adaptive();
            },
            &|t| ready(t) && !t.round.done(),
        );
        assert_ne!(first, next);
    }

    #[test]
    fn progress_is_read_again_after_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = session(dir.path());
        wait(&mut state, "load", ready);
        assert_eq!(state.puzzles.overview.as_ref().unwrap().progress.days, 0);
        state.puzzles.reveal();
        wait(&mut state, "overview", |t| {
            t.overview.as_ref().is_some_and(|o| o.progress.days == 1)
        });
    }

    #[test]
    fn the_page_waits_for_the_backend_and_shows_its_failure() {
        let mut state = State::fixture();
        state.puzzles = Training::default();
        state.page = Page::Puzzles;
        state.bridge = None;
        state.bridge_error = None;
        assert!(!state.connect_puzzles());
        state.bridge_error = Some("sem dados".into());
        assert!(state.connect_puzzles());
        assert_eq!(state.puzzles.status, "sem dados");
        assert!(!state.connect_puzzles(), "no redraw for the same message");
    }

    #[test]
    fn the_start_page_reads_today_without_updating_the_library() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("puzzles.checked"), []).unwrap();
        let mut state = State::fixture();
        state.puzzles = Training::default();
        state.page = Page::Start;
        state.bridge = Some(Bridge::with_data_dir(dir.path().to_path_buf()));
        assert!(state.connect_puzzles());
        wait(&mut state, "today", |t| t.overview.is_some());
        assert!(!state.connect_puzzles());
        assert!(!state.puzzles.importing());
        state.navigate(Page::Puzzles);
        assert!(state.connect_puzzles(), "the page itself looks for updates");
        assert!(state.puzzles.importing());
        assert!(!state.connect_puzzles(), "only once");
    }

    #[test]
    fn hidden_results_do_not_redraw_the_other_pages() {
        let mut state = State::fixture();
        state.page = Page::Review;
        assert!(!state.apply_puzzle_event(PuzzleEvent::UpdateProgress(1)));
        state.page = Page::Puzzles;
        assert!(state.apply_puzzle_event(PuzzleEvent::UpdateProgress(1)));
    }
}
