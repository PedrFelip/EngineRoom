//! Typed navigation and view state. No engine or database work runs in UI handlers.
use crate::bridge::BackendEvent;
use crate::{
    game::{self, Game},
    review_data,
    session_style::SessionPresentation,
    variation::Variations,
};
use rune_kit::shell::PaneState;
use shakmaty::{Chess, Position, Role, Square};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Page {
    #[default]
    Home,
    Configure,
    Play,
    Review,
    History,
    Settings,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SettingsSection {
    #[default]
    Preferences,
    Analysis,
    Storage,
    About,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ImportSource {
    File,
    #[default]
    Paste,
    ChessCom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Profile {
    #[default]
    Fast,
    Deep,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ReviewTab {
    #[default]
    Moves,
    Analysis,
    Summary,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LearningSide {
    #[default]
    All,
    White,
    Black,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub appearance: Appearance,
    pub sound: bool,
    pub volume: f32,
    pub live_engine: bool,
    pub feedback: bool,
    pub reduced_motion: bool,
    pub lines: usize,
    pub threads: usize,
    pub hash_mb: usize,
    pub search_seconds: usize,
    pub threads_auto: bool,
    pub chess_username: String,
    #[serde(default)]
    pub sessions: SessionPresentation,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            appearance: Appearance::Dark,
            sound: true,
            volume: 0.6,
            live_engine: true,
            feedback: true,
            reduced_motion: false,
            lines: 2,
            threads: 2,
            hash_mb: 256,
            search_seconds: 3,
            threads_auto: true,
            chess_username: String::new(),
            sessions: SessionPresentation::default(),
        }
    }
}
#[path = "workspace.rs"]
mod workspace;
pub(crate) use workspace::{RenderStatus, ReviewData, Workspace, WorkspaceReview};

pub(crate) use crate::features::history::HistoryOperation;

#[cfg(test)]
#[path = "play_qa_tests.rs"]
mod play_qa_tests;
#[cfg(test)]
#[path = "review_concurrency_tests.rs"]
mod review_concurrency_tests;

#[path = "play_state.rs"]
mod play_state;

#[path = "review_actions.rs"]
mod review_actions;

#[path = "review_analysis.rs"]
mod review_analysis;
pub(crate) use review_analysis::{FrameAnalysis, display_classification, prefer_live};

#[path = "review_board.rs"]
mod review_board;

#[path = "import_actions.rs"]
mod import_actions;

#[path = "history_actions.rs"]
mod history_actions;

#[path = "settings_actions.rs"]
mod settings_actions;

#[path = "session_state.rs"]
mod session_state;

/// Application state, composed from per-feature states.
///
/// Reviews live in `workspace` and matches in `play`; each session owns its
/// data and is selected by key, so `State` never mirrors the visible one.
/// Feature modules hold the pure transitions; the `*_actions` modules and
/// `poll_bridge` perform the I/O those transitions request.
pub struct State {
    pub updater: crate::updater::Updater,
    pub startup: crate::startup::Startup,
    /// Open reviews, the configure draft and the configure defaults.
    pub workspace: Workspace,
    /// Matches against Stockfish and the new-match setup.
    pub play: crate::play::Play,
    /// Sidebar organization shared by reviews and matches.
    pub sessions: crate::features::sessions::SessionSidebar,
    /// Review page view state that is not owned by any one review.
    pub review: crate::features::review::ReviewUi,
    /// Home import panel: PGN draft, files and Chess.com search.
    pub import: crate::features::import::ImportState,
    pub history: crate::features::history::HistoryState,
    pub storage: crate::features::settings::StorageState,
    pub preference_sync: crate::features::settings::PreferenceSync,
    pub engine_probe: crate::engine_probe::Status,
    avatars: Option<crate::avatar::Avatars>,
    pub bridge: Option<crate::bridge::Bridge>,
    /// Move sounds: one worker and device for the session, started lazily.
    pub audio: crate::audio::Audio,
    /// Global bridge failures with no owning review (backend startup and
    /// parse failures before registration). Per-review errors live in the
    /// entry's `ReviewData::bridge_error`; see `review_error`.
    pub bridge_error: Option<String>,
    /// Annotated PGN export: save dialog and the backend request in flight.
    pub(crate) export: crate::features::export::ExportState,
    pub page: Page,
    pub previous_page: Page,
    pub section: SettingsSection,
    pub preferences: Preferences,
    pub sidebar: PaneState,
    pub review_sidebar: PaneState,
}
impl Default for State {
    fn default() -> Self {
        Self {
            updater: crate::updater::Updater::default(),
            startup: crate::startup::Startup::default(),
            workspace: Workspace::default(),
            play: crate::play::Play::default(),
            sessions: Default::default(),
            review: Default::default(),
            import: Default::default(),
            history: Default::default(),
            storage: Default::default(),
            preference_sync: Default::default(),
            engine_probe: crate::engine_probe::Status::Idle,
            avatars: None,
            bridge: None,
            audio: Default::default(),
            bridge_error: None,
            export: Default::default(),
            page: Page::Home,
            previous_page: Page::Home,
            section: SettingsSection::Preferences,
            preferences: Preferences::default(),
            sidebar: PaneState::new(218.0).range(190.0, 290.0),
            review_sidebar: PaneState::new(352.0).range(304.0, 392.0),
        }
    }
}
impl State {
    // -- Single-entry review accessors -------------------------------------
    // Review state lives in the active workspace entry (or the draft before
    // registration); these resolve it without copying. Board fields shared
    // with Play resolve by page to the Play live fields instead.

    pub fn game(&self) -> &Game {
        &self.data().game
    }
    pub fn game_mut(&mut self) -> &mut Game {
        &mut self.data_mut().game
    }
    pub fn ply(&self) -> usize {
        self.data().ply
    }
    #[cfg(test)]
    pub fn ply_mut(&mut self) -> &mut usize {
        &mut self.data_mut().ply
    }
    pub fn review_tab(&self) -> ReviewTab {
        self.data().review_tab
    }
    pub fn review_tab_mut(&mut self) -> &mut ReviewTab {
        &mut self.data_mut().review_tab
    }
    pub fn variations(&self) -> &Variations {
        &self.data().variations
    }
    #[cfg(test)]
    pub fn variations_mut(&mut self) -> &mut Variations {
        &mut self.data_mut().variations
    }
    pub fn selected_candidate(&self) -> usize {
        self.data().selected_candidate
    }
    pub fn selected_candidate_mut(&mut self) -> &mut usize {
        &mut self.data_mut().selected_candidate
    }
    pub fn real_result(&self) -> &Option<engineroom_backend::review::types::ReviewResult> {
        &self.data().real_result
    }
    pub fn real_result_mut(
        &mut self,
    ) -> &mut Option<engineroom_backend::review::types::ReviewResult> {
        &mut self.data_mut().real_result
    }
    pub fn real_progress(&self) -> Option<(usize, usize)> {
        self.data().real_progress
    }
    pub fn real_progress_mut(&mut self) -> &mut Option<(usize, usize)> {
        &mut self.data_mut().real_progress
    }
    #[cfg(test)]
    pub fn live_positions(
        &self,
    ) -> &std::collections::HashMap<String, engineroom_backend::review::types::PositionAnalysis>
    {
        &self.data().live_positions
    }
    #[cfg(test)]
    pub fn live_positions_mut(
        &mut self,
    ) -> &mut std::collections::HashMap<String, engineroom_backend::review::types::PositionAnalysis>
    {
        &mut self.data_mut().live_positions
    }
    pub fn live_running(&self) -> bool {
        self.data().live_running
    }
    #[cfg(test)]
    pub fn live_running_mut(&mut self) -> &mut bool {
        &mut self.data_mut().live_running
    }
    pub fn live_error(&self) -> &Option<String> {
        &self.data().live_error
    }
    #[cfg(test)]
    pub fn live_error_mut(&mut self) -> &mut Option<String> {
        &mut self.data_mut().live_error
    }
    #[cfg(test)]
    pub fn live_key(&self) -> &Option<String> {
        &self.data().live_key
    }
    #[cfg(test)]
    pub fn live_key_mut(&mut self) -> &mut Option<String> {
        &mut self.data_mut().live_key
    }
    #[cfg(test)]
    pub fn session(&self) -> &crate::review_session::ReviewSession {
        &self.data().session
    }
    #[cfg(test)]
    pub fn session_mut(&mut self) -> &mut crate::review_session::ReviewSession {
        &mut self.data_mut().session
    }

    // Board view fields resolve by page: the selected match on Play (or
    // the idle board while Play shows its setup), the active review
    // elsewhere. Both are read in place; nothing is mirrored into `State`.
    pub fn flipped(&self) -> bool {
        if self.page == Page::Play {
            self.play
                .current()
                .map_or(self.play.idle.flipped, |entry| entry.flipped)
        } else {
            self.data().flipped
        }
    }
    pub fn flipped_mut(&mut self) -> &mut bool {
        if self.page == Page::Play {
            match self
                .play
                .active
                .and_then(|key| self.play.session_index(key))
            {
                Some(i) => &mut self.play.sessions[i].flipped,
                None => &mut self.play.idle.flipped,
            }
        } else {
            &mut self.data_mut().flipped
        }
    }
    pub fn selected_square(&self) -> Option<usize> {
        if self.page == Page::Play {
            self.play
                .current()
                .map_or(self.play.idle.selected_square, |entry| {
                    entry.selected_square
                })
        } else {
            self.data().selected_square
        }
    }
    pub fn selected_square_mut(&mut self) -> &mut Option<usize> {
        if self.page == Page::Play {
            match self
                .play
                .active
                .and_then(|key| self.play.session_index(key))
            {
                Some(i) => &mut self.play.sessions[i].selected_square,
                None => &mut self.play.idle.selected_square,
            }
        } else {
            &mut self.data_mut().selected_square
        }
    }
    pub fn promotion_pending(&self) -> Option<(usize, usize)> {
        if self.page == Page::Play {
            self.play
                .current()
                .map_or(self.play.idle.promotion, |entry| entry.promotion)
        } else {
            self.data().promotion_pending
        }
    }
    pub fn promotion_pending_mut(&mut self) -> &mut Option<(usize, usize)> {
        if self.page == Page::Play {
            match self
                .play
                .active
                .and_then(|key| self.play.session_index(key))
            {
                Some(i) => &mut self.play.sessions[i].promotion,
                None => &mut self.play.idle.promotion,
            }
        } else {
            &mut self.data_mut().promotion_pending
        }
    }
    pub fn active_variation(&self) -> Option<usize> {
        if self.page == Page::Play {
            // Play never explores review variations.
            None
        } else {
            self.data().active_variation
        }
    }
    /// Review-only: Play never explores variations.
    #[cfg(test)]
    pub fn active_variation_mut(&mut self) -> &mut Option<usize> {
        &mut self.data_mut().active_variation
    }
    pub fn compact_panel(&self) -> bool {
        if self.page == Page::Play {
            self.play
                .current()
                .map_or(self.play.idle.compact_panel, |entry| entry.compact_panel)
        } else {
            self.data().compact_panel
        }
    }
    pub fn compact_panel_mut(&mut self) -> &mut bool {
        if self.page == Page::Play {
            match self
                .play
                .active
                .and_then(|key| self.play.session_index(key))
            {
                Some(i) => &mut self.play.sessions[i].compact_panel,
                None => &mut self.play.idle.compact_panel,
            }
        } else {
            &mut self.data_mut().compact_panel
        }
    }

    /// Analysis profile of the active review, or the configure default
    /// while no review is active.
    pub fn profile(&self) -> Profile {
        self.workspace
            .active_review()
            .map_or(self.workspace.default_profile, |entry| entry.data.profile)
    }
    pub fn profile_mut(&mut self) -> &mut Profile {
        match self.workspace.selected_slot() {
            Some(index) => &mut self.workspace.reviews[index].data.profile,
            None => &mut self.workspace.default_profile,
        }
    }
    pub fn depth(&self) -> usize {
        self.workspace
            .active_review()
            .map_or(self.workspace.default_depth, |entry| entry.data.depth)
    }
    pub fn depth_mut(&mut self) -> &mut usize {
        match self.workspace.selected_slot() {
            Some(index) => &mut self.workspace.reviews[index].data.depth,
            None => &mut self.workspace.default_depth,
        }
    }
    pub fn manual_time(&self) -> bool {
        self.workspace
            .active_review()
            .map_or(self.workspace.default_manual_time, |entry| {
                entry.data.manual_time
            })
    }
    pub fn manual_time_mut(&mut self) -> &mut bool {
        match self.workspace.selected_slot() {
            Some(index) => &mut self.workspace.reviews[index].data.manual_time,
            None => &mut self.workspace.default_manual_time,
        }
    }

    pub fn fixture_avatars(&mut self) {
        self.avatars = Some(crate::avatar::Avatars::new(
            std::sync::Arc::new(|| {}),
            None,
        ));
        if let Some(avatars) = &mut self.avatars {
            avatars.fixture("white");
        }
        self.data_mut().game.avatar_key = Some("white".into());
        self.data_mut().game.ratings = [Some("1842".into()), Some("1768".into())];
    }
    pub fn setup_avatars(&mut self, wake: rune::Waker) {
        self.avatars = Some(crate::avatar::Avatars::new(
            wake,
            crate::desktop_paths::data_dir()
                .ok()
                .map(|dir| dir.join("avatars")),
        ));
    }
    pub fn avatar(&self, index: usize) -> Option<&rune::Image> {
        let key = self.data().game.avatar_key.as_ref()?;
        self.avatars.as_ref()?.get(key, index)
    }

    pub fn poll_bridge(&mut self) -> bool {
        self.sync_play();
        self.sync_live();
        let preferences_changed = self.poll_preferences();
        let avatars_changed = self.avatars.as_mut().is_some_and(|avatars| avatars.poll());
        let events = self
            .bridge
            .as_ref()
            .map_or_else(Vec::new, |bridge| bridge.drain());
        let picks = self
            .import
            .file
            .dialog
            .as_ref()
            .map_or_else(Vec::new, |dialog| dialog.drain());
        let saves = self
            .export
            .dialog
            .as_ref()
            .map_or_else(Vec::new, |dialog| dialog.drain());
        let mut changed = preferences_changed | avatars_changed;
        // The backend drains imports, data and files before lifecycle and
        // review events; file picks keep their place after file reads.
        let mut lifecycle = Vec::new();
        let mut envelopes = Vec::new();
        for event in events {
            match event {
                BackendEvent::Import(event) => changed |= self.apply_import_event(event),
                BackendEvent::Data(event) => {
                    self.apply_data_event(event);
                    changed = true;
                }
                BackendEvent::File(result) => {
                    self.apply_file_read(result.map_err(|error| error.to_string()));
                    changed = true;
                }
                BackendEvent::Lifecycle(event) => lifecycle.push(event),
                BackendEvent::Review(envelope) => envelopes.push(envelope),
            }
        }
        for result in picks {
            self.apply_file_pick(result);
            changed = true;
        }
        for result in saves {
            self.apply_export_pick(result);
            changed = true;
        }
        // Direct routing: every event goes straight to the entry that owns
        // its session, active or background, with no state swapping.
        for event in lifecycle {
            changed |= self.apply_lifecycle(event);
        }
        for envelope in envelopes {
            changed |= self.apply_review_envelope(envelope);
        }
        self.sync_live();
        changed
    }
    /// Routes one data event to the feature that owns it. Structured
    /// backend errors become presentation messages here.
    fn apply_data_event(&mut self, event: crate::bridge::DataEvent) {
        use crate::bridge::{BackendError, DataEvent};
        let message = |error: BackendError| error.to_string();
        match event {
            DataEvent::PgnExport { request_id, result } => {
                self.export
                    .finish(request_id, result.map(|_| ()).map_err(message));
            }
            DataEvent::Probe(result) => {
                self.engine_probe = match result {
                    Ok(name) => crate::engine_probe::Status::Success(name),
                    Err(error) => crate::engine_probe::Status::Error(error.to_string()),
                };
            }
            DataEvent::PlayAid(request, result) => {
                self.receive_play_aid(request, result.map_err(message))
            }
            DataEvent::PlayMove(request, result) => {
                self.receive_play_move(request, result.map_err(message))
            }
            DataEvent::Deleted(id, result) => {
                self.history.apply_deleted(id, result.map_err(message));
            }
            DataEvent::Games(Ok(page), append) => self.history.apply_page(page, append),
            DataEvent::Games(Err(error), append) => {
                self.history.apply_page_error(message(error), append);
            }
            DataEvent::Storage(result) => self.storage.apply_stats(result.map_err(message)),
            DataEvent::Cleared(result, history) => {
                self.apply_storage_cleared(result.map_err(message), history);
            }
            DataEvent::Game(result, reanalyze, request_id) => {
                self.apply_history_load(request_id, result.map_err(message), reanalyze);
            }
        }
    }

    pub fn navigate(&mut self, page: Page) {
        self.sessions.dismiss();
        if page != self.page {
            self.import.file.context = None;
        }
        if self.page == Page::Play && page != Page::Play {
            self.park_play();
        }
        if page == Page::Play && self.page != Page::Play {
            self.clear_active_review();
            if let Some(entry) = self.play.current_mut() {
                entry.selected_square = None;
            }
        }
        self.invalidate_history_load();
        if page == Page::Home && self.page != Page::Home {
            self.clear_active_review();
        }
        if page == Page::History && self.page != Page::History {
            self.refresh_history();
        }
        if page == Page::Review && self.page != Page::Review {
            // The control that opened the review unmounts with its page; without this the
            // next focusable element (a sidebar grip) would swallow review shortcuts.
            self.review.blur_focus_after_enter = true;
        }
        self.page = page;
        self.review.leave();
        self.storage.confirm_clear_history = false;
        // Promotions need no restore: each review entry and each match owns
        // its pending promotion, and the page-aware accessors resolve it.
    }

    pub fn prepare(&mut self) {
        match game::parse(&self.import.pgn.text) {
            Ok(game) => {
                let flipped = self.flipped();
                self.clear_active_review();
                self.workspace.draft = ReviewData {
                    game,
                    flipped,
                    ..ReviewData::default()
                };
                self.import.error = None;
                self.navigate(Page::Configure);
            }
            Err(error) => self.import.error = Some(error),
        }
    }
}

#[cfg(test)]
mod council_regressions {
    use super::review_analysis::prefer_incoming;
    use super::*;
    #[test]
    fn classification_arriving_at_branch_origin_updates_its_visible_ancestor() {
        let mut state = State::fixture();
        for square in [52, 36, 12, 28] {
            state.click_square(square);
        }
        state.previous();
        for square in [10, 26] {
            state.click_square(square);
        }
        state.first();
        let id = state.variation_node_id().unwrap();
        state.apply_variation_classification(
            &id,
            engineroom_backend::review::types::Classification::Bom,
        );
        assert_eq!(
            state.displayed_classification(),
            Some(review_data::Classification::Good)
        );
        assert_eq!(
            state.variations().node(0, 1).class,
            Some(engineroom_backend::review::types::Classification::Bom)
        );
    }
    #[test]
    fn mainline_repeated_fen_uses_its_ply_and_live_candidate_policy() {
        let mut state = State::fixture();
        let initial = state.game().positions()[0].clone();
        state.game_mut().replace_position(1, initial);
        let positions = &mut state.real_result_mut().as_mut().unwrap().positions;
        positions[1].fen = positions[0].fen.clone();
        positions[0].cp = 10;
        positions[1].cp = 42;
        positions[1].lines[0].cp = 42;
        *state.ply_mut() = 1;
        assert_eq!(state.position_analysis().unwrap().cp, 42);
        assert_eq!(state.candidates()[0].cp, 42);
        let mut live = state.real_result().as_ref().unwrap().positions[1].clone();
        live.depth += 1;
        live.cp = 99;
        live.lines[0].cp = 99;
        state.live_positions_mut().insert(live.fen.clone(), live);
        assert_eq!(state.position_analysis().unwrap().cp, 99);
        assert_eq!(state.candidates()[0].cp, 99);
        let position = state.position().clone();
        state.variations_mut().root(1, position);
        *state.active_variation_mut() = Some(0);
        state.live_positions_mut().clear();
        assert_eq!(state.position_analysis().unwrap().cp, 42);
        assert_eq!(state.candidates()[0].cp, 42);
    }

    #[test]
    fn classification_lookup_handles_non_sequential_results() {
        let mut state = State::fixture();
        let moves = &mut state.real_result_mut().as_mut().unwrap().moves;
        moves.swap(0, 1);
        assert_eq!(
            state.classification(1),
            Some(review_data::Classification::Book)
        );
        assert_eq!(state.classification(0), None);
        assert_eq!(state.classification(usize::MAX), None);
    }
    #[test]
    fn playback_depth_does_not_hide_requested_candidate_lines() {
        use engineroom_backend::review::types::Search;
        let state = State::fixture();
        let mut full = state.real_result().as_ref().unwrap().positions[0].clone();
        assert!(full.lines.len() > 1);
        full.search = Some(Search {
            purpose: "refinement".into(),
            movetime_ms: 1000,
            multipv: 3,
        });
        let mut playback = full.clone();
        playback.lines.truncate(1);
        playback.depth += 5;
        playback.search = Some(Search {
            purpose: "playback".into(),
            movetime_ms: 500,
            multipv: 1,
        });
        assert!(prefer_live(&playback, &full));
        assert!(!prefer_live(&full, &playback));
    }
    #[test]
    fn candidate_chances_come_from_the_same_analysis_as_the_lines() {
        let mut state = State::fixture();
        let original = state.real_result().as_ref().unwrap().positions[0].clone();
        let mut live = original.clone();
        live.lines.truncate(1);
        live.depth += 10;
        state.live_positions_mut().insert(live.fen.clone(), live);
        let candidates = state.candidates();
        assert_eq!(candidates.len(), original.lines.len());
        assert_eq!(candidates[1].win_pct, original.lines[1].win_pct);
    }
    #[test]
    fn live_error_pauses_playback_and_retains_the_failed_request_key() {
        let mut state = State::fixture();
        state.review.playing = true;
        *state.live_running_mut() = true;
        *state.live_key_mut() = Some("position:settings:true".into());
        state.stop_live_with_error("motor indisponível".into());
        assert!(!state.review.playing);
        assert!(!state.live_running());
        assert_eq!(state.live_key().as_deref(), Some("position:settings:false"));
        assert_eq!(state.live_error().as_deref(), Some("motor indisponível"));
    }
    #[test]
    fn stronger_evaluations_and_variation_feedback_remain_separate() {
        use engineroom_backend::review::types::{Classification, Search};
        let mut state = State::fixture();
        let original = state.real_result().as_ref().unwrap().positions[0].clone();
        let mut weaker = original.clone();
        weaker.depth = original.depth.saturating_sub(1);
        weaker.cp = 999;
        state
            .live_positions_mut()
            .insert(weaker.fen.clone(), weaker);
        assert_eq!(state.position_analysis().unwrap().cp, original.cp);
        let mut playback = original.clone();
        playback.search = Some(Search {
            purpose: "playback".into(),
            movetime_ms: 500,
            multipv: 1,
        });
        assert!(!prefer_incoming(&original, &playback));
        state.click_square(52);
        state.click_square(36);
        let node = state
            .variation_node_id()
            .expect("variation move has identity");
        let index = state.active_variation().unwrap();
        state
            .variations_mut()
            .set_class(index, 1, Some(Classification::Bom));
        assert_eq!(
            state.displayed_classification(),
            Some(review_data::Classification::Good)
        );
        state.previous();
        assert!(state.variation_node_id().is_none());
        assert!(state.displayed_classification().is_none());
        state.next();
        assert_eq!(state.variation_node_id().as_deref(), Some(node.as_str()));
        assert_eq!(
            state.displayed_classification(),
            Some(review_data::Classification::Good)
        );
        state.previous();
        state.click_square(51); // d2
        state.click_square(35); // d4 replaces the old branch
        assert_ne!(state.variation_node_id().as_deref(), Some(node.as_str()));
        assert!(state.displayed_classification().is_none());
    }
    #[test]
    fn selecting_and_closing_reviews_preserves_the_import_draft_and_current_task() {
        for page in [Page::History, Page::Settings] {
            let mut state = crate::fixtures::workspace_scene();
            let first = state.workspace.active.unwrap();
            let draft = "[White \"Rascunho incompleto";
            state.import.pgn.replace_text(draft);
            state.navigate(Page::Home);
            state.activate_review(first);
            state.navigate(Page::Home);
            assert_eq!(
                state.import.pgn.text, draft,
                "session selection overwrote import draft"
            );
            state.activate_review(first);
            state.navigate(page);
            state.close_review(first);
            assert_eq!(state.page, page, "closing review stole the current task");
            assert!(state.workspace.active.is_none());
            assert_eq!(state.import.pgn.text, draft);
        }
    }
    #[test]
    fn delayed_history_load_does_not_override_newer_session_or_navigation() {
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace.reviews[0].key;
        let config = state.workspace.reviews[0].config.clone();
        state.navigate(Page::History);
        state.history_open(7, false);
        let old = state.history.load_id;
        state.activate_review(first);
        state.apply_history_load(old, Ok(Some(Box::new(config.clone()))), false);
        assert_eq!(state.workspace.active, Some(first));
        assert_eq!(state.workspace.reviews.len(), 2);
        state.navigate(Page::History);
        state.history_open(7, false);
        let old = state.history.load_id;
        state.history_open(8, false);
        let latest = state.history.load_id;
        state.apply_history_load(old, Err("old failure".into()), false);
        assert!(state.history.error.is_none());
        state.navigate(Page::Settings);
        state.apply_history_load(latest, Ok(Some(Box::new(config))), false);
        assert_eq!(state.page, Page::Settings);
        assert_eq!(state.workspace.reviews.len(), 2);
    }
    #[test]
    fn frame_analysis_shares_one_resolution_with_position_and_candidate_policies() {
        let mut state = State::fixture();
        state.page = Page::Review;
        // Position policy prefers the deeper live result; candidate policy
        // prefers more lines. A live entry that is deeper but has fewer
        // lines splits the two views, and the frame must reflect both.
        let original = state.real_result().as_ref().unwrap().positions[0].clone();
        let mut live = original.clone();
        live.lines.truncate(1);
        live.depth += 10;
        live.cp = 777;
        state
            .live_positions_mut()
            .insert(live.fen.clone(), live.clone());
        let frame = FrameAnalysis::new(&state);
        assert_eq!(
            frame.position().unwrap().cp,
            777,
            "position prefers deeper live"
        );
        assert_eq!(
            frame.candidate().unwrap().cp,
            original.cp,
            "candidate prefers the fuller original lines"
        );
        assert_eq!(
            frame.candidate_previews(&state).len(),
            original.lines.len().min(state.preferences.lines)
        );
        assert_eq!(
            frame.candidate_roots(&state),
            state.candidate_roots(),
            "frame roots match the standalone resolution"
        );
        // Borrowed results are the very entries in the state, not copies.
        assert!(std::ptr::eq(
            frame.position().unwrap(),
            state.live_positions().get(&live.fen).unwrap()
        ));
    }

    #[test]
    fn frame_last_move_comes_from_packed_moves_without_san_reparse() {
        let mut state = State::fixture();
        state.page = Page::Review;
        state.go_to(2);
        let expected = state.last_move();
        assert!(expected.is_some());
        let frame = FrameAnalysis::new(&state);
        assert_eq!(frame.last_move(), expected);
        // Corrupting the SAN text after parse must not change the highlight:
        // the packed move decoded at parse time is authoritative.
        let corrupt_at = state.ply() - 1;
        state.game_mut().moves[corrupt_at] = "not-a-move".into();
        assert_eq!(state.last_move(), expected);
        assert_eq!(FrameAnalysis::new(&state).last_move(), expected);
        // Castling highlight uses the king destination from the packed move.
        let mut castle = State::fixture();
        castle.page = Page::Review;
        *castle.game_mut() = crate::game::parse(
            "[Event \"x\"]\n\n1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 4. c3 Nf6 5. d4 exd4 6. cxd4 Bb4+ 7. Nc3 Nxe4 8. O-O Nxc3 *",
        )
        .expect("castle PGN is legal");
        castle.go_to(15); // after 8. O-O
        assert_eq!(
            castle.last_move(),
            Some((60, 62)),
            "e1 king to g1 display squares"
        );
        assert_eq!(
            castle.last_move(),
            Some(crate::review_data::packed_squares(
                castle.game().packed_move(14).unwrap()
            ))
        );
    }

    #[test]
    fn cached_fen_matches_serialized_position_across_mainline_and_variations() {
        let mut state = State::fixture();
        for ply in 0..=state.game().moves.len() {
            state.go_to(ply);
            assert_eq!(
                state.current_fen(),
                engineroom_backend::review::core::fen(state.position()),
                "mainline ply {ply}"
            );
        }
        state.go_to(1);
        state.explore_candidate();
        let index = state.active_variation().expect("fixture has a candidate");
        for cursor in 0..state.variations()[index].len() {
            state.variations_mut()[index].cursor = cursor;
            assert_eq!(
                state.current_fen(),
                engineroom_backend::review::core::fen(state.position()),
                "variation cursor {cursor}"
            );
        }
        let mut setup = State::fixture();
        *setup.game_mut() = crate::game::parse(
            "[SetUp \"1\"]\n[FEN \"7k/P7/8/8/8/8/4K3/8 w - - 0 1\"]\n\n1. a8=Q+ *",
        )
        .expect("FEN setup PGN");
        for ply in 0..=setup.game().moves.len() {
            setup.go_to(ply);
            assert_eq!(
                setup.current_fen(),
                engineroom_backend::review::core::fen(setup.position()),
                "FEN setup ply {ply}"
            );
        }
    }
}

#[cfg(test)]
#[path = "state_regression_tests.rs"]
mod regression_tests;
