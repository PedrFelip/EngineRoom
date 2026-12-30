//! Open review snapshots and their independently running sessions.
//!
//! Each review owns its state and data in a single [`WorkspaceReview`]
//! entry. `State` never mirrors the active review: selection is by key
//! (`active_workspace`) and every read/write goes straight to the entry,
//! so selecting a running review only changes its key and cached slot
//! and background events route directly to the owning entry.
use super::{Profile, ReviewTab, State};
use crate::{
    features::board::BoardView,
    game::Game,
    positions::{LiveKey, LiveResults},
    session_style::SessionState,
    variation::Variations,
};
use engineroom_backend::review::types::{FocusSide, LearningFocus, ReviewConfig, ReviewResult};
use shakmaty::Position as _;

/// Engine session IDs are process-local and must change on every reopen,
/// even for the same workspace key and within the same frame.
pub(super) fn next_session_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("review-{id}")
}

/// How far the analysis of one workspace entry got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderStatus {
    Preview,
    Running,
    Complete,
    Error,
}

impl RenderStatus {
    /// Full status shown in the row's accessible help.
    pub(crate) fn detail(self) -> &'static str {
        match self {
            Self::Preview => "Prévia · nenhuma análise iniciada",
            Self::Running => "Análise em andamento",
            Self::Complete => "Análise concluída",
            Self::Error => "Erro · abra para tentar novamente",
        }
    }
}

/// All state and data owned by one review (or, before registration, by the
/// single unregistered draft in `State`).
#[derive(Clone)]
pub(crate) struct ReviewData {
    pub game: Game,
    pub ply: usize,
    /// How this review's board is shown, kept apart from its data.
    pub board: BoardView,
    pub review_tab: ReviewTab,
    pub variations: Variations,
    pub active_variation: Option<usize>,
    pub selected_candidate: usize,
    real_result: Option<ReviewResult>,
    training_counts: [std::cell::OnceCell<usize>; 2],
    mistake_counts: [std::cell::OnceCell<usize>; 2],
    pub real_progress: Option<(usize, usize)>,
    pub partial: Partial,
    pub bridge_error: Option<String>,
    pub session: crate::review_session::ReviewSession,
    pub live_results: LiveResults,
    pub live_running: bool,
    pub live_during_review: bool,
    pub live_error: Option<String>,
    pub live_key: Option<LiveKey>,
    pub profile: Profile,
    pub depth: usize,
    pub manual_time: bool,
    /// Player whose moves the critical list, training and Luau exports use.
    pub focus: LearningFocus,
}

/// What a running analysis has found so far, replaced by its result.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Partial {
    /// White's winning chances by position; `None` until it is analysed.
    win_pct: Vec<Option<f32>>,
    /// The whole game was read once and its critical moves are being searched
    /// again. Progress counts from zero in this second stage.
    pub refining: bool,
}

impl Partial {
    pub(crate) fn win_pct(&self, position: usize) -> Option<f32> {
        self.win_pct.get(position).copied().flatten()
    }

    pub(crate) fn record(&mut self, position: usize, positions: usize, win_pct: f32) {
        if position < positions {
            self.win_pct.resize(positions, None);
            self.win_pct[position] = Some(win_pct);
        }
    }
}

impl Default for ReviewData {
    fn default() -> Self {
        Self {
            game: Game::empty(),
            ply: 0,
            board: BoardView::default(),
            review_tab: ReviewTab::Moves,
            variations: Variations::default(),
            active_variation: None,
            selected_candidate: 0,
            real_result: None,
            training_counts: Default::default(),
            mistake_counts: Default::default(),
            real_progress: None,
            partial: Partial::default(),
            bridge_error: None,
            session: Default::default(),
            live_results: Default::default(),
            live_running: false,
            live_during_review: false,
            live_error: None,
            live_key: None,
            profile: Profile::Fast,
            depth: 20,
            manual_time: false,
            focus: LearningFocus::default(),
        }
    }
}

impl ReviewData {
    pub(crate) fn result(&self) -> &Option<ReviewResult> {
        &self.real_result
    }

    pub(crate) fn set_result(&mut self, result: Option<ReviewResult>) {
        self.training_counts = Default::default();
        self.mistake_counts = Default::default();
        self.real_result = result;
    }

    pub(crate) fn result_mut(&mut self) -> Option<&mut ReviewResult> {
        self.training_counts = Default::default();
        self.mistake_counts = Default::default();
        self.real_result.as_mut()
    }

    /// Selection validates positions and ranks challenges. Only the result
    /// and side affect the count, so cursor and focus changes can reuse it.
    pub(crate) fn training_count(&self, side: FocusSide) -> usize {
        let index = match side {
            FocusSide::White => 0,
            FocusSide::Black => 1,
        };
        *self.training_counts[index].get_or_init(|| {
            crate::features::training::eligible_count_for(self.real_result.as_ref(), side)
        })
    }

    /// Mistakes the learning side made: the moves "next mistake" visits.
    pub(crate) fn mistake_count(&self) -> usize {
        let side = self.focus.side;
        let index = match side {
            FocusSide::White => 0,
            FocusSide::Black => 1,
        };
        *self.mistake_counts[index].get_or_init(|| {
            let Some(result) = &self.real_result else {
                return 0;
            };
            result
                .moves
                .iter()
                .filter(|m| super::display_classification(m.classification).critical())
                .filter(|m| {
                    self.game
                        .positions()
                        .get(m.played.ply.saturating_sub(1))
                        .is_some_and(|position| {
                            position.turn().is_white() == (side == FocusSide::White)
                        })
                })
                .count()
        })
    }

