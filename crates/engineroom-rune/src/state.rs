//! Typed navigation and view state. No engine or database work runs in UI handlers.
use crate::{
    features::board::{BoardDrag, BoardIntent, BoardView, Persisted},
    game::Game,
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
    Puzzles,
    Play,
    Review,
    History,
    Settings,
    /// The start page. Older versions reject a workspace that names it, so it
    /// is saved as [`Page::persisted`] says and never by its own name.
    #[serde(skip)]
    Start,
}
impl Page {
    /// The page written to the workspace in place of this one.
    pub(crate) fn persisted(self) -> Self {
        match self {
            Self::Start => Self::Home,
            page => page,
        }
    }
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
    /// Not written to the workspace: versions without this tab must read it.
    #[serde(skip)]
    Shortcuts,
}
impl SettingsSection {
    /// The section written to the workspace in place of this one.
    pub(crate) fn persisted(self) -> Self {
        match self {
            Self::Shortcuts => Self::Preferences,
            section => section,
        }
    }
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
    /// The position: verdict, alternatives, moves and graph. Sessions saved
    /// with the former analysis tab open here.
    #[default]
    #[serde(alias = "Analysis")]
    Moves,
    /// The whole game: accuracy, graph, move quality and training.
    Summary,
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
pub(crate) use history_actions::unix_now;
#[path = "palette_actions.rs"]
mod palette_actions;

#[path = "settings_actions.rs"]
mod settings_actions;

#[path = "training_actions.rs"]
mod training_actions;

#[path = "export_actions.rs"]
mod export_actions;

#[cfg(test)]
#[path = "training_tests.rs"]
mod training_tests;

#[path = "session_state.rs"]
mod session_state;

#[path = "event_routing.rs"]
mod event_routing;
#[path = "puzzle_actions.rs"]
mod puzzle_actions;

#[path = "session_transitions.rs"]
mod session_transitions;

#[path = "start.rs"]
mod start;

/// Application state, composed from per-feature states.
///
/// Reviews live in `workspace` and matches in `play`; each session owns its
/// data and is selected by key, so `State` never mirrors the visible one.
/// Feature modules hold the pure transitions; the `*_actions` modules,
/// `session_transitions` and `event_routing` perform the I/O those
/// transitions request. Views read through the accessors below and change
/// state only through named intents, never through field-level `&mut`.
pub struct State {
    pub puzzles: crate::puzzles::Training,
    pub updater: crate::updater::Updater,
    pub startup: crate::startup::Startup,
    /// Open reviews, the configure draft and the configure defaults.
    pub workspace: Workspace,
    /// Matches against Stockfish and the new-match setup.
    pub play: crate::play::Play,
    /// Piece held by the pointer over the visible board.
    pub(crate) board_drag: Option<crate::features::board::BoardDrag>,
    /// Square of the puzzle board that Tab reaches; arrows move it.
    pub(crate) board_cursor: Option<usize>,
    /// Sidebar organization shared by reviews and matches.
    pub sessions: crate::features::sessions::SessionSidebar,
    /// Review page view state that is not owned by any one review.
    pub review: crate::features::review::ReviewUi,
    /// Home import panel: PGN draft, files and Chess.com search.
    pub import: crate::features::import::ImportState,
    pub history: crate::features::history::HistoryState,
    pub palette: crate::features::palette::PaletteState,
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
    /// "Find the best move" run over the active review, if any.
    pub training: crate::features::training::Training,
    pub page: Page,
    pub previous_page: Page,
    pub section: SettingsSection,
    pub shortcut_filter: crate::features::import::DraftEdit,
    pub preferences: Preferences,
    pub(crate) icon_hover: crate::components::icon_motion::HoverMotion,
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
            board_drag: None,
            board_cursor: None,
            sessions: Default::default(),
            review: Default::default(),
            import: Default::default(),
            history: Default::default(),
            palette: Default::default(),
            storage: Default::default(),
            preference_sync: Default::default(),
            engine_probe: crate::engine_probe::Status::Idle,
            avatars: None,
            bridge: None,
            audio: Default::default(),
            bridge_error: None,
            export: Default::default(),
            puzzles: Default::default(),
            training: Default::default(),
            page: Page::Home,
            previous_page: Page::Home,
            section: SettingsSection::Preferences,
            shortcut_filter: Default::default(),
            preferences: Preferences::default(),
            icon_hover: Default::default(),
            sidebar: PaneState::new(218.0).range(190.0, 290.0),
            review_sidebar: PaneState::new(352.0).range(304.0, 392.0),
        }
    }
}

