//! Routing of backend and dialog events to the state that owns them.
//!
//! One poll drains the bridge and the native dialogs, splits the events by
//! delivery phase and hands each one to its owner: a feature state, the
//! match waiting for an engine reply or the review owning a session. The
//! phases keep the order the backend guarantees: imports, data and file
//! reads first, then file picks and export saves, then session lifecycle
//! and finally the analysis stream.
use super::State;
use crate::bridge::{BackendError, BackendEvent, BridgeLifecycle, DataEvent, ListScope};
use engineroom_backend::review::types::Envelope;

fn play_message(error: BackendError) -> String {
    match error {
        BackendError::Review(error) => error.message,
        other => other.to_string(),
    }
}

/// Events of one poll in the order they are applied.
#[derive(Default)]
pub(super) struct Routed {
    /// Imports, data results and file reads, in drain order.
    pub immediate: Vec<Immediate>,
    pub lifecycle: Vec<BridgeLifecycle>,
    pub reviews: Vec<Envelope>,
}

/// Events applied as soon as they are drained, before any session event.
pub(super) enum Immediate {
    Import(engineroom_backend::imports::Event),
    Data(DataEvent),
    File(Result<String, BackendError>),
}

impl Routed {
    pub(super) fn split(events: Vec<BackendEvent>) -> Self {
        let mut routed = Self::default();
        for event in events {
            match event {
                BackendEvent::Import(event) => routed.immediate.push(Immediate::Import(event)),
                BackendEvent::Data(event) => routed.immediate.push(Immediate::Data(event)),
                BackendEvent::File(result) => routed.immediate.push(Immediate::File(result)),
                BackendEvent::Lifecycle(event) => routed.lifecycle.push(event),
                BackendEvent::Review(envelope) => routed.reviews.push(envelope),
            }
        }
        routed
    }
}

impl State {
    /// Drains every event source once and applies the events to their
    /// owners. Returns whether anything visible may have changed.
    pub fn poll_bridge(&mut self) -> bool {
        self.sync_play();
        self.sync_live();
        self.sync_history();
        self.sync_saved_search();
        let mut changed = self.poll_preferences();
        changed |= self.avatars.as_mut().is_some_and(|avatars| avatars.poll());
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
        let scripts = self
            .export
            .script_dialog
            .as_ref()
            .map_or_else(Vec::new, |dialog| dialog.drain());
        let routed = Routed::split(events);
        for event in routed.immediate {
            changed |= self.apply_immediate(event);
        }
        for result in picks {
            self.apply_file_pick(result);
            changed = true;
        }
        for result in saves {
            self.apply_export_pick(result);
            changed = true;
        }
        for result in scripts {
            self.apply_script_pick(result);
            changed = true;
        }
        // Each session event goes straight to the entry owning its session,
        // active or in the background, with no state swapping.
        for event in routed.lifecycle {
            changed |= self.apply_lifecycle(event);
        }
        for envelope in routed.reviews {
            changed |= self.apply_review_envelope(envelope);
        }
        self.sync_training_errors();
        self.sync_live();
        changed
    }

    fn apply_immediate(&mut self, event: Immediate) -> bool {
        match event {
            Immediate::Import(event) => self.apply_import_event(event),
            Immediate::Data(DataEvent::Puzzle(event)) => self.apply_puzzle_event(event),
            Immediate::Data(event) => {
                self.apply_data_event(event);
                true
            }
            Immediate::File(result) => {
                self.apply_file_read(result.map_err(|error| error.to_string()));
                true
            }
        }
    }