    /// The unregistered configure preview of `game`, keeping the board
    /// orientation the user had.
    pub(crate) fn draft(game: Game, flipped: bool) -> Self {
        Self {
            game,
            board: BoardView {
                flipped,
                ..BoardView::default()
            },
            focus: crate::features::training::suggested_focus(flipped),
            ..Self::default()
        }
    }

    pub(crate) fn variation_node_id(&self) -> Option<String> {
        let i = self.active_variation?;
        let variation = self.variations.get(i)?;
        if variation.cursor == 0 {
            return None;
        }
        // The backend echoes this back untouched. Arena nodes are never
        // recycled, so the node alone tells replaced branches apart.
        Some(format!(
            "{i}:{}:{}",
            variation.cursor,
            self.variations.node_index(i, variation.cursor)
        ))
    }

    pub(crate) fn visible_variation_cursor(&self) -> Option<(usize, usize)> {
        let mut index = self.active_variation?;
        let cursor = self.variations[index].cursor;
        while let Some((parent, split)) = self.variations[index].branch_from {
            if cursor > split {
                break;
            }
            index = parent;
        }
        Some((index, cursor))
    }

    pub(crate) fn apply_variation_classification(
        &mut self,
        node_id: &str,
        classification: engineroom_backend::review::types::Classification,
    ) {
        if self.variation_node_id().as_deref() != Some(node_id) {
            return;
        }
        if let Some((i, cursor)) = self.visible_variation_cursor()
            && cursor > 0
        {
            self.variations.set_class(i, cursor, Some(classification));
        }
    }

    /// Stops the live search with an error. Returns `true` when the caller
    /// must also halt visible playback (only the active review may do so).
    pub(crate) fn stop_live_with_error(&mut self, error: String) -> bool {
        self.live_running = false;
        // Playback stops with the search: the paused key must match the
        // failed request, or the next poll would immediately retry it.
        if let Some(key) = &mut self.live_key {
            key.settings.fast_pass = false;
        }
        self.live_error = Some(error);
        true
    }

    #[cfg(test)]
    pub(crate) fn checkpoint_hash(&self, hash: &mut impl std::hash::Hasher) {
        use std::hash::Hash;

        (
            self.ply,
            self.board.flipped,
            self.review_tab as u8,
            self.board.compact_panel,
            self.active_variation,
            self.selected_candidate,
            self.board.selected_square,
            self.board.promotion,
        )
            .hash(hash);
        (
            self.real_result.is_some(),
            self.real_progress,
            self.partial.refining,
            self.partial.win_pct.iter().flatten().count(),
            self.profile as u8,
            self.depth,
            self.manual_time,
        )
            .hash(hash);
        (
            self.focus.side as u8,
            self.focus.identity as u8,
            self.focus.explicit,
        )
            .hash(hash);
        self.variations.revision().hash(hash);
    }
}

#[derive(Clone)]
pub(crate) struct WorkspaceReview {
    pub key: u64,
    pub title: String,
    /// Session-local membership: a newly opened review always starts unfiled.
    pub folder_id: Option<String>,
    pub config: ReviewConfig,
    pub data: ReviewData,
}

impl WorkspaceReview {
    pub fn progress(&self) -> Option<(usize, usize)> {
        self.data.real_progress
    }
    pub(crate) fn render_status(&self) -> RenderStatus {
        if self.data.bridge_error.is_some() {
            RenderStatus::Error
        } else if self.data.real_result.is_some() {
            RenderStatus::Complete
        } else if self.data.real_progress.is_some() {
            RenderStatus::Running
        } else {
            RenderStatus::Preview
        }
    }

    /// The sidebar group this review belongs to.
    pub(crate) fn session_state(&self) -> SessionState {
        match self.render_status() {
            // Nothing runs until the person resumes it.
            RenderStatus::Preview => SessionState::YourTurn,
            RenderStatus::Running => SessionState::Running,
            RenderStatus::Complete | RenderStatus::Error => SessionState::Ready,
        }
    }

    /// The few words beside the review's name in the sidebar.
    pub(crate) fn short_status(&self) -> String {
        match self.render_status() {
            RenderStatus::Preview => "Pausada".into(),
            RenderStatus::Running => self
                .progress()
                .map_or_else(String::new, |(done, total)| format!("{done} de {total}")),
            RenderStatus::Complete => match self.data.mistake_count() {
                0 => "Sem erros".into(),
                1 => "1 erro".into(),
                count => format!("{count} erros"),
            },
            RenderStatus::Error => "Falhou".into(),
        }
    }

