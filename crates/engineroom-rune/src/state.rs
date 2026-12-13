//! Typed navigation and view state. No engine or database work runs in UI handlers.
use crate::{
    game::{self, Game},
    review_data,
    session_style::SessionPresentation,
    variation::Variations,
};
use rune::{PointerPress, TextEdit};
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
pub(crate) use workspace::{RenderStatus, ReviewData, WorkspaceReview};

#[derive(Clone, Debug, PartialEq)]
enum HistoryOperation {
    List,
    Page { created_at: String, id: i64 },
    Open { id: i64, reanalyze: bool },
}

#[cfg(test)]
#[path = "play_qa_tests.rs"]
mod play_qa_tests;
#[cfg(test)]
#[path = "review_concurrency_tests.rs"]
mod review_concurrency_tests;

#[path = "play_state.rs"]
mod play_state;

#[path = "session_state.rs"]
mod session_state;

/// Rune edits through &mut TextEdit, including paste, undo and replacement.
/// Any `&mut` access bumps `revision` — selection-only changes included —
/// so the checkpoint signature uses a cached hash of the text keyed by that
/// revision: a bump with unchanged text rehashes once and yields the same
/// signature (no spurious checkpoint), while idle polls never read the
/// draft's bytes.
pub struct DraftPgn {
    edit: TextEdit,
    revision: u64,
    resolved: std::cell::Cell<Option<(u64, u64)>>,
}

impl DraftPgn {
    /// Hash of the current text, recomputed only after a revision bump.
    pub(crate) fn signature_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        if let Some((revision, hash)) = self.resolved.get()
            && revision == self.revision
        {
            return hash;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.edit.text.hash(&mut hasher);
        let hash = hasher.finish();
        self.resolved.set(Some((self.revision, hash)));
        hash
    }
}

impl std::ops::Deref for DraftPgn {
    type Target = TextEdit;
    fn deref(&self) -> &TextEdit {
        &self.edit
    }
}

impl std::ops::DerefMut for DraftPgn {
    fn deref_mut(&mut self) -> &mut TextEdit {
        self.revision = self.revision.wrapping_add(1);
        &mut self.edit
    }
}

