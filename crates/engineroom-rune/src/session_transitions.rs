//! Page navigation, review preparation and session selection.
//!
//! Every page change and every selection of a review or a match runs the
//! same two steps: [`State::begin_transition`] applies the exit and entry
//! effects planned by [`Transition`], the caller changes its own selection,
//! and [`State::finish_transition`] makes the page visible. Review and Play
//! therefore share one set of rules instead of repeating them per intent.
use super::{Page, ReviewData, State};
use crate::{
    features::{
        board::BoardIntent,
        navigation::{Cause, Transition},
    },
    game,
    play::PlaySession,
    session_style::SessionKey,
};

impl State {
    pub(crate) fn toggle_sidebar(&mut self) {
        self.sessions.drag = None;
        self.icon_hover.clear();
        self.sidebar.toggle();
    }

    /// Applies the effects that must happen before the selection changes:
    /// overlays close, Play parks, the review is deselected where the target
    /// page never shows one and pending history loads are invalidated.
    pub(super) fn begin_transition(&mut self, to: Page, cause: Cause) -> Transition {
        // Leaving the settings overlay for another destination exits its origin.
        let from = if self.page == Page::Settings {
            self.previous_page
        } else {
            self.page
        };
        let plan = Transition::plan(from, to, cause);
        self.board_drag = None;
        self.cancel_resign();
        // Training and the annotation preview belong to the visible review;
        // any page change or session selection ends them.
        self.exit_training();
        self.close_annotation_preview();
        match cause {
            Cause::Navigate => self.sessions.dismiss(),
            Cause::SelectSession => self.sessions.menu = None,
        }
        if plan.drop_file_context {
            self.import.file.context = None;
        }
        if plan.park_play {
            self.park_play();
        }
        if plan.deselect_review {
            self.clear_active_review();
        }
        if plan.clear_match_selection {
            self.update_match_board(BoardIntent::Select(None));
        }
        self.invalidate_history_load();
        self.history.leave();
        plan
    }

    /// Shows the target page once the caller has selected its session.
    pub(super) fn finish_transition(&mut self, plan: Transition) {
        if plan.refresh_history {
            self.refresh_history();
        }
        if plan.refresh_recent {
            self.refresh_recent();
        }
        if plan.blur_review_focus {
            // The control that opened the review unmounts with its page;
            // without this the next focusable element (a sidebar grip)
            // would swallow review shortcuts.
            self.review.blur_focus_after_enter = true;
        }
        self.icon_hover.page_changed();
        self.page = plan.to;
        let visited = match plan.to {
            Page::Review => self.workspace.active.map(SessionKey::Review),
            Page::Play => self.play.active.map(SessionKey::Play),
            _ => None,
        };
        if visited.is_some() {
            self.sessions.last_visited = visited;
        }
        self.review.leave();
        self.storage.confirm_clear_history = false;
    }

    pub fn navigate(&mut self, page: Page) {
        // Settings covers the current page. Returning must not restart a
        // listing, clear a match selection or discard a review exercise.
        if page == Page::Settings || (self.page == Page::Settings && page == self.previous_page) {
            if self.page != Page::Settings {
                self.previous_page = self.page;
                self.board_drag = None;
                self.sessions.dismiss();
                self.cancel_resign();
                if matches!(
                    self.history.operation,
                    Some(super::HistoryOperation::Open { .. })
                ) {
                    self.invalidate_history_load();
                }
            }
            self.review.leave();
            self.storage.confirm_clear_history = false;
            self.icon_hover.page_changed();
            self.page = page;
            return;
        }
        let plan = self.begin_transition(page, Cause::Navigate);
        self.finish_transition(plan);
    }

    /// Starts the analysis of the PGN on the review form.
    pub fn analyze_draft(&mut self) {
        self.prepare();
        if self.page == Page::Configure {
            self.start_review();
        }
    }

    /// Parses the import draft and shows it as the chosen game.
    pub fn prepare(&mut self) {
        match game::parse(&self.import.pgn.text) {
            Ok(game) => {
                let flipped = self.flipped();
                let plan = self.begin_transition(Page::Configure, Cause::Navigate);
                self.clear_active_review();
                self.workspace.draft = ReviewData::draft(game, flipped);
                self.import.error = None;
                self.finish_transition(plan);
            }
            Err(error) => self.import.error = Some(error),
        }
    }

    /// Shows review `key`. Selection is by key only: the incoming entry
    /// already owns its data and the outgoing one keeps its own.
    pub fn activate_review(&mut self, key: u64) {
        let Some(index) = self.workspace.index_of(key) else {
            self.sessions.menu = None;
            return;
        };
        if self.workspace.active == Some(key) && self.page == Page::Review {
            // Already visible: only overlays close and pending history loads
            // lose their claim on the page.
            self.sessions.menu = None;
            self.invalidate_history_load();
            return;
        }
        let plan = self.begin_transition(Page::Review, Cause::SelectSession);
        self.workspace.select(index);
        self.finish_transition(plan);
        let entry = &self.workspace.reviews[index];
        if self.bridge.is_some() && entry.data.session.id().is_none() {
            self.resume_review(entry.config.clone());
        }
    }