    /// Routes one data event to the feature that owns it. Structured
    /// backend errors become presentation messages here.
    fn apply_data_event(&mut self, event: DataEvent) {
        let message = |error: BackendError| error.to_string();
        match event {
            DataEvent::PgnExport { request_id, result } => {
                self.export
                    .finish(request_id, result.map(|_| ()).map_err(message));
            }
            DataEvent::AnnotationPreview { request_id, result } => {
                self.export
                    .preview_finished(request_id, result.map_err(message));
            }
            DataEvent::LuauScript { request_id, result } => {
                self.export
                    .script_loaded(request_id, result.map_err(message));
            }
            DataEvent::Probe(result) => {
                self.engine_probe = match result {
                    Ok(name) => crate::engine_probe::Status::Success(name),
                    Err(error) => crate::engine_probe::Status::Error(error.to_string()),
                };
            }
            DataEvent::PlayAid(request, result) => {
                self.receive_play_aid(request, result.map_err(play_message))
            }
            DataEvent::PlayMove(request, result) => {
                self.receive_play_move(request, result.map_err(play_message))
            }
            DataEvent::Deleted(id, result) => {
                self.history.apply_deleted(id, result.map_err(message));
            }
            DataEvent::Games {
                scope,
                request_id,
                append,
                result,
            } => {
                let result = result.map_err(message);
                match scope {
                    ListScope::History => self.history.apply_listing(request_id, result, append),
                    ListScope::Recent => {
                        self.history.apply_recent(request_id, result);
                        self.read_thumbs();
                    }
                    ListScope::Search => self.palette.apply(request_id, result),
                }
            }
            DataEvent::GamePreviews(result) => {
                self.history.apply_previews(result.unwrap_or_default());
            }
            DataEvent::SavedSearch(saved) => {
                if let Some(saved) = saved {
                    self.apply_saved_search(*saved);
                }
            }
            DataEvent::Storage(result) => self.storage.apply_stats(result.map_err(message)),
            DataEvent::Cleared(result, history) => {
                self.apply_storage_cleared(result.map_err(message), history);
            }
            DataEvent::Game(result, reanalyze, request_id) => {
                self.apply_history_load(request_id, result.map_err(message), reanalyze);
            }
            DataEvent::Puzzle(event) => {
                self.apply_puzzle_event(event);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_keeps_drain_order_inside_each_phase() {
        let lifecycle =
            |id: &str| BackendEvent::Lifecycle(BridgeLifecycle::Opened { id: id.into() });
        let envelope = |sequence| {
            BackendEvent::Review(Envelope {
                session_id: "s".into(),
                sequence,
                request_id: None,
                event: engineroom_backend::review::types::Event::LiveStarted { fen: String::new() },
            })
        };
        let routed = Routed::split(vec![
            envelope(1),
            lifecycle("a"),
            BackendEvent::File(Ok("first".into())),
            BackendEvent::Data(DataEvent::Deleted(7, Ok(()))),
            envelope(2),
            lifecycle("b"),
            BackendEvent::File(Ok("second".into())),
        ]);
        let immediate: Vec<_> = routed
            .immediate
            .iter()
            .map(|event| match event {
                Immediate::File(Ok(text)) => text.as_str(),
                Immediate::Data(_) => "data",
                _ => "other",
            })
            .collect();
        assert_eq!(immediate, ["first", "data", "second"]);
        let ids: Vec<_> = routed
            .lifecycle
            .iter()
            .map(|event| match event {
                BridgeLifecycle::Opened { id } => id.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(ids, ["a", "b"]);
        let sequences: Vec<_> = routed.reviews.iter().map(|e| e.sequence).collect();
        assert_eq!(sequences, [1, 2]);
    }

    #[test]
    fn a_session_event_for_a_closed_review_is_dropped_without_a_redraw() {
        let mut state = State::fixture();
        assert!(!state.apply_lifecycle(BridgeLifecycle::Closed {
            id: "unknown".into()
        }));
        assert!(!state.apply_review_envelope(Envelope {
            session_id: "unknown".into(),
            sequence: 1,
            request_id: None,
            event: engineroom_backend::review::types::Event::LiveStarted { fen: String::new() },
        }));
    }
}

#[test]
fn play_errors_hide_operation_names_but_preserve_runtime_messages() {
    use engineroom_backend::review::types::{ReviewError, ReviewErrorCode};
    let error = ReviewError::new(
        ReviewErrorCode::InvalidPayload,
        "play.input",
        "FEN inválida.",
    );
    assert_eq!(play_message(BackendError::Review(error)), "FEN inválida.");
    assert_eq!(
        play_message(BackendError::Closed),
        BackendError::Closed.to_string()
    );
}