pub struct State {
    pub updater: crate::updater::Updater,
    pub startup: crate::startup::Startup,
    pub play: crate::play::Play,
    avatars: Option<crate::avatar::Avatars>,
    pub workspace: Vec<WorkspaceReview>,
    pub active_workspace: Option<u64>,
    // Slot for frame-time reads. The stable key remains authoritative.
    active_slot: usize,
    /// Global visual order of reviews and games across every folder.
    /// Folder membership lives on each session; moves and closes prune this list.
    pub session_order: Vec<crate::session_style::SessionKey>,
    pub session_drag: Option<crate::session_style::SessionDrag>,
    pub folder_menu: Option<(String, PointerPress)>,
    pub folder_editor: Option<crate::session_style::FolderEditor>,
    pub folder_name: TextEdit,
    /// Secondary-press target for the sidebar's context menu: session key and anchor point.
    pub session_menu: Option<(crate::session_style::SessionKey, PointerPress)>,
    next_workspace_key: u64,
    preference_store: Option<crate::preferences::Store>,
    preference_saved: Option<Preferences>,
    preference_queued: Option<Preferences>,
    pub preference_error: Option<String>,
    pub bridge: Option<crate::bridge::Bridge>,
    /// Global bridge failures with no owning review (backend startup and
    /// parse failures before registration). Per-review errors live in the
    /// entry's `ReviewData::bridge_error`; see `review_error`.
    pub bridge_error: Option<String>,
    export_pending: Option<u64>,
    export_outcome: Option<(u64, Result<(), String>)>,
    /// The single unregistered review draft (configure preview). Once a
    /// review registers, its data moves into its workspace entry and this
    /// resets to empty; `data()` resolves active-entry-or-draft.
    draft: ReviewData,
    pub page: Page,
    pub previous_page: Page,
    pub section: SettingsSection,
    pub preferences: Preferences,
    pub sidebar: PaneState,
    pub pgn: DraftPgn,
    pub import_source: ImportSource,
    pub import_error: Option<String>,
    pub file_loading: bool,
    file_context: Option<(Page, ImportSource, String)>,
    pub file_drag_over: bool,
    pub pending_picks: usize,
    pub file_dialog: Option<crate::file_dialog::FileDialog>,
    pub chess_username: TextEdit,
    pub chess_filter: TextEdit,
    pub chess_loading: bool,
    pub chess_searched: bool,
    pub chess_offset: usize,
    pub chess_games: Vec<engineroom_backend::imports::RemoteGame>,
    pub chess_selected: Option<usize>,
    chess_selected_key: Option<String>,
    pub chess_speed: usize,
    pub chess_cursor: Option<engineroom_backend::imports::Cursor>,
    pub chess_warning: Option<String>,
    pub chess_skipped: Option<String>,
    chess_request: u64,
    pub engine_probe: crate::engine_probe::Status,
    pub history_filter: TextEdit,
    pub history_confirm_delete: Option<i64>,
    pub history_delete_pending: bool,
    pub history_delete_error: Option<String>,
    pub history_focus_after_delete: bool,
    pub review_blur_focus_after_enter: bool,
    pub history: Vec<engineroom_backend::db::games::GameSummary>,
    pub history_cursor: Option<engineroom_backend::db::games::GameCursor>,
    pub history_total: i64,
    pub storage_stats: Option<engineroom_backend::db::stats::StorageStats>,
    pub storage_loading: bool,
    pub storage_error: Option<String>,
    pub storage_message: Option<String>,
    pub confirm_clear_history: bool,
    history_load_id: u64,
    pub history_loading: bool,
    pub history_error: Option<String>,
    history_operation: Option<HistoryOperation>,
    pub learning_side: LearningSide,
    pub analysis_settings_open: bool,
    pub review_sidebar: PaneState,
    pub playing: bool,
    pub clock: f64,
    pub next_step: f64,
    /// Configure-screen defaults, used while no review is active. The
    /// active review's own copies live in its entry; `profile()` and
    /// friends resolve entry-or-default accordingly.
    default_profile: Profile,
    default_depth: usize,
    default_manual_time: bool,
    pub select_open: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            updater: crate::updater::Updater::default(),
            startup: crate::startup::Startup::default(),
            play: crate::play::Play::default(),
            avatars: None,
            workspace: Vec::new(),
            active_workspace: None,
            active_slot: 0,
            session_order: Vec::new(),
            session_drag: None,
            folder_menu: None,
            folder_editor: None,
            folder_name: TextEdit::new(""),
            session_menu: None,
            next_workspace_key: 0,
            preference_store: None,
            preference_saved: None,
            preference_queued: None,
            preference_error: None,
            bridge: None,
            bridge_error: None,
            export_pending: None,
            export_outcome: None,
            draft: ReviewData::default(),
            page: Page::Home,
            previous_page: Page::Home,
            section: SettingsSection::Preferences,
            preferences: Preferences::default(),
            sidebar: PaneState::new(218.0).range(190.0, 290.0),
            pgn: DraftPgn {
                edit: TextEdit::new(""),
                revision: 0,
                resolved: std::cell::Cell::new(None),
            },
            import_source: ImportSource::Paste,
            import_error: None,
            file_loading: false,
            file_context: None,
            file_drag_over: false,
            pending_picks: 0,
            file_dialog: None,
            chess_username: TextEdit::new(""),
            chess_filter: TextEdit::new(""),
            chess_loading: false,
            chess_searched: false,
            chess_offset: 0,
            chess_games: Vec::new(),
            chess_selected: None,
            chess_selected_key: None,
            chess_speed: 0,
            chess_cursor: None,
            chess_warning: None,
            chess_skipped: None,
            chess_request: 0,
            engine_probe: crate::engine_probe::Status::Idle,
            history_filter: TextEdit::new(""),
            history_confirm_delete: None,
            history_delete_pending: false,
            history_delete_error: None,
            history_focus_after_delete: false,
            review_blur_focus_after_enter: false,
            history: Vec::new(),
            history_cursor: None,
            history_total: 0,
            storage_stats: None,
            storage_loading: false,
            storage_error: None,
            storage_message: None,
            confirm_clear_history: false,
            history_load_id: 0,
            history_loading: false,
            history_error: None,
            history_operation: None,
            learning_side: LearningSide::All,
            analysis_settings_open: false,
            review_sidebar: PaneState::new(352.0).range(304.0, 392.0),
            playing: false,
            clock: 0.0,
            next_step: 0.0,
            default_profile: Profile::Fast,
            default_depth: 20,
            default_manual_time: false,
            select_open: false,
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
        match self.active_review() {
            Some(entry) => entry.data.profile,
            None => self.default_profile,
        }
    }
    pub fn profile_mut(&mut self) -> &mut Profile {
        if let Some(index) = self.selected_slot() {
            &mut self.workspace[index].data.profile
        } else {
            &mut self.default_profile
        }
    }
    pub fn depth(&self) -> usize {
        match self.active_review() {
            Some(entry) => entry.data.depth,
            None => self.default_depth,
        }
    }
    pub fn depth_mut(&mut self) -> &mut usize {
        if let Some(index) = self.selected_slot() {
            &mut self.workspace[index].data.depth
        } else {
            &mut self.default_depth
        }
    }
    pub fn manual_time(&self) -> bool {
        match self.active_review() {
            Some(entry) => entry.data.manual_time,
            None => self.default_manual_time,
        }
    }
    pub fn manual_time_mut(&mut self) -> &mut bool {
        if let Some(index) = self.selected_slot() {
            &mut self.workspace[index].data.manual_time
        } else {
            &mut self.default_manual_time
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
    pub fn setup_preferences(&mut self, wake: rune::Waker) {
        match crate::desktop_paths::data_dir() {
            Ok(base) => {
                if let Err(error) = crate::preference_migration::migrate_first_launch(&base) {
                    self.preference_error = Some(error);
                }
                let (store, initial) =
                    crate::preferences::Store::open(base.join("preferences.json"), move || {
                        (wake)()
                    });
                match initial {
                    Ok(Some(preferences)) => {
                        self.chess_username
                            .replace_text(&preferences.chess_username);
                        self.preferences = preferences.clone();
                        self.preference_saved = Some(preferences);
                    }
                    Ok(None) => {}
                    Err(error) => self.preference_error = Some(error),
                }
                self.preference_store = Some(store);
            }
            Err(error) => {
                self.preference_error =
                    Some(format!("Diretório de preferências indisponível: {error}"));
            }
        }
    }
    fn poll_preferences(&mut self) -> bool {
        let Some(store) = &self.preference_store else {
            return false;
        };
        let mut changed = false;
        for event in store.drain() {
            match event {
                // The ACK carries the exact snapshot that reached disk. Advance
                // the checkpoint only here; enqueueing is not a save.
                Ok(saved) => {
                    self.preference_saved = Some(saved.clone());
                    if self.preference_queued.as_ref() == Some(&saved) {
                        self.preference_queued = None;
                    }
                    if self.preference_saved.as_ref() == Some(&self.preferences) {
                        self.preference_error = None;
                    }
                    changed = true;
                }
                // Recoverable: the worker keeps retrying the same snapshot with
                // backoff. Do not re-enqueue from the UI thread or we would spin.
                Err(error) => {
                    self.preference_error = Some(error);
                    changed = true;
                }
            }
        }
        if self
            .preference_queued
            .as_ref()
            .or(self.preference_saved.as_ref())
            != Some(&self.preferences)
        {
            store.save(self.preferences.clone());
            self.preference_queued = Some(self.preferences.clone());
        }
        changed
    }

    #[cfg(test)]
    pub(crate) fn set_preference_store(&mut self, store: crate::preferences::Store) {
        self.preference_store = Some(store);
    }
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.preferences.appearance = appearance;
    }
    pub fn toggle_live_engine(&mut self) {
        self.preferences.live_engine = !self.preferences.live_engine;
    }
    pub(crate) fn live_ready(&self) -> bool {
        let data = self.data();
        data.real_result.is_some() || (data.real_progress.is_some() && data.live_during_review)
    }
    pub(crate) fn allows_live_during_review(
        bridge: &crate::bridge::Bridge,
        config: &engineroom_backend::review::types::ReviewConfig,
    ) -> bool {
        bridge.scheduler() == engineroom_backend::review::session::SchedulerMode::Native
            && config.initial_result.is_none()
            && config.analysis_kind != engineroom_backend::review::types::AnalysisKind::Manual
    }
    pub fn file_picker_available(&self) -> bool {
        self.file_dialog.is_some() || self.startup.enabled()
    }
    pub fn start_review(&mut self) {
        use engineroom_backend::{
            db::mode::Mode,
            review::{
                core,
                types::{AnalysisKind, EngineTier, ReviewConfig},
            },
        };
        // Configure choices come from the outgoing review when one is
        // active (the values previously retained in `State`), else from
        // the configure defaults.
        let (profile, depth, manual_time) = (self.profile(), self.depth(), self.manual_time());
        let inherited_flipped = self.flipped();
        self.clear_active_review();
        let game = match core::extract(&self.pgn.text) {
            Ok(game) => game,
            Err(e) => {
                self.bridge_error = Some(e.to_string());
                self.navigate(Page::Review);
                return;
            }
        };
        let config = ReviewConfig {
            pgn: self.pgn.text.clone(),
            meta: game.meta,
            engine: EngineTier {
                id: "custom".into(),
                depth: depth as u32,
                label: String::new(),
                hint: String::new(),
            },
            mode: if manual_time { Mode::Time } else { Mode::Depth },
            analysis_kind: match profile {
                Profile::Fast => AnalysisKind::Fast,
                Profile::Deep => AnalysisKind::Deep,
                Profile::Manual => AnalysisKind::Manual,
            },
            movetime_ms: manual_time.then_some((self.preferences.search_seconds * 1000) as u32),
            lines: self.preferences.lines as u32,
            initial_result: None,
        };
        // Configure already owns the validated game, including the avatar
        // associated with a remote import. Move it into the entry unchanged.
        if self.page != Page::Configure {
            let parsed = match crate::game::parse(&self.pgn.text) {
                Ok(game) => game,
                Err(error) => {
                    self.bridge_error = Some(error);
                    self.navigate(Page::Review);
                    return;
                }
            };
            self.draft = ReviewData {
                game: parsed,
                flipped: inherited_flipped,
                ..ReviewData::default()
            };
        }
        self.bridge_error = None;
        self.register_review(config.clone());
        let id = workspace::next_session_id();
        if let Some(bridge) = &self.bridge {
            let live_during_review = Self::allows_live_during_review(bridge, &config);
            match bridge.open(&id, config) {
                Ok(()) => {
                    let data = self.data_mut();
                    data.session.open(id);
                    data.bridge_error = None;
                    data.live_during_review = live_during_review;
                    data.real_progress = Some((0, data.game.moves.len() + 1));
                }
                Err(e) => {
                    let data = self.data_mut();
                    data.live_during_review = false;
                    data.bridge_error = Some(e);
                }
            }
        } else {
            let data = self.data_mut();
            data.live_during_review = false;
            data.bridge_error = Some("Serviço de análise indisponível.".into());
        }
        self.navigate(Page::Review);
    }
    pub fn cancel_review(&mut self) {
        if let Some(id) = self.data_mut().session.close()
            && let Some(bridge) = &self.bridge
        {
            bridge.close(id);
        }
        let data = self.data_mut();
        data.real_progress = None;
        data.live_positions.clear();
        data.live_running = false;
        data.live_error = None;
        data.live_during_review = false;
        data.live_key = None;
    }
    pub fn can_export_pgn(&self) -> bool {
        self.data().real_result.is_some() && self.active_workspace.is_some()
    }

    pub fn export_busy(&self) -> bool {
        self.export_pending.is_some()
    }

    pub fn export_in_progress(&self) -> bool {
        self.export_busy() && self.export_pending == self.active_workspace
    }

    pub fn export_outcome(&self) -> Option<&Result<(), String>> {
        let (key, outcome) = self.export_outcome.as_ref()?;
        (Some(*key) == self.active_workspace).then_some(outcome)
    }

    pub fn export_pgn(&mut self) {
        if self.export_busy() {
            return;
        }
        let Some(bridge) = self.bridge.as_ref() else {
            return;
        };
        let Some(review) = self.data().real_result.clone() else {
            return;
        };
        let Some(entry) = self
            .workspace
            .iter()
            .find(|entry| Some(entry.key) == self.active_workspace)
        else {
            return;
        };
        self.export_pending = Some(entry.key);
        self.export_outcome = None;
        bridge.export_pgn(entry.config.pgn.clone(), review);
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
        let lifecycle = self
            .bridge
            .as_ref()
            .map_or_else(Vec::new, |bridge| bridge.drain_lifecycle());
        let files = self
            .bridge
            .as_ref()
            .map_or_else(Vec::new, |bridge| bridge.drain_files());
        let picks = self
            .file_dialog
            .as_ref()
            .map_or_else(Vec::new, |dialog| dialog.drain());
        let data = self
            .bridge
            .as_ref()
            .map_or_else(Vec::new, |bridge| bridge.drain_data());
        let imports = self
            .bridge
            .as_ref()
            .map_or_else(Vec::new, |bridge| bridge.drain_imports());
        let mut changed = preferences_changed | avatars_changed;
        for event in imports {
            if event.request_id != self.chess_request.to_string() {
                continue;
            }
            self.chess_loading = false;
            match event.body {
                engineroom_backend::imports::EventBody::Completed { result } => {
                    self.append_chess_page(result);
                }
                engineroom_backend::imports::EventBody::Error { error } => {
                    self.import_error = Some(error.to_string())
                }
            }
            changed = true;
        }
        for event in data {
            match event {
                crate::bridge::DataEvent::PgnExport(result) => {
                    if let Some(key) = self.export_pending.take() {
                        self.export_outcome = result.transpose().map(|outcome| (key, outcome));
                    }
                }
                crate::bridge::DataEvent::Probe(result) => {
                    self.engine_probe = match result {
                        Ok(name) => crate::engine_probe::Status::Success(name),
                        Err(error) => crate::engine_probe::Status::Error(error),
                    };
                }
                crate::bridge::DataEvent::PlayAid(request, result) => {
                    self.receive_play_aid(request, result)
                }
                crate::bridge::DataEvent::PlayMove(request, result) => {
                    self.receive_play_move(request, result)
                }
                crate::bridge::DataEvent::Deleted(id, result) => {
                    self.history_delete_pending = false;
                    match result {
                        Ok(()) => {
                            self.history.retain(|game| game.id != id);
                            self.history_total = self.history_total.saturating_sub(1);
                            if self.history_confirm_delete == Some(id) {
                                self.history_confirm_delete = None;
                                self.history_focus_after_delete = true;
                            }
                            self.history_delete_error = None;
                        }
                        Err(error) => self.history_delete_error = Some(error),
                    }
                }
                crate::bridge::DataEvent::Games(Ok(page), append) => {
                    self.apply_history_page(page, append);
                }
                crate::bridge::DataEvent::Storage(result) => {
                    self.storage_loading = false;
                    match result {
                        Ok(stats) => self.storage_stats = Some(stats),
                        Err(error) => self.storage_error = Some(error),
                    }
                }
                crate::bridge::DataEvent::Cleared(result, history) => {
                    self.storage_loading = false;
                    match result {
                        Ok(()) => {
                            self.storage_message = Some(
                                if history {
                                    "Histórico apagado."
                                } else {
                                    "Cache limpo."
                                }
                                .into(),
                            );
                            if history {
                                self.history.clear();
                                self.history_cursor = None;
                                self.history_total = 0;
                            }
                            self.refresh_storage();
                        }
                        Err(error) => self.storage_error = Some(error),
                    }
                }
                crate::bridge::DataEvent::Game(result, reanalyze, request_id) => {
                    self.apply_history_load(request_id, result, reanalyze);
                }
                crate::bridge::DataEvent::Games(Err(error), append) => {
                    self.history_loading = false;
                    self.history_error = Some(error);
                    if !matches!(
                        self.history_operation,
                        Some(HistoryOperation::List | HistoryOperation::Page { .. })
                    ) {
                        self.history_operation = if append {
                            self.history_cursor
                                .as_ref()
                                .map(|cursor| HistoryOperation::Page {
                                    created_at: cursor.created_at.clone(),
                                    id: cursor.id,
                                })
                        } else {
                            Some(HistoryOperation::List)
                        };
                    }
                }
            }
            changed = true;
        }
        for result in files {
            self.file_loading = false;
            changed = true;
            if self.file_context.take()
                != Some((self.page, self.import_source, self.pgn.text.clone()))
            {
                continue;
            }
            match result {
                Ok(pgn) => {
                    self.pgn.replace_text(&pgn);
                    self.prepare();
                }
                Err(error) => self.import_error = Some(error),
            }
            changed = true;
        }
        for result in picks {
            changed = true;
            self.pending_picks = self.pending_picks.saturating_sub(1);
            match result {
                Ok(Some(path))
                    if self.file_context.as_ref()
                        == Some(&(self.page, self.import_source, self.pgn.text.clone())) =>
                {
                    self.read_pgn_path(path);
                }
                Ok(_) => {}
                Err(error) => self.import_error = Some(format!("Seletor de arquivos: {error}")),
            }
        }
        // Direct routing: every event goes straight to the entry that owns
        // its session, active or background, with no state swapping.
        for event in lifecycle {
            changed |= self.apply_lifecycle(event);
        }
        for envelope in events {
            changed |= self.apply_review_envelope(envelope);
        }
        self.sync_live();
        changed
    }
    fn sync_live(&mut self) {
        use engineroom_backend::review::types::{LiveRequest, LiveSettings};
        if self.page != Page::Review || self.active_workspace.is_none() {
            return;
        }
        let data = self.data();
        let Some(id) = data.session.id().map(str::to_owned) else {
            return;
        };
        if matches!(
            data.session.phase,
            crate::review_session::Phase::Closing | crate::review_session::Phase::Closed
        ) {
            return;
        }
        let fen = self.current_fen().to_owned();
        let node_id = self.variation_node_id();
        let data = self.data();
        let source_fen = data.active_variation.and_then(|i| {
            let v = &data.variations[i];
            v.cursor
                .checked_sub(1)
                .map(|j| data.variations.node(i, j).fen.clone())
        });
        let source_analysis = source_fen
            .as_deref()
            .and_then(|fen| self.analysis_for_fen(fen))
            .cloned();
        let settings = LiveSettings {
            search_seconds: self.preferences.search_seconds as u32,
            lines: self.preferences.lines as u32,
            threads_auto: self.preferences.threads_auto,
            threads: self.preferences.threads as u32,
            memory_mb: self.preferences.hash_mb as u32,
            move_feedback_enabled: self.preferences.feedback,
            fast_pass: self.playing,
        };
        let key = format!(
            "{fen}:{node_id:?}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.preferences.live_engine,
            self.preferences.search_seconds,
            self.preferences.lines,
            self.preferences.threads_auto,
            self.preferences.threads,
            self.preferences.hash_mb,
            self.preferences.feedback,
            self.playing
        );
        if self.data().live_key.as_ref() == Some(&key) {
            return;
        }
        self.data_mut().live_key = Some(key);
        let request_id = self.data_mut().session.invalidate_live();
        let ready = self.live_ready();
        let live_engine = self.preferences.live_engine;
        {
            let data = self.data_mut();
            data.live_running = live_engine && ready;
            data.live_error = None;
        }
        if let Some(bridge) = &self.bridge {
            if live_engine && ready {
                let request = LiveRequest {
                    fen,
                    variation_node_id: node_id,
                    source_fen,
                    source_analysis,
                };
                if let Err(error) = bridge.analyze(&id, request_id, request, settings) {
                    self.stop_live_with_error(error);
                }
            } else if self.data().real_result.is_some() {
                // A live search is only ever submitted once the initial review
                // completed. Cancelling while it is still running would park the
                // bridge actor behind that review's `finished` acknowledgement
                // and block a queued Close. The request ID was invalidated above
                // for latest-wins/stale rejection; with no review result there is
                // no live work to stop, so no cancel intent is enqueued.
                bridge.cancel_live(id, request_id);
            }
        }
    }
    fn stop_live_with_error(&mut self, error: String) {
        self.data_mut().stop_live_with_error(error);
        self.playing = false;
    }
    pub fn classification(&self, ply: usize) -> Option<review_data::Classification> {
        if ply == 0 {
            return None;
        }

        let moves = &self.data().real_result.as_ref()?.moves;
        let class = moves
            .get(ply - 1)
            .filter(|m| m.played.ply == ply)
            .or_else(|| moves.iter().find(|m| m.played.ply == ply))?
            .classification;
        Some(display_classification(class))
    }

    pub(crate) fn invalidate_history_load(&mut self) {
        self.history_load_id = self
            .history_load_id
            .checked_add(1)
            .expect("history request ID exhausted");
        self.history_loading = false;
    }
    pub(crate) fn apply_history_load(
        &mut self,
        request_id: u64,
        result: Result<Option<Box<engineroom_backend::review::types::ReviewConfig>>, String>,
        reanalyze: bool,
    ) {
        if request_id != self.history_load_id {
            return;
        }
        match result {
            Ok(Some(mut config)) => {
                self.history_loading = false;
                match game::parse(&config.pgn) {
                    Ok(mut game) => {
                        self.history_error = None;
                        self.history_operation = None;
                        let key = crate::avatar::game_key(&config.pgn);
                        if let Some(avatars) = &mut self.avatars {
                            for side in 0..2 {
                                avatars.request(&key, side, None);
                            }
                        }
                        game.avatar_key = Some(key);
                        let inherited_flipped = self.flipped();
                        self.clear_active_review();
                        self.draft = ReviewData {
                            game,
                            flipped: inherited_flipped,
                            ..ReviewData::default()
                        };
                        self.bridge_error = None;
                        // The seed belongs to the engine request. The entry keeps
                        // only the settings and receives its result via events.
                        let seed = config.initial_result.take();
                        self.register_review((*config).clone());
                        if !reanalyze {
                            config.initial_result = seed;
                        }
                        let id = workspace::next_session_id();
                        if let Some(bridge) = &self.bridge {
                            let live_during_review =
                                Self::allows_live_during_review(bridge, &config);
                            match bridge.open(&id, *config) {
                                Ok(()) => {
                                    let data = self.data_mut();
                                    data.session.open(id);
                                    data.live_during_review = live_during_review;
                                    data.real_progress = Some((0, data.game.moves.len() + 1));
                                }
                                Err(e) => {
                                    let data = self.data_mut();
                                    data.live_during_review = false;
                                    data.bridge_error = Some(e);
                                }
                            }
                        }
                        self.navigate(Page::Review);
                    }
                    Err(error) => self.history_error = Some(error),
                }
            }
            Ok(None) => {
                self.history_loading = false;
                self.history_error = Some("Partida não encontrada.".into());
            }
            Err(error) => {
                self.history_loading = false;
                self.history_error = Some(error);
            }
        }
    }
    pub fn navigate(&mut self, page: Page) {
        self.session_drag = None;
        self.session_menu = None;
        self.folder_editor = None;
        self.folder_menu = None;
        if page != self.page {
            self.file_context = None;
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
            self.review_blur_focus_after_enter = true;
        }
        self.page = page;
        self.playing = false;
        self.analysis_settings_open = false;
        self.select_open = false;
        self.confirm_clear_history = false;
        // Promotions need no restore: each review entry and each match owns
        // its pending promotion, and the page-aware accessors resolve it.
    }
    pub(crate) fn apply_history_page(
        &mut self,
        page: engineroom_backend::db::games::GamePage,
        append: bool,
    ) {
        self.history_loading = false;
        self.history_error = None;
        self.history_operation = None;
        self.history_total = page.total;
        if append {
            for game in page.games {
                if !self.history.iter().any(|existing| existing.id == game.id) {
                    self.history.push(game);
                }
            }
        } else {
            self.history = page.games;
        }
        self.history_cursor = page.next_cursor;
    }
    fn run_history_operation(&mut self, operation: HistoryOperation) {
        if self.history_loading {
            return;
        }
        self.history_operation = Some(operation.clone());
        let result = match (&self.bridge, operation) {
            (Some(bridge), HistoryOperation::List) => bridge.list_games(None),
            (Some(bridge), HistoryOperation::Page { created_at, id }) => {
                bridge.list_games(Some(engineroom_backend::db::games::GameCursor {
                    created_at,
                    id,
                }))
            }
            (Some(bridge), HistoryOperation::Open { id, reanalyze }) => {
                bridge.load_game(id, reanalyze, self.history_load_id)
            }
            (None, _) => {
                self.history_error = None;
                return;
            }
        };
        match result {
            Ok(()) => {
                self.history_loading = true;
                self.history_error = None;
            }
            Err(error) => self.history_error = Some(error),
        }
    }
    pub fn refresh_history(&mut self) {
        self.run_history_operation(HistoryOperation::List);
    }
    pub fn next_history(&mut self) {
        if let Some(cursor) = &self.history_cursor {
            self.run_history_operation(HistoryOperation::Page {
                created_at: cursor.created_at.clone(),
                id: cursor.id,
            });
        }
    }
    pub(crate) fn history_error_context(&self) -> &'static str {
        match self.history_operation {
            Some(HistoryOperation::List) => "Não foi possível carregar o histórico",
            Some(HistoryOperation::Page { .. }) => "Não foi possível carregar mais partidas",
            Some(HistoryOperation::Open {
                reanalyze: false, ..
            }) => "Não foi possível abrir a partida",
            Some(HistoryOperation::Open {
                reanalyze: true, ..
            }) => "Não foi possível reanalisar a partida",
            None => "Erro no histórico",
        }
    }
    pub fn retry_history(&mut self) {
        if let Some(operation) = self.history_operation.clone() {
            if matches!(operation, HistoryOperation::Open { .. }) {
                self.invalidate_history_load();
            }
            self.run_history_operation(operation);
        }
    }
    pub fn refresh_storage(&mut self) {
        if let Some(bridge) = &self.bridge {
            match bridge.storage_stats() {
                Ok(()) => {
                    self.storage_loading = true;
                    self.storage_error = None;
                }
                Err(e) => self.storage_error = Some(e),
            }
        }
    }
    pub fn request_clear_history(&mut self) {
        if self.storage_loading {
            return;
        }
        self.confirm_clear_history = true;
        self.storage_message = None;
    }
    pub fn cancel_clear_history(&mut self) {
        self.confirm_clear_history = false;
    }
    pub fn clear_storage(&mut self, history: bool) {
        if self.storage_loading {
            return;
        }
        self.confirm_clear_history = false;
        if let Some(bridge) = &self.bridge {
            let result = if history {
                bridge.clear_history()
            } else {
                bridge.clear_cache()
            };
            match result {
                Ok(()) => {
                    self.storage_loading = true;
                    self.storage_error = None;
                    self.storage_message = None;
                }
                Err(e) => self.storage_error = Some(e),
            }
        }
    }
    pub fn history_open(&mut self, id: i64, reanalyze: bool) {
        self.invalidate_history_load();
        self.run_history_operation(HistoryOperation::Open { id, reanalyze });
    }
    pub fn start_engine_probe(&mut self) {
        if matches!(self.engine_probe, crate::engine_probe::Status::Running) {
            return;
        }
        if let Some(bridge) = &self.bridge {
            self.engine_probe = crate::engine_probe::Status::Running;
            bridge.start_probe();
        } else {
            self.engine_probe =
                crate::engine_probe::Status::Error("Serviço de motor indisponível.".into());
        }
    }
    pub fn request_history_delete(&mut self, id: i64) {
        if !self.history_delete_pending {
            self.history_confirm_delete = Some(id);
            self.history_delete_error = None;
        }
    }
    pub fn cancel_history_delete(&mut self) {
        if !self.history_delete_pending {
            self.history_confirm_delete = None;
            self.history_delete_error = None;
        }
    }
    pub fn confirm_history_delete(&mut self) {
        if self.history_delete_pending {
            return;
        }
        let Some(id) = self.history_confirm_delete else {
            return;
        };
        let result = self
            .bridge
            .as_ref()
            .ok_or_else(|| "Histórico indisponível".to_string())
            .and_then(|bridge| bridge.delete_game(id));
        match result {
            Ok(()) => {
                self.history_delete_pending = true;
                self.history_delete_error = None;
            }
            Err(error) => self.history_delete_error = Some(error),
        }
    }
    pub fn open_settings(&mut self) {
        if self.page != Page::Settings {
            self.previous_page = self.page;
            self.navigate(Page::Settings);
        }
    }
    pub fn cancel_chesscom(&mut self) {
        if let Some(bridge) = &self.bridge {
            bridge.cancel_chesscom(self.chess_request.to_string());
        }
        self.chess_request += 1;
        self.chess_loading = false;
    }
    pub fn select_import_source(&mut self, source: ImportSource) {
        if source != self.import_source {
            self.file_context = None;
        }
        self.cancel_chesscom();
        self.import_source = source;
        self.import_error = None;
        self.file_drag_over = false;
        if source == ImportSource::ChessCom
            && !self.preferences.chess_username.is_empty()
            && self.chess_games.is_empty()
            && !self.chess_searched
        {
            self.search_chesscom();
        }
    }
    pub fn chess_username_changed(&mut self) {
        self.chess_filter.replace_text("");
        self.chess_searched = false;
        self.chess_selected = None;
        self.chess_selected_key = None;
        self.cancel_chesscom();
        self.chess_games.clear();
        self.chess_offset = 0;
        self.chess_cursor = None;
        self.chess_warning = None;
        self.chess_skipped = None;
        self.import_error = None;
    }
    pub fn forget_chesscom(&mut self) {
        self.preferences.chess_username.clear();
        self.chess_username.replace_text("");
        self.chess_username_changed();
    }
    pub fn search_chesscom(&mut self) {
        self.chess_filter.replace_text("");
        self.chess_searched = false;
        self.chess_selected = None;
        self.chess_selected_key = None;
        self.chess_games.clear();
        self.chess_offset = 0;
        self.chess_cursor = None;
        self.start_chess_search(None);
    }
    fn append_chess_page(&mut self, result: engineroom_backend::imports::SearchResult) {
        // Keep PGN memory and the number of Rune rows bounded independently
        // of how far the user has paged. The cursor always follows the last
        // game examined by the backend, including skipped variants.
        const WINDOW: usize = 100;
        self.chess_searched = true;
        self.preferences.chess_username = self.chess_username.text.trim().to_owned();
        self.chess_games.extend(result.items);
        let removed = self.chess_games.len().saturating_sub(WINDOW);
        if removed > 0 {
            self.chess_games.drain(..removed);
            self.chess_offset += removed;
            self.chess_selected = self.chess_selected.and_then(|i| i.checked_sub(removed));
            // A filter can hide the selection while its game is still in the window.
            if let Some(key) = &self.chess_selected_key
                && !self
                    .chess_games
                    .iter()
                    .any(|game| chess_game_key(game) == *key)
            {
                self.chess_selected_key = None;
            }
        }
        self.chess_cursor = result.next_cursor;
        self.chess_skipped = (result.skipped_invalid > 0 || result.skipped_unsupported > 0)
            .then(|| format!("Partidas ignoradas nesta busca · Inválidas: {} · Modalidades não suportadas: {}", result.skipped_invalid, result.skipped_unsupported));
        self.chess_warning = result.warning.map(|e| e.to_string());
    }

    pub fn next_chesscom(&mut self) {
        if self.chess_loading {
            return;
        }
        // Keep the cursor while the request is pending: a cancel or an error must
        // leave "Mais partidas" available to retry the same page. A successful
        // completion replaces it with the next cursor.
        if let Some(cursor) = self.chess_cursor.clone() {
            self.start_chess_search(Some(cursor));
        }
    }
    fn start_chess_search(&mut self, cursor: Option<engineroom_backend::imports::Cursor>) {
        self.cancel_chesscom();
        self.import_error = None;
        // A fresh search clears stale feedback; a pagination retry keeps the
        // previous warning until the new page settles, so a failure does not
        // erase what the loaded games already reported.
        if cursor.is_none() {
            self.chess_warning = None;
            self.chess_skipped = None;
        }
        let request = engineroom_backend::imports::SearchRequest {
            owner: "window".into(),
            request_id: self.chess_request.to_string(),
            username: self.chess_username.text.trim().into(),
            cursor,
        };
        match self
            .bridge
            .as_ref()
            .ok_or_else(|| "Serviço de importação indisponível.".to_string())
            .and_then(|bridge| bridge.search_chesscom(request))
        {
            Ok(()) => self.chess_loading = true,
            Err(error) => {
                self.chess_loading = false;
                self.import_error = Some(error);
            }
        }
    }
    pub fn select_chesscom(&mut self, index: usize) {
        if self.avatars.is_none()
            && let Some(wake) = &self.startup.wake
        {
            self.setup_avatars(wake.clone());
        }
        if let Some(game) = self.chess_games.get(index) {
            let players = [game.white.username.clone(), game.black.username.clone()];
            self.pgn.replace_text(&game.pgn);
            self.cancel_chesscom();
            self.prepare();
            if self.page == Page::Configure {
                let key = crate::avatar::game_key(&self.pgn.text);
                if let Some(avatars) = &mut self.avatars {
                    for (side, name) in players.iter().enumerate() {
                        avatars.request(&key, side, Some(name));
                    }
                }
                self.data_mut().game.avatar_key = Some(key);
            }
        }
    }
    pub fn chess_select(&mut self, index: usize) {
        if let Some(game) = self.chess_games.get(index) {
            self.chess_selected = Some(index);
            self.chess_selected_key = Some(chess_game_key(game));
        }
    }
    pub fn chess_sync_selection(&mut self, speed: usize, query: &str) {
        let query = query.trim().to_lowercase();
        let Some(key) = self.chess_selected_key.as_deref() else {
            self.chess_selected = None;
            return;
        };
        self.chess_selected = self.chess_games.iter().position(|game| {
            chess_game_key(game) == key
                && (speed == 0
                    || game.time_class.as_deref()
                        == Some(["", "bullet", "blitz", "rapid", "daily"][speed]))
                && (query.is_empty()
                    || game.white.username.to_lowercase().contains(&query)
                    || game.black.username.to_lowercase().contains(&query))
        });
    }
    pub fn pick_pgn_file(&mut self) {
        if self.file_dialog.is_none()
            && let Some(wake) = &self.startup.wake
        {
            let wake = wake.clone();
            match crate::file_dialog::FileDialog::new(move || wake()) {
                Ok(dialog) => self.file_dialog = Some(dialog),
                Err(error) => {
                    self.import_error = Some(format!("Seletor de arquivos: {error}"));
                    return;
                }
            }
        }
        let Some(dialog) = &self.file_dialog else {
            self.import_error = Some("Seletor de arquivos indisponível.".into());
            return;
        };
        match dialog.request() {
            Ok(()) => {
                self.pending_picks += 1;
                self.file_context = Some((self.page, self.import_source, self.pgn.text.clone()));
                self.import_error = None;
            }
            Err(error) => self.import_error = Some(format!("Seletor de arquivos: {error}")),
        }
    }
    pub fn drop_pgn_files(&mut self, files: &[std::path::PathBuf]) {
        if self.file_loading || self.pending_picks > 0 {
            return;
        }
        if let [path] = files {
            self.read_pgn_path(path.clone());
        } else {
            self.import_error = Some("Escolha apenas um arquivo PGN.".into());
        }
    }
    fn read_pgn_path(&mut self, path: std::path::PathBuf) {
        if !crate::file_dialog::accepts_pgn_path(&path) {
            self.import_error = Some("Escolha um arquivo com extensão .pgn ou .txt.".into());
            return;
        }
        match self
            .bridge
            .as_ref()
            .ok_or_else(|| "Serviço de importação indisponível.".to_string())
            .and_then(|bridge| bridge.read_file(path))
        {
            Ok(()) => {
                self.file_loading = true;
                self.file_context = Some((self.page, self.import_source, self.pgn.text.clone()));
                self.import_error = None;
            }
            Err(error) => self.import_error = Some(error),
        }
    }
    pub fn prepare(&mut self) {
        match game::parse(&self.pgn.text) {
            Ok(game) => {
                let flipped = self.flipped();
                self.clear_active_review();
                self.draft = ReviewData {
                    game,
                    flipped,
                    ..ReviewData::default()
                };
                self.import_error = None;
                self.navigate(Page::Configure);
            }
            Err(error) => self.import_error = Some(error),
        }
    }

    pub fn go_to(&mut self, ply: usize) {
        if self.page == Page::Play {
            self.play_go_to(ply);
            return;
        }
        let has_bridge = self.bridge.is_some();
        let sound_on = self.preferences.sound;
        let data = self.data_mut();
        data.promotion_pending = None;
        let previous_ply = data.ply;
        let was_mainline = data.active_variation.is_none();
        data.ply = ply.min(data.game.moves.len());
        let new_ply = data.ply;
        let sound_move = new_ply
            .checked_sub(1)
            .and_then(|i| data.game.moves.get(i))
            .map(|m| m.to_owned());
        let sound = if was_mainline && has_bridge {
            crate::audio::forward_sound(previous_ply, new_ply, sound_move.as_deref(), sound_on)
        } else {
            None
        };
        if let Some(sound) = sound {
            crate::audio::play(sound, self.preferences.volume);
        }
        self.playing = false;
        let data = self.data_mut();
        data.active_variation = None;
        data.selected_square = None;
        data.selected_candidate = 0;
    }
    pub fn go_to_variation(&mut self, index: usize, cursor: usize) {
        self.playing = false;
        let data = self.data_mut();
        let Some(variation) = data.variations.get_mut(index) else {
            return;
        };
        variation.cursor = cursor.min(variation.len());
        data.ply = variation.root_ply;
        data.active_variation = Some(index);
        data.selected_square = None;
        data.selected_candidate = 0;
    }
    pub fn next(&mut self) {
        if self.page == Page::Play {
            self.play_go_to(self.play.cursor() + 1);
            return;
        }
        self.playing = false;
        let data = self.data_mut();
        data.selected_square = None;
        data.selected_candidate = 0;
        if let Some(index) = data.active_variation {
            let v = &mut data.variations[index];
            v.cursor = (v.cursor + 1).min(v.len());
        } else {
            let ply = data.ply;
            self.go_to(ply + 1);
        }
    }
    pub fn previous(&mut self) {
        if self.page == Page::Play {
            self.play_go_to(self.play.cursor().saturating_sub(1));
            return;
        }
        self.playing = false;
        let data = self.data_mut();
        data.selected_square = None;
        data.selected_candidate = 0;
        if let Some(index) = data.active_variation {
            if let Some((parent, cursor)) = data.variations[index].branch_from
                && data.variations[index].cursor <= cursor
            {
                self.go_to_variation(parent, cursor);
                self.previous();
                return;
            }
            if data.variations[index].cursor == 0 {
                let root_ply = data.variations[index].root_ply;
                self.go_to(root_ply);
                self.previous();
                return;
            }
            let v = &mut data.variations[index];
            v.cursor = v.cursor.saturating_sub(1);
        } else {
            let ply = data.ply;
            self.go_to(ply.saturating_sub(1));
        }
    }
    pub fn first(&mut self) {
        if self.page == Page::Play {
            self.play_go_to(0);
            return;
        }
        self.playing = false;
        let data = self.data_mut();
        data.selected_candidate = 0;
        data.selected_square = None;
        if let Some(i) = data.active_variation {
            data.variations[i].cursor = data.variations[i]
                .branch_from
                .map_or(0, |(_, cursor)| cursor);
            self.playing = false;
        } else {
            self.go_to(0);
        }
    }
    pub fn last(&mut self) {
        if self.page == Page::Play {
            self.play_go_to(self.play.game().map_or(0, |g| g.moves.len()));
            return;
        }
        self.playing = false;
        let data = self.data_mut();
        data.selected_candidate = 0;
        data.selected_square = None;
        if let Some(i) = data.active_variation {
            data.variations[i].cursor = data.variations[i].len();
        } else {
            let len = data.game.moves.len();
            self.go_to(len);
        }
    }
    pub fn displayed_game(&self) -> &Game {
        if self.page == Page::Play
            && let Some(game) = self.play.game()
        {
            &game.game
        } else {
            &self.data().game
        }
    }
    pub fn position(&self) -> &Chess {
        if self.page == Page::Play
            && let Some(entry) = self.play.current()
        {
            return &entry.game.game.positions()[entry.cursor.min(entry.game.moves.len())];
        }
        let data = self.data();
        match data.active_variation {
            Some(i) => &data.variations.current(i).position,
            None => &data.game.positions()[data.ply],
        }
    }
    /// FEN of the current position from the flat mainline/variation arrays.
    pub(crate) fn current_fen(&self) -> &str {
        let data = self.data();
        match data.active_variation {
            Some(i) => &data.variations.current(i).fen,
            None => data.game.fen(data.ply),
        }
    }
    pub fn visible_variation_cursor(&self) -> Option<(usize, usize)> {
        self.data().visible_variation_cursor()
    }
    pub fn displayed_ply(&self) -> usize {
        let data = self.data();
        data.active_variation.map_or(data.ply, |i| {
            data.variations[i].root_ply + data.variations[i].cursor
        })
    }
    pub fn last_move(&self) -> Option<(usize, usize)> {
        if self.page == Page::Play {
            let entry = self.play.current()?;
            return entry
                .game
                .moves
                .get(entry.cursor.checked_sub(1)?)
                .copied()
                .map(review_data::squares);
        }
        let data = self.data();
        if let Some(i) = data.active_variation {
            let v = &data.variations[i];
            if let Some(j) = v.cursor.checked_sub(1) {
                return data
                    .variations
                    .node(i, j + 1)
                    .played
                    .map(review_data::squares);
            }
        }
        let index = data.ply.checked_sub(1)?;
        // Packed moves were decoded at parse time; no SAN re-parse per frame.
        // The SAN fallback only covers games assembled outside the parser
        // (incremental builders that push strings without recording packed).
        data.game
            .packed_move(index)
            .map(review_data::packed_squares)
            .or_else(|| {
                data.game
                    .moves
                    .get(index)
                    .and_then(|san| {
                        san.parse::<shakmaty::san::SanPlus>()
                            .ok()?
                            .san
                            .to_move(&data.game.positions()[index])
                            .ok()
                    })
                    .map(review_data::squares)
            })
    }
    fn variation_node_id(&self) -> Option<String> {
        self.data().variation_node_id()
    }
    #[cfg(test)]
    fn apply_variation_classification(
        &mut self,
        node_id: &str,
        classification: engineroom_backend::review::types::Classification,
    ) {
        self.data_mut()
            .apply_variation_classification(node_id, classification);
    }
    fn current_mainline_ply(&self) -> Option<usize> {
        let data = self.data();
        match data.active_variation {
            None => Some(data.ply),
            Some(index) => {
                let variation = &data.variations[index];
                (variation.cursor == 0).then_some(variation.root_ply)
            }
        }
    }
    fn original_analysis(
        &self,
        fen: &str,
        mainline_ply: Option<usize>,
    ) -> Option<&engineroom_backend::review::types::PositionAnalysis> {
        let positions = &self.data().real_result.as_ref()?.positions;
        mainline_ply
            .and_then(|ply| positions.get(ply).filter(|p| p.ply == ply && p.fen == fen))
            .or_else(|| positions.iter().find(|p| p.fen == fen))
    }
    fn analysis_for_fen(
        &self,
        fen: &str,
    ) -> Option<&engineroom_backend::review::types::PositionAnalysis> {
        let data = self.data();
        pick_position(
            self.original_analysis(fen, None),
            data.live_positions.get(fen),
        )
    }
    #[cfg(test)]
    pub fn position_analysis(
        &self,
    ) -> Option<&engineroom_backend::review::types::PositionAnalysis> {
        let fen = self.current_fen();
        let data = self.data();
        pick_position(
            self.original_analysis(fen, self.current_mainline_ply()),
            data.live_positions.get(fen),
        )
    }
    pub fn displayed_classification(&self) -> Option<review_data::Classification> {
        let data = self.data();
        if let Some((i, cursor)) = data.visible_variation_cursor() {
            let variation = data.variations.get(i)?;
            if cursor == 0 {
                return self.classification(variation.root_ply);
            }
            Some(display_classification(
                data.variations.node(i, cursor).class?,
            ))
        } else {
            self.classification(data.ply)
        }
    }
    fn candidate_analysis(&self) -> Option<&engineroom_backend::review::types::PositionAnalysis> {
        let fen = self.current_fen();
        let data = self.data();
        pick_candidate(
            self.original_analysis(fen, self.current_mainline_ply()),
            data.live_positions.get(fen),
        )
    }

    fn candidate_roots_from(
        &self,
        analysis: Option<&engineroom_backend::review::types::PositionAnalysis>,
        board: &Chess,
        lines: usize,
    ) -> Vec<Option<shakmaty::Move>> {
        analysis
            .into_iter()
            .flat_map(|analysis| &analysis.lines)
            .take(lines)
            .map(|line| line.pv.first()?.uci().to_move(board).ok())
            .collect()
    }

    /// Resolves only candidate roots for board overlays, without replaying their continuations.
    #[cfg(test)]
    pub fn candidate_roots(&self) -> Vec<Option<shakmaty::Move>> {
        self.candidate_roots_from(
            self.candidate_analysis(),
            self.position(),
            self.preferences.lines,
        )
    }

    pub fn candidates(&self) -> Vec<review_data::Candidate> {
        self.build_candidates(false)
    }

    /// Only the selected line needs a continuation in the analysis panel.
    #[cfg(test)]
    pub fn candidate_previews(&self) -> Vec<review_data::Candidate> {
        self.build_candidates(true)
    }

    fn build_candidates(&self, preview: bool) -> Vec<review_data::Candidate> {
        self.build_candidates_from(self.candidate_analysis(), preview)
    }

    fn build_candidates_from(
        &self,
        candidate: Option<&engineroom_backend::review::types::PositionAnalysis>,
        preview: bool,
    ) -> Vec<review_data::Candidate> {
        use shakmaty::san::SanPlus;
        candidate
            .map(|position| {
                position
                    .lines
                    .iter()
                    .take(if preview {
                        self.preferences.lines
                    } else {
                        usize::MAX
                    })
                    .enumerate()
                    .map(|(index, line)| {
                        let mut board = self.position().clone();
                        let mut moves = Vec::new();
                        let mut san = Vec::new();
                        let depth = if preview && index != self.data().selected_candidate {
                            1
                        } else {
                            line.pv.len()
                        };
                        for uci in line.pv.iter().take(depth) {
                            let Ok(m) = uci.uci().to_move(&board) else {
                                break;
                            };
                            san.push(
                                SanPlus::from_move_and_play_unchecked(&mut board, m).to_string(),
                            );
                            moves.push(m);
                        }
                        review_data::Candidate {
                            moves,
                            san,
                            cp: line.cp,
                            win_pct: line.win_pct,
                            depth: line.depth.unwrap_or(position.depth) as usize,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn explore_candidate(&mut self) {
        let lines = self.candidates();
        let selected = self.data().selected_candidate;
        let Some(line) = lines.get(selected) else {
            return;
        };
        if line.moves.is_empty() {
            return;
        }
        let position = self.position().clone();
        let data = self.data_mut();
        let i = match data.active_variation {
            Some(parent) => {
                let cursor = data.variations[parent].cursor;
                data.variations.branch(parent, cursor)
            }
            None => {
                let ply = data.ply;
                data.variations.root(ply, position)
            }
        };
        let start = data.variations[i].cursor;
        for m in &line.moves {
            data.variations.append(i, *m);
        }
        data.variations[i].cursor = start;
        data.active_variation = Some(i);
        data.selected_square = None;
        self.playing = true;
        self.next_step = self.clock + 0.65;
    }
    pub fn toggle_playback(&mut self) {
        let was_not_playing = !self.playing;
        self.playing = !self.playing;
        self.next_step = self.clock + 0.65;
        let data = self.data_mut();
        data.selected_square = None;
        data.selected_candidate = 0;
        // Restart a finished variation from its branch origin.
        if was_not_playing
            && let Some(i) = data.active_variation
            && data.variations[i].cursor == data.variations[i].len()
        {
            data.variations[i].cursor = data.variations[i]
                .branch_from
                .map_or(0, |(_, cursor)| cursor);
        }
    }
    pub fn tick(&mut self, now: f64) -> bool {
        self.clock = now;
        if !self.playing || now < self.next_step {
            return false;
        }
        // Keep playback on the current position until its live search has completed;
        // manual navigation still cancels it immediately through the session intent.
        if self.data().live_running && self.preferences.live_engine && self.live_ready() {
            return false;
        }
        let data = self.data_mut();
        let Some(i) = data.active_variation else {
            self.playing = false;
            return false;
        };
        let v = &mut data.variations[i];
        v.cursor = (v.cursor + 1).min(v.len());
        let done = v.cursor >= v.len();
        data.selected_square = None;
        data.selected_candidate = 0;
        self.playing = !done;
        self.next_step = now + 0.65;
        true
    }
    pub fn click_square(&mut self, index: usize) {
        if self.page == Page::Play && !self.play_can_move() {
            return;
        }
        if self.promotion_pending().is_some() {
            return;
        }
        self.playing = false;
        let target = Square::new((index ^ 56) as u32);
        if let Some(from) = self.selected_square() {
            let source = Square::new((from ^ 56) as u32);
            let m = self
                .position()
                .legal_moves()
                .into_iter()
                .find(|m| m.from() == Some(source) && review_data::squares(*m).1 == index);
            if let Some(m) = m {
                if m.promotion().is_some() {
                    *self.promotion_pending_mut() = Some((from, index));
                    *self.selected_square_mut() = None;
                    return;
                }
                self.play_exploration_move(m);
                return;
            }
        }
        let selected = self
            .position()
            .board()
            .piece_at(target)
            .filter(|p| p.color == self.position().turn())
            .map(|_| index);
        *self.selected_square_mut() = selected;
    }
    pub fn promote(&mut self, role: Role) {
        if self.page == Page::Play && !self.play_can_move() {
            return;
        }
        let Some((from, target)) = self.promotion_pending_mut().take() else {
            return;
        };
        let source = Square::new((from ^ 56) as u32);
        if let Some(m) = self.position().legal_moves().into_iter().find(|m| {
            m.from() == Some(source)
                && review_data::squares(*m).1 == target
                && m.promotion() == Some(role)
        }) {
            self.play_exploration_move(m);
        }
    }
    pub(crate) fn play_exploration_move(&mut self, m: shakmaty::Move) {
        if self.page == Page::Play {
            self.push_play_move(m);
            return;
        }
        let position = self.position().clone();
        let data = self.data_mut();
        let i = match data.active_variation {
            Some(i) if data.variations[i].cursor < data.variations[i].len() => {
                let cursor = data.variations[i].cursor;
                data.variations.branch(i, cursor)
            }
            Some(i) => i,
            None => {
                let ply = data.ply;
                data.variations.root(ply, position)
            }
        };
        data.active_variation = Some(i);
        data.variations.append(i, m);
        data.selected_square = None;
        data.selected_candidate = 0;
    }
    pub fn critical_matches(&self, ply: usize) -> bool {
        self.classification(ply)
            .is_some_and(|class| class.critical())
            && match self.learning_side {
                LearningSide::All => true,
                LearningSide::White => self.data().game.positions()[ply - 1].turn().is_white(),
                LearningSide::Black => self.data().game.positions()[ply - 1].turn().is_black(),
            }
    }
    pub fn next_critical(&mut self) {
        let (ply, len) = {
            let data = self.data();
            (data.ply, data.game.moves.len())
        };
        if let Some(ply) = ((ply + 1)..=len).find(|&p| self.critical_matches(p)) {
            self.go_to(ply);
        }
    }
    pub fn previous_critical(&mut self) {
        if let Some(ply) = (1..self.data().ply)
            .rev()
            .find(|&p| self.critical_matches(p))
        {
            self.go_to(ply);
        }
    }
}

type PositionAnalysisRef<'a> = &'a engineroom_backend::review::types::PositionAnalysis;

fn pick_position<'a>(
    original: Option<PositionAnalysisRef<'a>>,
    live: Option<PositionAnalysisRef<'a>>,
) -> Option<PositionAnalysisRef<'a>> {
    match (original, live) {
        (Some(a), Some(b)) => Some(if prefer_incoming(a, b) { b } else { a }),
        (Some(a), None) => Some(a),
        (None, b) => b,
    }
}

fn pick_candidate<'a>(
    original: Option<PositionAnalysisRef<'a>>,
    live: Option<PositionAnalysisRef<'a>>,
) -> Option<PositionAnalysisRef<'a>> {
    match (original, live) {
        (Some(a), Some(b)) if (b.lines.len(), b.depth) > (a.lines.len(), a.depth) => Some(b),
        (Some(a), _) => Some(a),
        (None, b) => b,
    }
}

/// Per-frame shared analysis lookup: the expensive FEN resolution (original
/// scan + live map) happens once in [`FrameAnalysis::new`], and every
/// component in the frame borrows the result instead of resolving again.
/// Candidate previews still replay PVs lazily, only when the panel asks.
pub struct FrameAnalysis<'a> {
    state: &'a State,
    position: Option<PositionAnalysisRef<'a>>,
    candidate: Option<PositionAnalysisRef<'a>>,
    // Computed on first use: most pages never read the last-move highlight.
    last_move: std::cell::OnceCell<Option<(usize, usize)>>,
    classification: Option<review_data::Classification>,
}

