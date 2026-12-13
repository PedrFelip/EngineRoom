//! Open review snapshots and their independently running sessions.
use super::{Page, Profile, ReviewTab, State};
use crate::{game::Game, variation::Variations};
use engineroom_backend::review::types::{ReviewConfig, ReviewResult};

/// Compact render state for one workspace entry.
///
/// The grouping pass packs this into the upper bits of each sidebar slot so
/// the renderer does not re-read the analysis fields to pick a row subtitle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderStatus {
    Preview,
    Running,
    Complete,
    Error,
}

impl RenderStatus {
    /// Stable numeric code stored in a sidebar slot.
    pub(crate) fn code(self) -> u32 {
        match self {
            Self::Preview => 0,
            Self::Running => 1,
            Self::Complete => 2,
            Self::Error => 3,
        }
    }

    /// Rebuilds a status from its packed code, rejecting reserved values.
    pub(crate) fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Preview),
            1 => Some(Self::Running),
            2 => Some(Self::Complete),
            3 => Some(Self::Error),
            _ => None,
        }
    }

    /// Short status shown in the sidebar subtitle.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Preview => "Prévia",
            Self::Running => "Em andamento",
            Self::Complete => "Concluída",
            Self::Error => "Erro",
        }
    }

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

#[derive(Clone)]
pub(crate) struct WorkspaceReview {
    pub key: u64,
    pub title: String,
    /// Session-local membership: a newly opened review always starts unfiled.
    pub folder_id: Option<String>,
    pub config: ReviewConfig,
    game: Game,
    ply: usize,
    flipped: bool,
    tab: ReviewTab,
    compact_panel: bool,
    variations: Variations,
    active_variation: Option<usize>,
    selected_candidate: usize,
    selected_square: Option<usize>,
    promotion_pending: Option<(usize, usize)>,
    result: Option<ReviewResult>,
    error: Option<String>,
    session: crate::review_session::ReviewSession,
    progress: Option<(usize, usize)>,
    live_positions:
        std::collections::HashMap<String, engineroom_backend::review::types::PositionAnalysis>,
    live_running: bool,
    live_during_review: bool,
    live_error: Option<String>,
    live_key: Option<String>,
    profile: Profile,
    depth: usize,
    manual_time: bool,
    /// True when this entry holds the authoritative parked copy of the review.
    /// The active entry is hollow (`false`) after an ownership swap on switch:
    /// its live fields live in `State` until the next park, so readers must not
    /// trust them while this is false.
    parked: bool,
}