    /// Applies one bridge envelope directly to this entry. Returns `true`
    /// when visible playback must halt; only routes the halt for the active
    /// review so background failures never disturb the visible workspace.
    pub(crate) fn apply_envelope(
        &mut self,
        envelope: engineroom_backend::review::types::Envelope,
    ) -> (bool, bool) {
        use engineroom_backend::review::types::Event;
        if !self
            .data
            .session
            .accepts(&envelope.session_id, envelope.sequence, envelope.request_id)
        {
            return (false, false);
        }
        match envelope.event {
            Event::Progress { progress } => {
                let resumed = self.data.real_progress.is_none() && self.data.bridge_error.is_none();
                // Wrapping up counts every position again: keep the last stage
                // on screen instead of going back to the first one.
                if progress.stage != "finalizing" || self.data.real_progress.is_none() {
                    self.data.real_progress = Some((progress.completed, progress.total));
                    self.data.partial.refining = progress.stage == "refinement";
                }
                if let Some(update) = progress.update {
                    let positions = self.data.game.positions().len();
                    self.data
                        .partial
                        .record(update.index, positions, update.win_pct as f32);
                }
                (false, resumed)
            }
            Event::Completed { result } => {
                // A first analysis opens on its summary, unless the person is
                // already looking at a position.
                if self.data.result().is_none()
                    && self.data.ply == 0
                    && self.data.active_variation.is_none()
                {
                    self.data.review_tab = ReviewTab::Summary;
                    self.data.board.compact_panel = true;
                }
                self.data.set_result(Some(result));
                self.data.real_progress = None;
                self.data.partial = Partial::default();
                if !std::mem::take(&mut self.data.live_during_review) {
                    self.data.live_key = None;
                }
                (false, true)
            }
            Event::Error {
                error,
                fen: Some(_),
            } => (self.data.stop_live_with_error(error.to_string()), false),
            Event::Error { error, fen: None } => {
                let was_resumable =
                    self.data.real_progress.is_some() && self.data.bridge_error.is_none();
                self.data.bridge_error = Some(error.to_string());
                self.data.real_progress = None;
                self.data.live_running = false;
                self.data.live_during_review = false;
                (true, was_resumable)
            }
            Event::LiveStarted { .. } => {
                self.data.live_running = true;
                self.data.live_error = None;
                (false, false)
            }
            Event::LiveCompleted { analysis, .. } => {
                self.data.live_running = false;
                // Only the latest request is accepted, and it is the one
                // that set the key.
                if let Some(key) = self.data.live_key {
                    self.data.record_live(key.position, analysis);
                }
                (false, false)
            }
            Event::Classification {
                node_id,
                classification,
            } => {
                let revision = self.data.variations.revision();
                self.data
                    .apply_variation_classification(&node_id, classification);
                (false, self.data.variations.revision() != revision)
            }
            Event::Warning { error } => {
                eprintln!("review warning: {error}");
                (false, false)
            }
        }
    }

    /// Applies a bridge lifecycle failure to this entry. Analyze/Cancel
    /// failures are recoverable live requests: the review session and its
    /// completed result stay intact, and the error goes to the live-error
    /// state instead of `bridge_error` (which drives the fatal banner and
    /// the sidebar "Erro" badge). A genuine `SessionClosed` or any other
    /// origin still ends the session and surfaces the fatal error.
    /// Returns `true` when visible playback must halt.
    pub(crate) fn handle_lifecycle_error(
        &mut self,
        id: &str,
        error: &engineroom_backend::review::types::ReviewError,
        origin: crate::bridge::LifecycleOrigin,
    ) -> bool {
        use engineroom_backend::review::types::ReviewErrorCode;
        // Any lifecycle error ends live navigation that was allowed during a review.
        self.data.live_during_review = false;
        let recoverable_live = matches!(
            origin,
            crate::bridge::LifecycleOrigin::Analyze | crate::bridge::LifecycleOrigin::Cancel
        ) && error.code != ReviewErrorCode::SessionClosed;
        if recoverable_live {
            return self.data.stop_live_with_error(error.to_string());
        }
        self.data.session.closed(id);
        self.data.bridge_error = Some(error.to_string());
        self.data.real_progress = None;
        self.data.live_running = false;
        true
    }
}

/// Open reviews, selected by key, plus the single unregistered draft and
/// the configure defaults used while no review is active.
///
/// This is the only owner of review data. `data()`/`data_mut()` resolve the
/// active entry (or the draft) in place, and bridge events route straight
/// to the entry owning their session, active or not.
pub(crate) struct Workspace {
    pub reviews: crate::checkpoint_entries::Entries<WorkspaceReview>,
    pub active: Option<u64>,
    /// Slot for frame-time reads. The stable key remains authoritative.
    pub(super) slot: usize,
    pub(super) next_key: u64,
    /// The single unregistered review draft (configure preview). Once a
    /// review registers, its data moves into its workspace entry and this
    /// resets to empty; `data()` resolves active-entry-or-draft.
    pub(super) draft: ReviewData,
    /// Configure-screen defaults, used while no review is active. The
    /// active review's own copies live in its entry; `State::profile()` and
    /// friends resolve entry-or-default accordingly.
    pub(super) default_profile: Profile,
    pub(super) default_depth: usize,
    pub(super) default_manual_time: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Self {
            reviews: Default::default(),
            active: None,
            slot: 0,
            next_key: 0,
            draft: ReviewData::default(),
            default_profile: Profile::Fast,
            default_depth: 20,
            default_manual_time: false,
        }
    }
}

impl Workspace {
    /// Data of the active review entry, or of the unregistered draft when
    /// no review is selected. This is the single resolution point for
    /// review state: entries are never copied out of the workspace.
    pub(crate) fn data(&self) -> &ReviewData {
        match self.active_review() {
            Some(entry) => &entry.data,
            None => &self.draft,
        }
    }