impl<'a> FrameAnalysis<'a> {
    pub fn new(state: &'a State) -> Self {
        let in_review = state.page == Page::Review;
        let (position, candidate) = if in_review {
            let fen = state.current_fen();
            let original = state.original_analysis(fen, state.current_mainline_ply());
            let live = state.data().live_positions.get(fen);
            (
                pick_position(original, live),
                pick_candidate(original, live),
            )
        } else {
            (None, None)
        };
        Self {
            state,
            position,
            candidate,
            last_move: std::cell::OnceCell::new(),
            // Badges render only with feedback enabled; skip the lookup otherwise.
            classification: (in_review && state.preferences.feedback)
                .then(|| state.displayed_classification())
                .flatten(),
        }
    }

    pub fn position(&self) -> Option<PositionAnalysisRef<'a>> {
        self.position
    }

    #[cfg(test)]
    pub fn candidate(&self) -> Option<PositionAnalysisRef<'a>> {
        self.candidate
    }

    pub fn last_move(&self) -> Option<(usize, usize)> {
        *self.last_move.get_or_init(|| self.state.last_move())
    }

    pub fn classification(&self) -> Option<review_data::Classification> {
        self.classification
    }

    pub fn candidate_roots(&self, state: &State) -> Vec<Option<shakmaty::Move>> {
        state.candidate_roots_from(self.candidate, state.position(), state.preferences.lines)
    }

    pub fn candidate_previews(&self, state: &State) -> Vec<review_data::Candidate> {
        state.build_candidates_from(self.candidate, true)
    }
}