impl WorkspaceReview {
    pub fn progress(&self) -> Option<(usize, usize)> {
        self.progress
    }
    pub(crate) fn render_status(&self) -> RenderStatus {
        if self.error.is_some() {
            RenderStatus::Error
        } else if self.result.is_some() {
            RenderStatus::Complete
        } else if self.progress.is_some() {
            RenderStatus::Running
        } else {
            RenderStatus::Preview
        }
    }
}
impl State {
    /// Render status of the review live in `State` (the active workspace),
    /// whose workspace entry is hollow while it is active.
    pub(crate) fn live_render_status(&self) -> RenderStatus {
        if self.bridge_error.is_some() {
            RenderStatus::Error
        } else if self.real_result.is_some() {
            RenderStatus::Complete
        } else if self.real_progress.is_some() {
            RenderStatus::Running
        } else {
            RenderStatus::Preview
        }
    }
    /// Render status for one workspace entry: the live `State` fields for the
    /// active review, the parked entry fields for every other review.
    pub(crate) fn render_status_for(&self, entry: &WorkspaceReview) -> RenderStatus {
        if self.active_workspace == Some(entry.key) {
            self.live_render_status()
        } else {
            entry.render_status()
        }
    }
    fn snapshot(&self, key: u64, config: ReviewConfig) -> WorkspaceReview {
        WorkspaceReview {
            key,
            folder_id: self
                .workspace
                .iter()
                .find(|entry| entry.key == key)
                .and_then(|entry| entry.folder_id.clone()),
            title: format!("{} × {}", self.game.white, self.game.black),
            config,
            game: self.game.clone(),
            ply: self.ply,
            flipped: self.flipped,
            tab: self.review_tab,
            compact_panel: self.compact_panel,
            variations: self.variations.clone(),
            active_variation: self.active_variation,
            selected_candidate: self.selected_candidate,
            selected_square: self.selected_square,
            promotion_pending: self.promotion_pending,
            result: self.real_result.clone(),
            error: self.bridge_error.clone(),
            session: self.session.clone(),
            progress: self.real_progress,
            live_positions: self.live_positions.clone(),
            live_running: self.live_running,
            live_during_review: self.live_during_review,
            live_error: self.live_error.clone(),
            live_key: self.live_key.clone(),
            profile: self.profile,
            depth: self.depth,
            manual_time: self.manual_time,
            parked: true,
        }
    }
    pub(crate) fn register_review(&mut self, config: ReviewConfig) {
        self.next_workspace_key = self
            .next_workspace_key
            .checked_add(1)
            .expect("workspace ID exhausted");
        let key = self.next_workspace_key;
        // The new review stays live in `State`; pushing a hollow entry avoids
        // deep-cloning the game/result that the first park will capture.
        self.workspace.push(WorkspaceReview {
            key,
            folder_id: None,
            title: format!("{} × {}", self.game.white, self.game.black),
            config,
            game: Game::empty(),
            ply: 0,
            flipped: false,
            tab: ReviewTab::Moves,
            compact_panel: false,
            variations: Variations::default(),
            active_variation: None,
            selected_candidate: 0,
            selected_square: None,
            promotion_pending: None,
            result: None,
            error: None,
            session: Default::default(),
            progress: None,
            live_positions: Default::default(),
            live_running: false,
            live_during_review: false,
            live_error: None,
            live_key: None,
            profile: self.profile,
            depth: self.depth,
            manual_time: self.manual_time,
            parked: false,
        });
        self.session_order
            .push(crate::session_style::SessionKey::Review(key));
        self.active_workspace = Some(key);
    }
    pub(super) fn park_review(&mut self) {
        if let Some(key) = self.active_workspace
            && let Some(index) = self.workspace.iter().position(|s| s.key == key)
        {
            let config = self.workspace[index].config.clone();
            let mut snapshot = self.snapshot(key, config);
            if self.page != Page::Review {
                snapshot.selected_square = self.workspace[index].selected_square;
                snapshot.promotion_pending = self.workspace[index].promotion_pending;
            }
            self.workspace[index] = snapshot;
        }
    }
    /// Exchanges every review field between `State` and one workspace entry.
    /// Ownership moves instead of cloning; the side that gives up its content
    /// transiently holds the other's placeholders until the caller finishes.
    fn swap_with_entry(&mut self, index: usize) {
        let entry = &mut self.workspace[index];
        std::mem::swap(&mut self.game, &mut entry.game);
        std::mem::swap(&mut self.ply, &mut entry.ply);
        std::mem::swap(&mut self.flipped, &mut entry.flipped);
        std::mem::swap(&mut self.review_tab, &mut entry.tab);
        std::mem::swap(&mut self.compact_panel, &mut entry.compact_panel);
        std::mem::swap(&mut self.variations, &mut entry.variations);
        std::mem::swap(&mut self.active_variation, &mut entry.active_variation);
        std::mem::swap(&mut self.selected_candidate, &mut entry.selected_candidate);
        std::mem::swap(&mut self.selected_square, &mut entry.selected_square);
        std::mem::swap(&mut self.promotion_pending, &mut entry.promotion_pending);
        std::mem::swap(&mut self.real_result, &mut entry.result);
        std::mem::swap(&mut self.bridge_error, &mut entry.error);
        std::mem::swap(&mut self.session, &mut entry.session);
        std::mem::swap(&mut self.real_progress, &mut entry.progress);
        std::mem::swap(&mut self.live_positions, &mut entry.live_positions);
        std::mem::swap(&mut self.live_running, &mut entry.live_running);
        std::mem::swap(&mut self.live_during_review, &mut entry.live_during_review);
        std::mem::swap(&mut self.live_error, &mut entry.live_error);
        std::mem::swap(&mut self.live_key, &mut entry.live_key);
        std::mem::swap(&mut self.profile, &mut entry.profile);
        std::mem::swap(&mut self.depth, &mut entry.depth);
        std::mem::swap(&mut self.manual_time, &mut entry.manual_time);
    }
    /// Parks the active review by moving its fields into its workspace entry,
    /// for use when another review is about to take over `State` immediately.
    /// Unlike [`Self::park_review`] this leaves placeholders in `State`, so it
    /// must not be used for navigation or document capture.
    fn park_review_swap(&mut self) {
        let Some(key) = self.active_workspace else {
            return;
        };
        let Some(index) = self.workspace.iter().position(|entry| entry.key == key) else {
            return;
        };
        let preserve_selection = self.page != Page::Review;
        let (square, promotion) = (
            self.workspace[index].selected_square,
            self.workspace[index].promotion_pending,
        );
        self.swap_with_entry(index);
        let entry = &mut self.workspace[index];
        if preserve_selection {
            entry.selected_square = square;
            entry.promotion_pending = promotion;
        }
        entry.parked = true;
    }
    pub fn activate_review(&mut self, key: u64) {
        self.session_menu = None;
        if !self.workspace.iter().any(|review| review.key == key) {
            return;
        }
        if self.page == Page::Play {
            self.park_play();
        }
        self.invalidate_history_load();
        if self.active_workspace == Some(key) && self.page == Page::Review {
            return;
        }
        if self.active_workspace == Some(key) {
            // Already live in `State`; only the ephemeral selection may have
            // been parked while away. A hollow entry has nothing to restore.
            if let Some(entry) = self.workspace.iter().find(|entry| entry.key == key)
                && entry.parked
            {
                self.selected_square = entry.selected_square;
                self.promotion_pending = entry.promotion_pending;
            }
        } else {
            // Move, don't clone: park the outgoing review into its entry and
            // move the incoming review's fields into `State` by swapping.
            self.park_review_swap();
            let Some(index) = self.workspace.iter().position(|entry| entry.key == key) else {
                return;
            };
            self.swap_with_entry(index);
            let entry = &mut self.workspace[index];
            // The swap can leave an older snapshot of the outgoing review
            // in this slot. Never expose that review's session or results:
            // default every swapped field, not just the session-bearing
            // ones, so the hollow slot carries no stale view scalars.
            // Only the ephemeral selection mirrors the live review, matching
            // the parked-selection convention in `park_review`.
            entry.game = Game::empty();
            entry.ply = 0;
            entry.flipped = false;
            entry.tab = ReviewTab::default();
            entry.compact_panel = false;
            entry.variations.clear();
            entry.active_variation = None;
            entry.selected_candidate = 0;
            entry.result = None;
            entry.error = None;
            entry.session = Default::default();
            entry.progress = None;
            entry.live_positions = Default::default();
            entry.live_running = false;
            entry.live_during_review = false;
            entry.live_error = None;
            entry.live_key = None;
            entry.profile = self.profile;
            entry.depth = self.depth;
            entry.manual_time = self.manual_time;
            entry.selected_square = self.selected_square;
            entry.promotion_pending = self.promotion_pending;
            entry.parked = false;
            self.active_workspace = Some(key);
        }
        self.page = Page::Review;
        self.playing = false;
        self.analysis_settings_open = false;
        if self.session.id().is_none() && self.bridge.is_some() {
            let Some(entry) = self.workspace.iter().find(|entry| entry.key == key) else {
                return;
            };
            let config = entry.config.clone();
            self.resume_review(config);
        }
    }
    pub(super) fn restore_review_promotion(&mut self) {
        if let Some(saved) = self
            .workspace
            .iter()
            .find(|entry| Some(entry.key) == self.active_workspace)
        {
            self.promotion_pending = saved.promotion_pending;
            self.selected_square = saved.selected_square;
        }
    }
    fn resume_review(&mut self, mut config: ReviewConfig) {
        config.initial_result = self.real_result.clone();
        if let Some(bridge) = &self.bridge {
            let live_during_review = State::allows_live_during_review(bridge, &config);
            let id = format!(
                "workspace-{}-{}",
                self.active_workspace.unwrap_or(0),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            );
            match bridge.open(&id, config) {
                Ok(()) => {
                    self.session.open(id);
                    self.bridge_error = None;
                    self.live_during_review = live_during_review;
                    if self.real_result.is_none() {
                        self.real_progress = Some((0, self.game.moves.len() + 1));
                    }
                }
                Err(error) => {
                    self.live_during_review = false;
                    self.bridge_error = Some(error);
                }
            }
        }
    }
    pub(super) fn with_review_session(&mut self, id: &str, f: impl FnOnce(&mut Self)) -> bool {
        if self.active_workspace.is_some() && self.session.id() == Some(id) {
            f(self);
            return true;
        }
        let Some(index) = self.workspace.iter().position(|review| {
            Some(review.key) != self.active_workspace && review.session.id() == Some(id)
        }) else {
            return false;
        };
        let mut saved = self.workspace.remove(index);
        self.swap_review_event_state(&mut saved);
        let playing = self.playing;
        f(self);
        self.playing = playing;
        self.swap_review_event_state(&mut saved);
        self.workspace.insert(index, saved);
        true
    }
    fn swap_review_event_state(&mut self, saved: &mut WorkspaceReview) {
        std::mem::swap(&mut self.session, &mut saved.session);
        std::mem::swap(&mut self.real_result, &mut saved.result);
        std::mem::swap(&mut self.real_progress, &mut saved.progress);
        std::mem::swap(&mut self.bridge_error, &mut saved.error);
        std::mem::swap(&mut self.live_positions, &mut saved.live_positions);
        std::mem::swap(&mut self.live_running, &mut saved.live_running);
        std::mem::swap(&mut self.live_during_review, &mut saved.live_during_review);
        std::mem::swap(&mut self.live_error, &mut saved.live_error);
        std::mem::swap(&mut self.live_key, &mut saved.live_key);
        std::mem::swap(&mut self.variations, &mut saved.variations);
        std::mem::swap(&mut self.active_variation, &mut saved.active_variation);
    }
    pub fn retry_review(&mut self) {
        if let Some(key) = self.active_workspace
            && let Some(saved) = self.workspace.iter().find(|s| s.key == key)
        {
            let config = saved.config.clone();
            self.cancel_review();
            self.resume_review(config);
        } else {
            self.start_review();
        }
    }
    pub fn close_review(&mut self, key: u64) {
        if self.session_drag.as_ref().is_some_and(|drag| {
            drag.item
                == crate::session_style::DragItem::Session(
                    crate::session_style::SessionKey::Review(key),
                )
        }) {
            self.session_drag = None;
        }
        self.session_menu = None;
        self.invalidate_history_load();
        let original_page = self.page;
        let Some(index) = self.workspace.iter().position(|s| s.key == key) else {
            return;
        };
        let active = self.active_workspace == Some(key);
        if active {
            self.cancel_review();
            self.active_workspace = None;
        } else if let Some(id) = self.workspace[index].session.close()
            && let Some(bridge) = &self.bridge
        {
            bridge.close(id);
        }
        self.forget_session_order(crate::session_style::SessionKey::Review(key));
        self.workspace.remove(index);
        if active && original_page != Page::Review {
            self.real_result = None;
            self.bridge_error = None;
            self.game = Game::empty();
            self.variations.clear();
            self.active_variation = None;
            self.ply = 0;
            if self.previous_page == Page::Review {
                self.previous_page = Page::Home;
            }
        }
        if active && original_page == Page::Review {
            if let Some(next) = self
                .workspace
                .get(index.min(self.workspace.len().saturating_sub(1)))
            {
                self.activate_review(next.key);
            } else {
                self.real_result = None;
                self.bridge_error = None;
                self.game = Game::empty();
                self.variations.clear();
                self.active_variation = None;
                self.ply = 0;
                self.page = Page::Home;
            }
        }
    }
}