    pub(crate) fn data_mut(&mut self) -> &mut ReviewData {
        match self.selected_slot() {
            Some(index) => &mut self.reviews[index].data,
            None => &mut self.draft,
        }
    }

    /// Applies `update` to the active entry (or the draft). The update
    /// reports whether it touched saved data, so only real changes mark the
    /// entry for the next checkpoint; the draft is never saved.
    pub(crate) fn update_data<R>(
        &mut self,
        update: impl FnOnce(&mut ReviewData) -> (R, bool),
    ) -> R {
        match self.selected_slot() {
            Some(index) => self.reviews.update(index, |entry| update(&mut entry.data)),
            None => update(&mut self.draft).0,
        }
    }

    /// Applies `update` to live-search state of the active review, which is
    /// never saved and so never marks the entry for a checkpoint.
    pub(crate) fn update_live(&mut self, update: impl FnOnce(&mut ReviewData)) {
        self.update_data(|data| {
            update(data);
            ((), false)
        });
    }

    /// Sets one analysis setting on the active review, or on the configure
    /// defaults while none is active.
    pub(super) fn update_settings<T: PartialEq>(
        &mut self,
        entry_field: impl FnOnce(&mut ReviewData) -> &mut T,
        default_field: impl FnOnce(&mut Self) -> &mut T,
        value: T,
    ) {
        if self.selected_slot().is_some() {
            self.update_data(|data| {
                let field = entry_field(data);
                let changed = *field != value;
                *field = value;
                ((), changed)
            });
        } else {
            *default_field(self) = value;
        }
    }

    pub(super) fn selected_slot(&self) -> Option<usize> {
        let key = self.active?;
        if self
            .reviews
            .get(self.slot)
            .is_some_and(|entry| entry.key == key)
        {
            Some(self.slot)
        } else {
            self.index_of(key)
        }
    }

    pub(crate) fn index_of(&self, key: u64) -> Option<usize> {
        self.reviews.iter().position(|entry| entry.key == key)
    }

    pub(crate) fn active_review(&self) -> Option<&WorkspaceReview> {
        self.reviews.get(self.selected_slot()?)
    }

    pub(crate) fn active_review_mut(&mut self) -> Option<&mut WorkspaceReview> {
        let index = self.selected_slot()?;
        self.reviews.get_mut(index)
    }

    /// Selects the entry at `index` by key; nothing moves.
    pub(super) fn select(&mut self, index: usize) {
        self.slot = index;
        self.active = Some(self.reviews[index].key);
    }

    /// Deselects the active review by key only. The entry keeps every
    /// field; the configure defaults (profile/depth/manual time) follow the
    /// outgoing review, matching the values the configure screen keeps.
    pub(super) fn deselect(&mut self) {
        let settings = self
            .active_review()
            .map(|entry| (entry.data.profile, entry.data.depth, entry.data.manual_time));
        if let Some((profile, depth, manual_time)) = settings {
            self.default_profile = profile;
            self.default_depth = depth;
            self.default_manual_time = manual_time;
        }
        self.active = None;
    }

    /// Moves the draft into a new entry and selects it. Ownership transfers
    /// by `take`, with no deep clone of the game or results. Returns the
    /// new key.
    pub(super) fn register(&mut self, config: ReviewConfig) -> u64 {
        self.next_key = self
            .next_key
            .checked_add(1)
            .expect("workspace ID exhausted");
        let key = self.next_key;
        let mut data = std::mem::take(&mut self.draft);
        data.profile = self.default_profile;
        data.depth = self.default_depth;
        data.manual_time = self.default_manual_time;
        let title = format!("{} × {}", data.game.white, data.game.black);
        self.reviews.push(WorkspaceReview {
            key,
            folder_id: None,
            title,
            config,
            data,
        });
        self.select(self.reviews.len() - 1);
        key
    }

    /// Removes the entry at `index`, keeping the cached slot consistent.
    pub(super) fn remove(&mut self, index: usize) -> WorkspaceReview {
        let entry = self.reviews.remove(index, |entry| entry.key);
        if index < self.slot {
            self.slot -= 1;
        }
        entry
    }

    #[cfg(test)]
    pub(crate) fn review_by_key(&self, key: u64) -> Option<&WorkspaceReview> {
        self.reviews.iter().find(|entry| entry.key == key)
    }

    #[cfg(test)]
    pub(crate) fn review_mut_by_key(&mut self, key: u64) -> Option<&mut WorkspaceReview> {
        let index = self.index_of(key)?;
        self.reviews.get_mut(index)
    }

    /// Index of the entry owning bridge session `id`, if any.
    fn session_index(&self, id: &str) -> Option<usize> {
        self.reviews
            .iter()
            .position(|entry| entry.data.session.id() == Some(id))
    }

    /// Routes one envelope straight to the entry that owns its session,
    /// whether or not that entry is active. Returns `None` when no open
    /// review owns the session, else whether visible playback must halt
    /// (only for the active review, so background failures never disturb
    /// the visible workspace).
    pub(crate) fn route_envelope(
        &mut self,
        envelope: engineroom_backend::review::types::Envelope,
    ) -> Option<bool> {
        let index = self.session_index(&envelope.session_id)?;
        let was_active = self.active == Some(self.reviews[index].key);
        let halt = self
            .reviews
            .update(index, |entry| entry.apply_envelope(envelope));
        Some(halt && was_active)
    }