fn chess_game_key(game: &engineroom_backend::imports::RemoteGame) -> String {
    if game.url.is_empty() {
        format!("{}\0{}\0{}", game.end_time, game.white.username, game.pgn)
    } else {
        game.url.clone()
    }
}

pub(crate) fn display_classification(
    class: engineroom_backend::review::types::Classification,
) -> review_data::Classification {
    use engineroom_backend::review::types::Classification as C;
    use review_data::Classification as D;
    match class {
        C::Livro => D::Book,
        C::Melhor => D::Best,
        C::Excelente => D::Excellent,
        C::Bom => D::Good,
        C::Imprecisao => D::Inaccuracy,
        C::Erro => D::Mistake,
        C::Blunder => D::Blunder,
    }
}
pub(crate) fn prefer_live(
    old: &engineroom_backend::review::types::PositionAnalysis,
    new: &engineroom_backend::review::types::PositionAnalysis,
) -> bool {
    let old_playback = old.search.as_ref().is_some_and(|s| s.purpose == "playback");
    let new_playback = new.search.as_ref().is_some_and(|s| s.purpose == "playback");
    if old_playback != new_playback && old.lines.len() != new.lines.len() {
        return new.lines.len() > old.lines.len();
    }
    prefer_incoming(old, new)
}

fn prefer_incoming(
    old: &engineroom_backend::review::types::PositionAnalysis,
    new: &engineroom_backend::review::types::PositionAnalysis,
) -> bool {
    if old.fen != new.fen {
        return true;
    }
    if old.depth != new.depth {
        return new.depth > old.depth;
    }
    let old_purpose = old.search.as_ref().map(|search| search.purpose.as_str());
    let new_purpose = new.search.as_ref().map(|search| search.purpose.as_str());
    if old_purpose != new_purpose {
        if new_purpose == Some("playback") {
            return false;
        }
        if old_purpose == Some("playback") {
            return true;
        }
    }
    if old.lines.len() != new.lines.len() {
        return new.lines.len() > old.lines.len();
    }
    !matches!((&old.search, &new.search), (Some(a), Some(b)) if a.multipv == b.multipv && a.movetime_ms > b.movetime_ms)
}

