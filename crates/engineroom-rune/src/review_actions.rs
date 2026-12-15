//! Review session intents: start, cancel, retry export, and the live
//! engine search that follows the visible position.
use super::*;
use crate::bridge::{BackendError, Bridge, Command};

impl State {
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
        let game = match core::extract(&self.import.pgn.text) {
            Ok(game) => game,
            Err(e) => {
                self.bridge_error = Some(e.to_string());
                self.navigate(Page::Review);
                return;
            }
        };
        let config = ReviewConfig {
            pgn: self.import.pgn.text.clone(),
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
            let parsed = match crate::game::parse(&self.import.pgn.text) {
                Ok(game) => game,
                Err(error) => {
                    self.bridge_error = Some(error);
                    self.navigate(Page::Review);
                    return;
                }
            };
            self.workspace.draft = ReviewData::draft(parsed, inherited_flipped);
        }
        self.bridge_error = None;
        self.register_review(config.clone());
        if !self.open_active_session(config) {
            let data = self.data_mut();
            data.live_during_review = false;
            data.bridge_error = Some("Serviço de análise indisponível.".into());
        }
        self.navigate(Page::Review);
    }
    pub fn cancel_review(&mut self) {
        self.exit_training();
        self.close_annotation_preview();
        if let Some(id) = self.data_mut().session.close()
            && let Some(bridge) = &self.bridge
        {
            let _ = bridge.send(crate::bridge::Command::CloseReview { id });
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
        self.data().real_result.is_some()
            && self.workspace.active.is_some()
            && self.export_policy().is_some()
    }
    pub fn export_busy(&self) -> bool {
        self.export.busy()
    }
    pub fn export_in_progress(&self) -> bool {
        self.export_busy() && self.export.pending_key() == self.workspace.active
    }
    pub fn export_outcome(&self) -> Option<&Result<(), String>> {
        self.export.outcome_for(self.workspace.active)
    }
    /// Asks where to save the active review's annotated PGN. The native
    /// dialog stays here; generation and writing run as a backend task.
    pub fn export_pgn(&mut self) {
        if self.export_busy() || self.bridge.is_none() {
            return;
        }
        let Some(review) = self.data().real_result.clone() else {
            return;
        };
        let Some(entry) = self
            .workspace
            .reviews
            .iter()
            .find(|entry| Some(entry.key) == self.workspace.active)
        else {
            return;
        };
        let key = entry.key;
        let pgn = entry.config.pgn.clone();
        let Some(policy) = self.export_policy() else {
            return;
        };
        let snapshot = crate::features::export::Snapshot {
            pgn,
            review: Box::new(review),
            policy,
        };
        if self.export.dialog.is_none()
            && let Some(wake) = &self.startup.wake
        {
            let wake = wake.clone();
            match crate::file_dialog::FileDialog::save_pgn(move || wake()) {
                Ok(dialog) => self.export.dialog = Some(dialog),
                Err(error) => {
                    self.export.begin(key, snapshot);
                    self.apply_export_pick(Err(crate::file_dialog::DialogError::new(
                        error.to_string(),
                    )));
                    return;
                }
            }
        }
        let Some(dialog) = &self.export.dialog else {
            self.export.begin(key, snapshot);
            self.apply_export_pick(Err(crate::file_dialog::DialogError::new("indisponível")));
            return;
        };
        if let Err(error) = dialog.request() {
            // A dead worker is recreated by the next attempt.
            self.export.dialog = None;
            self.export.begin(key, snapshot);
            self.apply_export_pick(Err(error));
            return;
        }
        self.export.begin(key, snapshot);
    }
    /// A finished save dialog: a chosen path is submitted to the backend.
    pub(super) fn apply_export_pick(
        &mut self,
        result: Result<Option<std::path::PathBuf>, crate::file_dialog::DialogError>,
    ) {
        let Some((request_id, path, snapshot)) = self
            .export
            .picked(result.map_err(|error| error.to_string()))
        else {
            return;
        };
        let sent = match &self.bridge {
            Some(bridge) => bridge.send(Command::ExportPgn {
                request_id,
                path,
                pgn: snapshot.pgn,
                review: snapshot.review,
                policy: snapshot.policy,
            }),
            None => Err(BackendError::Closed),
        };
        if let Err(error) = sent {
            self.export.rejected(request_id, error.to_string());
        }
    }
    /// Drops the export owned by a closing review, cancelling its backend
    /// task if it was already submitted.
    pub(super) fn forget_export(&mut self, key: u64) {
        if let Some(request_id) = self.export.forget(key)
            && let Some(bridge) = &self.bridge
        {
            let _ = bridge.send(Command::CancelExport { request_id });
        }
    }
    pub(super) fn sync_live(&mut self) {
        self.sync_live_with(Bridge::send);
    }

    fn sync_live_with(&mut self, send: impl FnOnce(&Bridge, Command) -> Result<(), BackendError>) {
        use engineroom_backend::review::types::{LiveRequest, LiveSettings};
        if self.page != Page::Review || self.workspace.active.is_none() {
            return;
        }
        if self.training.is_active() {
            // Challenge searches are driven by `training_attempt`, never by
            // review navigation.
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
            fast_pass: self.review.playing,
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
            self.review.playing
        );
        if self.data().live_key.as_ref() == Some(&key) {
            return;
        }
        let ready = self.live_ready();
        let live_engine = self.preferences.live_engine;
        let mut request_id = 0;
        self.workspace.update_live(|data| {
            data.live_key = Some(key);
            request_id = data.session.invalidate_live();
            data.live_running = live_engine && ready;
            data.live_error = None;
        });
        if let Some(bridge) = &self.bridge {
            if live_engine && ready {
                let request = LiveRequest {
                    fen,
                    variation_node_id: node_id,
                    source_fen,
                    source_analysis,
                    search_moves: Vec::new(),
                };
                match send(
                    bridge,
                    Command::AnalyzePosition {
                        id,
                        request_id,
                        request,
                        settings,
                    },
                ) {
                    Ok(()) => {}
                    Err(BackendError::Busy(_)) => {
                        // The request never entered the queue. Recompute it for
                        // the current position on the next live synchronization.
                        self.workspace.update_live(|data| data.live_key = None);
                    }
                    Err(error) => self.stop_live_with_error(error.to_string()),
                }
            } else if self.data().real_result.is_some() {
                // A live search is only ever submitted once the initial review
                // completed. Cancelling while it is still running would park the
                // bridge actor behind that review's `finished` acknowledgement
                // and block a queued Close. The request ID was invalidated above
                // for latest-wins/stale rejection; with no review result there is
                // no live work to stop, so no cancel intent is enqueued.
                let _ = bridge.send(crate::bridge::Command::CancelLive { id, request_id });
            }
        }
    }
    pub(super) fn stop_live_with_error(&mut self, error: String) {
        self.workspace.update_live(|data| {
            data.stop_live_with_error(error);
        });
        self.review.playing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engineroom_backend::runtime::Queue;
    use std::sync::Arc;

    #[test]
    fn busy_live_request_is_retried_without_duplicating_accepted_request() {
        let (bridge, _) = crate::bridge::tests::bridge(
            Arc::new(crate::bridge::tests::NoEngine),
            Arc::new(crate::bridge::tests::MemoryRepo::default()),
        );
        let mut state = State::fixture();
        state.bridge = Some(bridge);
        state.page = Page::Review;
        state.data_mut().session.open("live".into());
        state.preferences.live_engine = true;
        state.review.playing = true;

        let mut rejected_id = None;
        state.sync_live_with(|_, command| {
            let Command::AnalyzePosition { request_id, .. } = command else {
                panic!("expected live analysis");
            };
            rejected_id = Some(request_id);
            Err(BackendError::Busy(Queue::Sessions))
        });
        assert!(state.data().live_running);
        assert!(state.live_error().is_none());
        assert!(state.review.playing);

        let mut accepted_id = None;
        state.sync_live_with(|_, command| {
            let Command::AnalyzePosition { request_id, .. } = command else {
                panic!("expected live analysis");
            };
            accepted_id = Some(request_id);
            Ok(())
        });
        let rejected_id = rejected_id.expect("rejected request");
        let accepted_id = accepted_id.expect("retried request");
        assert!(accepted_id > rejected_id);
        assert!(
            !state
                .data_mut()
                .session
                .accepts("live", 1, Some(rejected_id))
        );
        assert!(
            state
                .data_mut()
                .session
                .accepts("live", 2, Some(accepted_id))
        );

        state.sync_live_with(|_, _| panic!("accepted request must not be duplicated"));
    }
}