impl State {
    // -- Review reads ------------------------------------------------------
    // Review state lives in the active workspace entry (or the draft before
    // registration); these resolve it in place without copying.

    pub fn game(&self) -> &Game {
        &self.data().game
    }
    pub fn ply(&self) -> usize {
        self.data().ply
    }
    pub fn review_tab(&self) -> ReviewTab {
        self.data().review_tab
    }
    pub fn variations(&self) -> &Variations {
        &self.data().variations
    }
    #[cfg(test)]
    pub fn selected_candidate(&self) -> usize {
        self.data().selected_candidate
    }
    pub fn real_result(&self) -> &Option<engineroom_backend::review::types::ReviewResult> {
        self.data().result()
    }
    /// Whether the move at `ply` still waits for the running first analysis.
    pub fn awaits_analysis(&self, ply: usize) -> bool {
        let data = self.data();
        data.real_progress.is_some()
            && data.result().is_none()
            && data.partial.win_pct(ply).is_none()
    }
    pub fn real_progress(&self) -> Option<(usize, usize)> {
        self.data().real_progress
    }
    pub fn live_running(&self) -> bool {
        self.data().live_running
    }
    pub fn live_error(&self) -> &Option<String> {
        &self.data().live_error
    }
    pub fn active_variation(&self) -> Option<usize> {
        if self.page == Page::Play {
            // Play never explores review variations.
            None
        } else {
            self.data().active_variation
        }
    }

    // -- Review intents ----------------------------------------------------
    // Each intent marks the active entry for the next checkpoint only when
    // a saved field actually changes.

    pub fn set_review_tab(&mut self, tab: ReviewTab) {
        self.workspace.update_data(|data| {
            let changed = data.review_tab != tab;
            data.review_tab = tab;
            ((), changed)
        });
    }
    pub fn select_candidate(&mut self, index: usize) {
        self.workspace.update_data(|data| {
            let changed = data.selected_candidate != index;
            data.selected_candidate = index;
            ((), changed)
        });
    }

    // -- Board presentation -------------------------------------------------
    // The visible board resolves by page: the selected match on Play (or the
    // idle board while Play shows its setup), the active review elsewhere.

    /// Presentation of the visible board, read in place.
    pub(crate) fn board(&self) -> &BoardView {
        if self.training_active() {
            return &self.training.board;
        }
        if self.page == Page::Play {
            self.play
                .current()
                .map_or(&self.play.idle, |entry| &entry.board)
        } else {
            &self.data().board
        }
    }
    pub fn flipped(&self) -> bool {
        if self.page == Page::Puzzles {
            return self.puzzles.round.flipped;
        }
        self.board().flipped
    }
    pub fn selected_square(&self) -> Option<usize> {
        if self.page == Page::Puzzles {
            return self.puzzles.round.selected;
        }
        self.board().selected_square
    }
    pub fn promotion_pending(&self) -> Option<(usize, usize)> {
        self.board().promotion
    }
    pub fn compact_panel(&self) -> bool {
        self.board().compact_panel
    }