#[cfg(test)]
mod council_regressions {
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
        state.playing = true;
        *state.live_running_mut() = true;
        *state.live_key_mut() = Some("position:settings:true".into());
        state.stop_live_with_error("motor indisponível".into());
        assert!(!state.playing);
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
            let first = state.active_workspace.unwrap();
            let draft = "[White \"Rascunho incompleto";
            state.pgn.replace_text(draft);
            state.navigate(Page::Home);
            state.activate_review(first);
            state.navigate(Page::Home);
            assert_eq!(
                state.pgn.text, draft,
                "session selection overwrote import draft"
            );
            state.activate_review(first);
            state.navigate(page);
            state.close_review(first);
            assert_eq!(state.page, page, "closing review stole the current task");
            assert!(state.active_workspace.is_none());
            assert_eq!(state.pgn.text, draft);
        }
    }
    #[test]
    fn delayed_history_load_does_not_override_newer_session_or_navigation() {
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace[0].key;
        let config = state.workspace[0].config.clone();
        state.navigate(Page::History);
        state.history_open(7, false);
        let old = state.history_load_id;
        state.activate_review(first);
        state.apply_history_load(old, Ok(Some(Box::new(config.clone()))), false);
        assert_eq!(state.active_workspace, Some(first));
        assert_eq!(state.workspace.len(), 2);
        state.navigate(Page::History);
        state.history_open(7, false);
        let old = state.history_load_id;
        state.history_open(8, false);
        let latest = state.history_load_id;
        state.apply_history_load(old, Err("old failure".into()), false);
        assert!(state.history_error.is_none());
        state.navigate(Page::Settings);
        state.apply_history_load(latest, Ok(Some(Box::new(config))), false);
        assert_eq!(state.page, Page::Settings);
        assert_eq!(state.workspace.len(), 2);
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