    /// Shows match `key`. The match already owns its board, cursor,
    /// orientation, pending promotion and in-flight request.
    pub fn activate_play(&mut self, key: u64) {
        let Some(index) = self.play.session_index(key) else {
            return;
        };
        let plan = self.begin_transition(Page::Play, Cause::SelectSession);
        self.play.active = Some(key);
        self.play.sessions.update(index, |entry| {
            (
                (),
                entry
                    .board
                    .apply(BoardIntent::EnterView, PlaySession::BOARD),
            )
        });
        self.finish_transition(plan);
        self.sync_play();
    }

    /// Releases the sidebar state of a closing session.
    fn forget_session(&mut self, key: SessionKey) {
        self.sessions.cancel_drag_of(key);
        self.sessions.menu = None;
        if self.sessions.closing == Some(key) {
            self.sessions.closing = None;
        }
        // Keys are handed out again after a restart.
        if self.sessions.last_visited == Some(key) {
            self.sessions.last_visited = None;
        }
        self.forget_session_order(key);
    }

    pub fn close_review(&mut self, key: u64) {
        let Some(index) = self.workspace.index_of(key) else {
            self.sessions.cancel_drag_of(SessionKey::Review(key));
            self.sessions.menu = None;
            self.invalidate_history_load();
            return;
        };
        self.invalidate_history_load();
        let original_page = self.page;
        let active = self.workspace.active == Some(key);
        if active {
            self.cancel_review();
            self.clear_active_review();
        } else if let Some(id) = self.workspace.reviews[index].data.session.close()
            && let Some(bridge) = &self.bridge
        {
            let _ = bridge.send(crate::bridge::Command::CloseReview { id });
        }
        self.forget_session(SessionKey::Review(key));
        self.forget_export(key);
        self.workspace.remove(index);
        if !active {
            return;
        }
        let next = (original_page == Page::Review)
            .then(|| {
                let last = self.workspace.reviews.len().checked_sub(1)?;
                Some(self.workspace.reviews[index.min(last)].key)
            })
            .flatten();
        match next {
            Some(next) => self.activate_review(next),
            None => {
                self.workspace.draft = ReviewData::default();
                self.bridge_error = None;
                if original_page == Page::Review {
                    self.page = Page::Home;
                } else if self.previous_page == Page::Review {
                    self.previous_page = Page::Home;
                }
            }
        }
    }

    pub fn close_play(&mut self, key: u64) {
        let visible = self.page == Page::Play && self.play.active == Some(key);
        if let Some(entry) = self.play.session(key)
            && let Some(bridge) = &self.bridge
        {
            for request in [entry.request, entry.game.aid_request]
                .into_iter()
                .flatten()
            {
                let _ = bridge.send(crate::bridge::Command::CancelPlay(request));
            }
        }
        if self.play.active == Some(key) {
            self.play.active = None;
        }
        self.forget_session(SessionKey::Play(key));
        let Some(index) = self.play.session_index(key) else {
            return;
        };
        self.play.sessions.remove(index, |entry| entry.key);
        // As with reviews: the next match takes the place, or the new last one.
        let last = self.play.sessions.len().saturating_sub(1);
        if visible && let Some(next) = self.play.sessions.get(index.min(last)) {
            self.activate_play(next.key);
        }
    }

    /// Opens the new-match setup with no match selected.
    pub fn open_play_setup(&mut self) {
        self.reset_play();
        self.play.setup = crate::play::PlaySetup::Normal;
        self.play.show_eval = false;
        self.play.show_feedback = false;
        self.play.draw_side = crate::play::Side::White;
        self.play.draw_show_eval = false;
        self.play.draw_show_feedback = false;
        self.navigate(Page::Play);
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;
    use crate::{
        features::{
            export::{PolicyChoice, PreviewStatus},
            training::Phase,
        },
        fixtures,
    };
    use engineroom_backend::db::games::GamePage;

    #[test]
    fn settings_preserve_training_until_leaving_the_review() {
        for phase in [Phase::Concealed, Phase::Feedback, Phase::Revealed] {
            let mut s = fixtures::training_scene(phase);
            s.page = Page::Review;
            s.open_settings();
            s.navigate(s.previous_page);
            assert_eq!(s.training.phase, phase);
            s.open_settings();
            s.navigate(Page::Home);
            assert_eq!(s.training.phase, Phase::Inactive);
        }
    }

    #[test]
    fn settings_preserve_preview_and_play_selection() {
        let mut s = fixtures::preview_scene(PolicyChoice::Coach, PreviewStatus::Ready);
        s.export.preview.as_mut().unwrap().flipped = true;
        s.open_settings();
        s.navigate(s.previous_page);
        assert!(s.preview().unwrap().flipped);
        let mut s = fixtures::play_scene(1);
        s.update_match_board(BoardIntent::Select(Some(59)));
        assert_eq!(s.selected_square(), Some(59));
        s.open_settings();
        s.navigate(s.previous_page);
        assert_eq!(s.selected_square(), Some(59));
    }

    #[test]
    fn settings_keep_appended_history_pages() {
        let mut s = State::fixture();
        s.navigate(Page::History);
        let mut games = fixtures::saved_reviews();
        let second = games.split_off(1);
        let id = s.history.list_id;
        for (games, append) in [(games, false), (second, true)] {
            s.history.apply_listing(
                id,
                Ok(GamePage {
                    games,
                    total: 3,
                    next_cursor: None,
                }),
                append,
            );
        }
        assert_eq!(s.history.items.len(), 3);
        s.open_settings();
        s.navigate(s.previous_page);
        assert_eq!(
            s.history.list_id, id,
            "must not request the first page again"
        );
        assert_eq!(s.history.items.len(), 3);
    }
}