    /// Applies one presentation transition to the visible board. Returns
    /// whether a saved field changed.
    pub(crate) fn update_board(&mut self, intent: BoardIntent) -> bool {
        if self.training_active() {
            // Training owns its own unsaved board presentation.
            return self.training.board.apply(intent, Persisted::Nothing);
        }
        if self.page == Page::Play {
            if self.play.active.is_some() {
                self.update_match_board(intent)
            } else {
                self.play.idle.apply(intent, Persisted::Nothing)
            }
        } else {
            let persisted = if self.workspace.active.is_some() {
                Persisted::Everything
            } else {
                Persisted::Nothing
            };
            self.workspace.update_data(|data| {
                let changed = data.board.apply(intent, persisted);
                (changed, changed)
            })
        }
    }
    /// Applies one presentation transition to the selected match, whatever
    /// page is visible. Returns whether a saved field changed.
    pub(crate) fn update_match_board(&mut self, intent: BoardIntent) -> bool {
        let Some(index) = self
            .play
            .active
            .and_then(|key| self.play.session_index(key))
        else {
            return false;
        };
        self.play.sessions.update(index, |entry| {
            let changed = entry.board.apply(intent, crate::play::PlaySession::BOARD);
            (changed, changed)
        })
    }
    pub fn flip_board(&mut self) {
        self.update_board(BoardIntent::Flip);
        if self.page != Page::Play && !self.training_active() {
            self.follow_review_flip();
        }
    }
    pub fn clear_square_selection(&mut self) {
        self.update_board(BoardIntent::Select(None));
    }
    pub fn cancel_promotion(&mut self) {
        self.update_board(BoardIntent::CancelPromotion);
    }
    pub fn set_compact_panel(&mut self, compact: bool) {
        self.update_board(BoardIntent::SetCompact(compact));
    }

    // -- Analysis settings ---------------------------------------------------
    // Profile, depth and manual time belong to the active review, or to the
    // configure defaults while no review is active.

    pub fn profile(&self) -> Profile {
        self.workspace
            .active_review()
            .map_or(self.workspace.default_profile, |entry| entry.data.profile)
    }
    pub fn depth(&self) -> usize {
        self.workspace
            .active_review()
            .map_or(self.workspace.default_depth, |entry| entry.data.depth)
    }
    pub fn manual_time(&self) -> bool {
        self.workspace
            .active_review()
            .map_or(self.workspace.default_manual_time, |entry| {
                entry.data.manual_time
            })
    }
    pub fn set_profile(&mut self, profile: Profile) {
        self.workspace.update_settings(
            |data| &mut data.profile,
            |w| &mut w.default_profile,
            profile,
        );
    }
    pub fn set_depth(&mut self, depth: usize) {
        self.workspace
            .update_settings(|data| &mut data.depth, |w| &mut w.default_depth, depth);
    }
    pub fn set_manual_time(&mut self, manual_time: bool) {
        self.workspace.update_settings(
            |data| &mut data.manual_time,
            |w| &mut w.default_manual_time,
            manual_time,
        );
    }

    // -- Avatars -------------------------------------------------------------

    pub fn fixture_avatars(&mut self) {
        self.avatars = Some(crate::avatar::Avatars::new(
            std::sync::Arc::new(|| {}),
            None,
        ));
        if let Some(avatars) = &mut self.avatars {
            avatars.fixture("white");
        }
        let game = &mut self.data_mut().game;
        game.avatar_key = Some("white".into());
        game.ratings = [Some("1842".into()), Some("1768".into())];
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
}

/// Test-only write access to the visible board, resolved like [`State::board`].
#[cfg(test)]
impl State {
    pub fn board_mut(&mut self) -> &mut BoardView {
        if self.training_active() {
            return &mut self.training.board;
        }
        if self.page == Page::Play {
            match self
                .play
                .active
                .and_then(|key| self.play.session_index(key))
            {
                Some(i) => &mut self.play.sessions[i].board,
                None => &mut self.play.idle,
            }
        } else {
            &mut self.data_mut().board
        }
    }
}

#[cfg(test)]
#[path = "council_regression_tests.rs"]
mod council_regressions;

#[cfg(test)]
#[path = "state_regression_tests.rs"]
mod regression_tests;