    /// Routes one lifecycle event straight to the entry that owns it, with
    /// the same return contract as [`Self::route_envelope`].
    pub(crate) fn route_lifecycle(
        &mut self,
        event: crate::bridge::BridgeLifecycle,
    ) -> Option<bool> {
        use crate::bridge::BridgeLifecycle;
        let id = match &event {
            BridgeLifecycle::Opened { id }
            | BridgeLifecycle::Closed { id }
            | BridgeLifecycle::Error { id, .. } => id,
        };
        let index = self.session_index(id)?;
        let was_active = self.active == Some(self.reviews[index].key);
        let halt = self.reviews.update(index, |entry| {
            let before = entry.data.real_progress.is_some() && entry.data.bridge_error.is_none();
            let halt = match event {
                BridgeLifecycle::Opened { id } => {
                    entry.data.session.acquired(&id);
                    false
                }
                BridgeLifecycle::Closed { id } => {
                    entry.data.session.closed(&id);
                    false
                }
                BridgeLifecycle::Error { id, error, origin } => {
                    entry.handle_lifecycle_error(&id, &error, origin)
                }
            };
            let after = entry.data.real_progress.is_some() && entry.data.bridge_error.is_none();
            (halt, before != after)
        });
        Some(halt && was_active)
    }
}

impl State {
    pub(crate) fn data(&self) -> &ReviewData {
        self.workspace.data()
    }

    pub(crate) fn data_mut(&mut self) -> &mut ReviewData {
        self.workspace.data_mut()
    }

    pub(crate) fn active_review(&self) -> Option<&WorkspaceReview> {
        self.workspace.active_review()
    }

    pub(crate) fn active_review_mut(&mut self) -> Option<&mut WorkspaceReview> {
        self.workspace.active_review_mut()
    }

    #[cfg(test)]
    pub(crate) fn review_by_key(&self, key: u64) -> Option<&WorkspaceReview> {
        self.workspace.review_by_key(key)
    }

    #[cfg(test)]
    pub(crate) fn review_mut_by_key(&mut self, key: u64) -> Option<&mut WorkspaceReview> {
        self.workspace.review_mut_by_key(key)
    }

    /// Routes one envelope to its owning entry; returns whether any did.
    pub(crate) fn apply_review_envelope(
        &mut self,
        envelope: engineroom_backend::review::types::Envelope,
    ) -> bool {
        if self.route_training_envelope(&envelope) {
            return true;
        }
        let Some(halt) = self.workspace.route_envelope(envelope) else {
            return false;
        };
        if halt {
            self.review.playing = false;
        }
        true
    }

    /// Routes one lifecycle event to its owning entry; returns whether any did.
    pub(crate) fn apply_lifecycle(&mut self, event: crate::bridge::BridgeLifecycle) -> bool {
        let Some(halt) = self.workspace.route_lifecycle(event) else {
            return false;
        };
        if halt {
            self.review.playing = false;
        }
        true
    }

    /// Fatal error of the active review, falling back to the global bridge
    /// error when no review carries one (startup/open-parse failures).
    pub(crate) fn review_error(&self) -> Option<&String> {
        match self.active_review() {
            Some(entry) => entry
                .data
                .bridge_error
                .as_ref()
                .or(self.bridge_error.as_ref()),
            None => self.bridge_error.as_ref(),
        }
    }

    /// Sets the fatal error on the active review entry (or globally when
    /// no review is active).
    pub(crate) fn set_review_error(&mut self, error: Option<String>) {
        if let Some(entry) = self.active_review_mut() {
            entry.data.bridge_error = error;
        } else {
            self.bridge_error = error;
        }
    }

    /// Clears the active review's fatal error (or the global bridge error).
    pub fn clear_review_error(&mut self) {
        self.set_review_error(None);
    }

    /// Deselects the active review by key only. The entry keeps every
    /// field; the cheap global configure defaults (profile/depth/manual
    /// time) follow the outgoing review, matching the values the
    /// configure screen previously retained in `State`.
    /// Deselects the active review by key only; see [`Workspace::deselect`].
    pub(crate) fn clear_active_review(&mut self) {
        self.workspace.deselect();
    }

    pub(crate) fn register_review(&mut self, config: ReviewConfig) {
        let key = self.workspace.register(config);
        self.sessions
            .order_mut()
            .push(crate::session_style::SessionKey::Review(key));
    }
    pub(super) fn resume_review(&mut self, mut config: ReviewConfig) {
        config.initial_result = self.data().real_result.clone();
        self.open_active_session(config);
    }
    /// Opens a fresh engine session for the active review: the single place
    /// where a review acquires a session id. Returns `false` without a
    /// bridge, leaving the caller to decide whether that is an error.
    pub(super) fn open_active_session(&mut self, config: ReviewConfig) -> bool {
        let Some(bridge) = &self.bridge else {
            return false;
        };
        let live_during_review = State::allows_live_during_review(bridge, &config);
        let id = next_session_id();
        let opened = bridge
            .send(crate::bridge::Command::OpenReview {
                id: id.clone(),
                config,
            })
            .map_err(|error| error.to_string());
        let data = self.data_mut();
        match opened {
            Ok(()) => {
                data.session.open(id);
                data.partial = Partial::default();
                data.bridge_error = None;
                data.live_during_review = live_during_review;
                if data.real_result.is_none() {
                    data.real_progress = Some((0, data.game.moves.len() + 1));
                }
            }
            Err(error) => {
                data.live_during_review = false;
                data.bridge_error = Some(error);
            }
        }
        true
    }
    /// Retries the active review, or starts a fresh one from the draft
    /// when no review is active.
    pub fn retry_review(&mut self) {
        if let Some(entry) = self.active_review() {
            let config = entry.config.clone();
            self.cancel_review();
            self.resume_review(config);
        } else {
            self.start_review();
        }
    }
}