impl WorkspaceReview {
    pub(crate) fn checkpoint_hash(&self, hash: &mut impl std::hash::Hasher) {
        debug_assert!(self.parked, "checkpoint_hash on a hollow active entry");
        use std::hash::Hash;

        (
            self.key,
            self.ply,
            self.flipped,
            self.tab as u8,
            self.compact_panel,
            self.active_variation,
            self.selected_candidate,
            self.selected_square,
            self.promotion_pending,
        )
            .hash(hash);
        (
            self.result.is_some(),
            self.progress,
            self.profile as u8,
            self.depth,
            self.manual_time,
        )
            .hash(hash);
        self.variations.revision().hash(hash);
    }
    pub(crate) fn persisted(&self) -> crate::session_store::SavedReview {
        debug_assert!(self.parked, "persisted() on a hollow active entry");
        use crate::session_store::{ReviewView, SavedReview, SavedVariation};
        let mut config = self.config.clone();
        config.initial_result = self.result.clone();
        SavedReview {
            key: self.key,
            folder_id: self.folder_id.clone(),
            config,
            resume: self.progress.is_some() && self.error.is_none(),
            view: ReviewView {
                avatar_key: self.game.avatar_key.clone(),
                ply: self.ply,
                flipped: self.flipped,
                tab: self.tab,
                compact_panel: self.compact_panel,
                variations: self
                    .variations
                    .iter()
                    .enumerate()
                    .map(|(i, _)| SavedVariation::capture(&self.variations, i))
                    .collect(),
                active_variation: self.active_variation,
                selected_candidate: self.selected_candidate,
                selected_square: self.selected_square,
                promotion: self.promotion_pending,
                profile: self.profile,
                depth: self.depth,
                manual_time: self.manual_time,
            },
        }
    }
    pub(crate) fn restore(saved: crate::session_store::SavedReview) -> Result<Self, String> {
        let mut game = crate::game::parse(&saved.config.pgn)?;
        game.avatar_key = saved.view.avatar_key.clone();
        if !(1..=128).contains(&saved.config.engine.depth) || !(1..=5).contains(&saved.config.lines)
        {
            return Err("Configuração de revisão inválida.".into());
        }
        let result = saved
            .config
            .initial_result
            .as_ref()
            .map(|result| {
                engineroom_backend::review::repository::validate_review(result)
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
                Ok::<_, String>(result.clone())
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
            game,
            ply,
            flipped: saved.view.flipped,
            tab: saved.view.tab,
            compact_panel: saved.view.compact_panel,
            variations,
            active_variation,
            selected_candidate: saved.view.selected_candidate.min(4),
            selected_square: saved.view.selected_square.filter(|s| *s < 64),
            promotion_pending,
            result,
            error: None,
            session: Default::default(),
            progress,
            live_positions: Default::default(),
            live_running: false,
            live_during_review: false,
            live_error: None,
            live_key: None,
            profile: saved.view.profile,
            depth: saved.view.depth,
            manual_time: saved.view.manual_time,
            parked: true,
        })
    }
}
impl State {
    pub(super) fn resume_restored_reviews(&mut self) {
        let Some(bridge) = &self.bridge else {
            return;
        };
        for index in 0..self.workspace.len() {
            let key = self.workspace[index].key;
            let is_active = self.active_workspace == Some(key);
            if is_active && !self.workspace[index].parked {
                // Hollow active entry: the authoritative session/result live
                // in `State`. Mirror the session identity (a small clone) so
                // the entry stays consistent, and never reopen over it.
                if self.session.id().is_some() {
                    self.workspace[index].session = self.session.clone();
                    self.workspace[index].progress = self.real_progress;
                    if self.workspace[index].error != self.bridge_error {
                        self.workspace[index].error = self.bridge_error.clone();
                    }
                    continue;
                }
                let id = format!("restored-{}-{}", key, self.clock.to_bits());
                let mut config = self.workspace[index].config.clone();
                config.initial_result = self.real_result.clone();
                match bridge.open(&id, config) {
                    Ok(()) => {
                        self.session.open(id);
                        self.bridge_error = None;
                        self.workspace[index].session = self.session.clone();
                        self.workspace[index].progress = self.real_progress;
                        self.workspace[index].error = None;
                    }
                    Err(error) => {
                        self.bridge_error = Some(error.clone());
                        self.workspace[index].error = Some(error);
                        self.workspace[index].progress = self.real_progress;
                    }
                }
                continue;
            }
            let entry = &mut self.workspace[index];
            if is_active && self.session.id().is_some() {
                entry.session = self.session.clone();
            }
            if entry.session.id().is_some() || (entry.progress.is_none() && !is_active) {
                continue;
            }
            let id = format!("restored-{}-{}", entry.key, self.clock.to_bits());
            let mut config = entry.config.clone();
            config.initial_result = entry.result.clone();
            match bridge.open(&id, config) {
                Ok(()) => entry.session.open(id),
                Err(error) => {
                    entry.error = Some(error);
                    entry.progress = None;
                }
            }
            if is_active {
                self.session = entry.session.clone();
                self.bridge_error = entry.error.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn switching_reviews_swaps_ownership_and_hollows_the_active_entry() {
        let mut state = crate::fixtures::workspace_scene();
        let first = state.workspace[0].key;
        let second = state.workspace[1].key;
        assert_eq!(state.active_workspace, Some(first));
        // Dirty every field the hollowing must reset, so the assertions
        // below fail if a field is ever left holding the previous review.
        state.ply = 3;
        state.flipped = true;
        state.review_tab = crate::state::ReviewTab::Analysis;
        state.compact_panel = true;
        state.active_variation = Some(0);
        state.selected_candidate = 2;
        state.live_running = true;
        state.live_error = Some("boom".into());
        state.depth = 42;
        state.variations.root(0, shakmaty::Chess::default());
        state.real_progress = Some((2, 9));
        let first_white = state.game.white.clone();
        assert!(state.real_result.is_some());
        // Corrupt the active entry's hollow placeholders. Switching swaps
        // twice (park A, then swap B in), so these placeholders — not A's
        // live values above — are what land in B's hollow slot. Only the
        // hollowing defaults in `activate_review` clear them, which is
        // what makes the hollow assertions below discriminating.
        let stale = state
            .workspace
            .iter_mut()
            .find(|entry| entry.key == first)
            .expect("first entry");
        stale.game = state.game.clone();
        stale.ply = 99;
        stale.flipped = true;
        stale.tab = crate::state::ReviewTab::Analysis;
        stale.compact_panel = true;
        stale.variations.root(0, shakmaty::Chess::default());
        stale.active_variation = Some(0);
        stale.selected_candidate = 3;
        stale.result = state.real_result.clone();
        stale.error = Some("stale".into());
        stale.progress = Some((1, 2));
        stale.live_running = true;
        stale.live_during_review = true;
        stale.live_error = Some("stale".into());
        stale.live_key = Some("stale-key".into());
        stale.profile = crate::state::Profile::Deep;
        stale.depth = 77;
        stale.manual_time = true;

        state.activate_review(second);
        assert_eq!(state.active_workspace, Some(second));
        assert_ne!(state.game.white, first_white);
        // The active slot is hollow: no stale scalars from the first review.
        let hollow = state
            .workspace
            .iter()
            .find(|entry| entry.key == second)
            .expect("second entry");
        assert!(!hollow.parked);
        assert_eq!(hollow.ply, 0);
        assert!(!hollow.flipped);
        assert_eq!(hollow.tab, crate::state::ReviewTab::default());
        assert!(!hollow.compact_panel);
        assert!(hollow.active_variation.is_none());
        assert_eq!(hollow.selected_candidate, 0);
        assert!(hollow.result.is_none());
        assert!(hollow.error.is_none());
        assert!(hollow.session.id().is_none());
        assert!(hollow.progress.is_none());
        assert!(hollow.live_positions.is_empty());
        assert!(hollow.variations.is_empty());
        assert!(hollow.live_error.is_none());
        assert!(hollow.live_key.is_none());
        assert!(!hollow.live_running);
        assert!(!hollow.live_during_review);
        assert_eq!(hollow.profile, state.profile);
        assert_eq!(hollow.depth, state.depth);
        assert_eq!(hollow.manual_time, state.manual_time);
        assert!(hollow.game.moves.is_empty());
        let parked_first = state
            .workspace
            .iter()
            .find(|entry| entry.key == first)
            .expect("first entry");
        assert!(parked_first.parked);
        assert_eq!(parked_first.ply, 3);

        state.activate_review(first);
        assert_eq!(state.ply, 3);
        assert!(state.flipped);
        assert_eq!(state.review_tab, crate::state::ReviewTab::Analysis);
        assert_eq!(state.active_variation, Some(0));
        assert_eq!(state.selected_candidate, 2);
        assert_eq!(state.live_error.as_deref(), Some("boom"));
        assert!(state.compact_panel);
        assert!(state.live_running);
        assert_eq!(state.depth, 42);
        assert_eq!(state.variations.len(), 1);
        assert_eq!(state.game.white, first_white);
        assert_eq!(state.real_progress, Some((2, 9)));
        assert!(state.real_result.is_some());
    }
}