impl WorkspaceReview {
    #[cfg(test)]
    pub(crate) fn checkpoint_hash(&self, hash: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.key.hash(hash);
        self.data.checkpoint_hash(hash);
    }
    pub(crate) fn persisted(&self) -> crate::session_store::SavedReview {
        use crate::session_store::{ReviewView, SavedReview, SavedVariation};
        let mut config = self.config.clone();
        config.initial_result = self.data.real_result.clone();
        SavedReview {
            key: self.key,
            folder_id: self.folder_id.clone(),
            config,
            resume: self.data.real_progress.is_some() && self.data.bridge_error.is_none(),
            view: ReviewView {
                avatar_key: self.data.game.avatar_key.clone(),
                ply: self.data.ply,
                flipped: self.data.board.flipped,
                tab: self.data.review_tab,
                compact_panel: self.data.board.compact_panel,
                variations: self
                    .data
                    .variations
                    .iter()
                    .enumerate()
                    .map(|(i, _)| SavedVariation::capture(&self.data.variations, i))
                    .collect(),
                active_variation: self.data.active_variation,
                selected_candidate: self.data.selected_candidate,
                selected_square: self.data.board.selected_square,
                promotion: self.data.board.promotion,
                profile: self.data.profile,
                depth: self.data.depth,
                manual_time: self.data.manual_time,
                focus: Some(self.data.focus),
            },
        }
    }
    pub(crate) fn restore(mut saved: crate::session_store::SavedReview) -> Result<Self, String> {
        let mut game = crate::game::parse(&saved.config.pgn)?;
        game.avatar_key = saved.view.avatar_key.clone();
        if !(1..=128).contains(&saved.config.engine.depth) || !(1..=5).contains(&saved.config.lines)
        {
            return Err("Configuração de revisão inválida.".into());
        }
        let result = saved
            .config
            .initial_result
            .take()
            .map(|result| {
                engineroom_backend::review::repository::validate_review(&result)
                    .map_err(|e| e.to_string())?;
                if result.positions.len() != game.positions().len()
                    || result
                        .positions
                        .iter()
                        .zip(game.positions())
                        .any(|(a, p)| a.fen != engineroom_backend::review::core::fen(p))
                {
                    return Err("Resultado salvo não corresponde ao PGN.".into());
                }
                Ok::<_, String>(result)
            })
            .transpose()?;
        if !(1..=128).contains(&saved.view.depth) || saved.view.variations.len() > 2000 {
            return Err("Revisão salva fora dos limites.".into());
        }
        let mut variations = Variations::default();
        for (index, v) in saved.view.variations.into_iter().enumerate() {
            v.restore(&game, index, &mut variations)?;
        }
        let active_variation = saved
            .view
            .active_variation
            .filter(|i| *i < variations.len());
        let ply = saved.view.ply.min(game.moves.len());
        let position =
            active_variation.map_or(&game.positions()[ply], |i| &variations.current(i).position);
        let promotion_pending =
            crate::session_store::valid_promotion(position, saved.view.promotion);
        let progress = (saved.resume && result.is_none()).then_some((0, game.positions().len()));
        Ok(Self {
            key: saved.key,
            folder_id: saved.folder_id,
            title: format!("{} × {}", game.white, game.black),
            config: saved.config,
            data: ReviewData {
                game,
                ply,
                board: BoardView {
                    flipped: saved.view.flipped,
                    selected_square: saved.view.selected_square.filter(|s| *s < 64),
                    promotion: promotion_pending,
                    compact_panel: saved.view.compact_panel,
                },
                review_tab: saved.view.tab,
                variations,
                active_variation,
                selected_candidate: saved.view.selected_candidate.min(4),
                real_result: result,
                training_counts: Default::default(),
                mistake_counts: Default::default(),
                real_progress: progress,
                partial: Partial::default(),
                bridge_error: None,
                session: Default::default(),
                live_results: Default::default(),
                live_running: false,
                live_during_review: false,
                live_error: None,
                live_key: None,
                profile: saved.view.profile,
                depth: saved.view.depth,
                manual_time: saved.view.manual_time,
                focus: saved.view.focus.unwrap_or_else(|| {
                    crate::features::training::suggested_focus(saved.view.flipped)
                }),
            },
        })
    }
}
impl State {
    pub(super) fn resume_restored_reviews(&mut self) {
        let Some(bridge) = &self.bridge else {
            return;
        };
        for index in 0..self.workspace.reviews.len() {
            let key = self.workspace.reviews[index].key;
            let is_active = self.workspace.active == Some(key);
            let entry = &self.workspace.reviews[index];
            if entry.data.session.id().is_some() {
                continue;
            }
            if entry.data.real_progress.is_none() && !is_active {
                continue;
            }
            let id = next_session_id();
            let mut config = entry.config.clone();
            config.initial_result = entry.data.real_result.clone();
            let entry = &mut self.workspace.reviews[index];
            match bridge.send(crate::bridge::Command::OpenReview {
                id: id.clone(),
                config,
            }) {
                Ok(()) => {
                    entry.data.session.open(id);
                    entry.data.partial = Partial::default();
                }
                Err(error) => {
                    entry.data.bridge_error = Some(error.to_string());
                    entry.data.real_progress = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn switching_reviews_only_changes_the_selected_key() {
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace.reviews[0].key;
        let second = state.workspace.reviews[1].key;
        assert_eq!(state.workspace.active, Some(first));
        // Dirty the active entry through the single-entry accessors.
        state.data_mut().ply = 3;
        state.data_mut().board.flipped = true;
        state.data_mut().review_tab = crate::state::ReviewTab::Summary;
        state.data_mut().board.compact_panel = true;
        state.data_mut().active_variation = Some(0);
        state.data_mut().selected_candidate = 2;
        state.data_mut().live_running = true;
        state.data_mut().live_error = Some("boom".into());
        state.data_mut().depth = 42;
        state
            .data_mut()
            .variations
            .root(0, shakmaty::Chess::default());
        state.data_mut().real_progress = Some((2, 9));
        let first_white = state.data().game.white.clone();
        let second_game_ptr = &state.workspace.reviews[1].data.game as *const _;
        let order_before = state.sessions.order.clone();
        assert!(state.data().real_result.is_some());

        state.activate_review(second);
        assert_eq!(state.workspace.active, Some(second));
        assert_ne!(state.data().game.white, first_white);
        // The second entry kept its own data, in place: no swap or deep
        // clone touched it while switching.
        assert!(
            std::ptr::eq(
                &state.workspace.reviews[1].data.game as *const _,
                second_game_ptr
            ),
            "switching must not replace the incoming entry's data"
        );
        assert_eq!(state.sessions.order, order_before, "order is preserved");
        // The outgoing entry still owns everything written above.
        let first_entry = state.review_by_key(first).expect("first entry");
        assert_eq!(first_entry.data.ply, 3);
        assert!(first_entry.data.board.flipped);
        assert_eq!(
            first_entry.data.review_tab,
            crate::state::ReviewTab::Summary
        );
        assert_eq!(first_entry.data.active_variation, Some(0));
        assert_eq!(first_entry.data.selected_candidate, 2);
        assert_eq!(first_entry.data.live_error.as_deref(), Some("boom"));
        assert!(first_entry.data.board.compact_panel);
        assert!(first_entry.data.live_running);
        assert_eq!(first_entry.data.depth, 42);
        assert_eq!(first_entry.data.variations.len(), 1);
        assert_eq!(first_entry.data.game.white, first_white);
        assert_eq!(first_entry.data.real_progress, Some((2, 9)));
        assert!(first_entry.data.real_result.is_some());
        // Render status comes straight from each entry, active or not.
        assert_eq!(
            state.review_by_key(first).unwrap().render_status(),
            crate::state::RenderStatus::Complete
        );

        state.activate_review(first);
        assert_eq!(state.data().ply, 3);
        assert!(state.data().board.flipped);
        assert_eq!(state.data().review_tab, crate::state::ReviewTab::Summary);
        assert_eq!(state.data().active_variation, Some(0));
        assert_eq!(state.data().selected_candidate, 2);
        assert_eq!(state.data().live_error.as_deref(), Some("boom"));
        assert!(state.data().board.compact_panel);
        assert!(state.data().live_running);
        assert_eq!(state.data().depth, 42);
        assert_eq!(state.data().variations.len(), 1);
        assert_eq!(state.data().game.white, first_white);
        assert_eq!(state.data().real_progress, Some((2, 9)));
        assert!(state.data().real_result.is_some());
    }

    #[test]
    fn background_envelope_routes_to_its_entry_without_touching_the_active_review() {
        use engineroom_backend::review::types::{Envelope, Event, Progress};
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace.reviews[0].key;
        let second = state.workspace.reviews[1].key;
        state
            .review_mut_by_key(first)
            .unwrap()
            .data
            .session
            .open("first".into());
        state
            .review_mut_by_key(second)
            .unwrap()
            .data
            .session
            .open("second".into());
        state.review_mut_by_key(second).unwrap().data.real_progress = Some((1, 10));
        state.activate_review(first);
        state.review.playing = true;
        let envelope = |sequence, completed| Envelope {
            session_id: "second".into(),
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
        };
        // Out-of-order sequences are still rejected per entry.
        assert!(state.apply_review_envelope(envelope(2, 6)));
        assert!(state.apply_review_envelope(envelope(1, 2)));
        assert_eq!(
            state.review_by_key(second).unwrap().data.real_progress,
            Some((6, 10))
        );
        assert_eq!(state.workspace.active, Some(first));
        assert_eq!(
            state.review_by_key(first).unwrap().data.real_progress,
            state.data().real_progress
        );
        assert!(
            state.review.playing,
            "background progress must not halt playback"
        );
        // An unknown session routes nowhere.
        assert!(!state.apply_review_envelope(Envelope {
            session_id: "unknown".into(),
            sequence: 1,
            request_id: None,
            event: Event::Warning {
                error: engineroom_backend::review::types::ReviewError::new(
                    engineroom_backend::review::types::ReviewErrorCode::Persistence,
                    "test",
                    "x",
                ),
            },
        }));
    }

    #[test]
    fn active_entry_persists_directly() {
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace.active.expect("fixture review");
        state.data_mut().ply = 5;
        let doc = state.workspace_document();
        let saved = doc
            .reviews
            .iter()
            .find(|review| review.key == first)
            .expect("saved active review");
        assert_eq!(saved.view.ply, 5);
        assert_eq!(doc.globals.active_review, Some(first));
    }

    #[test]
    fn background_checkpoint_captures_the_changed_entry() {
        use crate::{session_store::SavedSession, session_style::SessionKey};
        let mut state = crate::fixtures::workspace_scene();
        let second = state.workspace.reviews[1].key;
        state.take_workspace_changes();
        state.review_mut_by_key(second).unwrap().data.ply = 3;
        let delta = state.take_workspace_changes();
        let [(SessionKey::Review(key), Some(SavedSession::Review(saved)))] =
            delta.sessions.as_slice()
        else {
            panic!("expected just the background review");
        };
        assert_eq!(*key, second);
        assert_eq!(saved.view.ply, 3);
        assert!(delta.globals.is_none());
        assert!(state.take_workspace_changes().is_empty());
    }

    #[test]
    fn fatal_errors_halt_playback_only_for_the_active_review() {
        use engineroom_backend::review::types::{Envelope, Event, ReviewError, ReviewErrorCode};
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace.reviews[0].key;
        let second = state.workspace.reviews[1].key;
        state
            .workspace
            .review_mut_by_key(first)
            .unwrap()
            .data
            .session
            .open("a".into());
        state
            .workspace
            .review_mut_by_key(second)
            .unwrap()
            .data
            .session
            .open("b".into());
        state.activate_review(first);
        let fatal = |id: &str| Envelope {
            session_id: id.into(),
            sequence: 1,
            request_id: None,
            event: Event::Error {
                error: ReviewError::new(ReviewErrorCode::Persistence, "test", "x"),
                fen: None,
            },
        };
        assert_eq!(state.workspace.route_envelope(fatal("b")), Some(false));
        assert!(
            state
                .workspace
                .review_by_key(second)
                .unwrap()
                .data
                .bridge_error
                .is_some()
        );
        assert_eq!(state.workspace.route_envelope(fatal("a")), Some(true));
        assert_eq!(state.workspace.route_envelope(fatal("zzz")), None);
    }

    #[test]
    fn deselecting_keeps_entries_and_carries_configure_defaults() {
        let mut state = crate::fixtures::workspace_scene();
        let keys: Vec<u64> = state.workspace.reviews.iter().map(|e| e.key).collect();
        state.activate_review(keys[1]);
        state.set_depth(31);
        state.clear_active_review();
        assert_eq!(state.workspace.active, None);
        assert_eq!(state.depth(), 31, "configure inherits the outgoing review");
        assert_eq!(
            state.workspace.review_by_key(keys[1]).unwrap().data.depth,
            31
        );
        state.activate_review(keys[1]);
        state.workspace.remove(0);
        assert_eq!(
            state.active_review().map(|entry| entry.key),
            Some(keys[1]),
            "removing an earlier entry keeps the cached slot on the same key"
        );
    }

    #[test]
    fn partial_evaluations_follow_the_analysis_until_its_result() {
        use super::{Partial, State, WorkspaceReview};
        use engineroom_backend::review::types::{Envelope, Event, Progress, WinPctUpdate};
        let mut state = State::fixture();
        let result = state.data().result().clone().expect("fixture result");
        let data = state.data_mut();
        data.set_result(None);
        data.session.open("first".into());
        let entry = state.workspace.active.expect("active review");
        let entry = state.review_mut_by_key(entry).expect("open review");
        let mut sequence = 0;
        let mut send = |entry: &mut WorkspaceReview, event| {
            sequence += 1;
            entry.apply_envelope(Envelope {
                session_id: "first".into(),
                sequence,
                request_id: None,
                event,
            });
        };
        let progress = |stage: &str, index, win_pct| Event::Progress {
            progress: Progress {
                stage: stage.into(),
                completed: 1,
                total: 17,
                current_ply: index,
                phase: None,
                cached_positions: 0,
                engine_positions: 1,
                remaining_budget_ms: None,
                update: Some(WinPctUpdate { index, win_pct }),
            },
        };
        send(entry, progress("triage", 3, 60.0));
        assert_eq!(entry.data.partial.win_pct(3), Some(60.0));
        assert_eq!(entry.data.partial.win_pct(2), None);
        assert!(!entry.data.partial.refining);
        // A position outside the game is ignored.
        send(entry, progress("triage", 999, 60.0));
        assert_eq!(entry.data.partial.win_pct(999), None);
        send(entry, progress("refinement", 3, 40.0));
        assert_eq!(entry.data.partial.win_pct(3), Some(40.0));
        assert!(entry.data.partial.refining);
        // Wrapping up keeps the last stage on screen instead of going back.
        let refined = entry.data.real_progress;
        let mut finalizing = progress("finalizing", 3, 40.0);
        if let Event::Progress { progress } = &mut finalizing {
            progress.completed = 17;
            progress.update = None;
        }
        send(entry, finalizing);
        assert!(entry.data.partial.refining);
        assert_eq!(entry.data.real_progress, refined);
        send(entry, Event::Completed { result });
        assert_eq!(entry.data.partial, Partial::default());
    }
}
