//! Annotated PGN export of a finished review.
//!
//! The frontend owns only the native save dialog and the presentation of
//! the outcome. Generating and writing the PGN is a backend task
//! ([`Command::ExportPgn`](crate::bridge::Command::ExportPgn)) tracked by
//! request ID, so a result is applied only to the export that asked for it.
//! These transitions are pure: `State` performs the dialog and bridge I/O
//! they request.
use engineroom_backend::review::types::ReviewResult;

/// What the review being exported contributed when the user asked.
pub(crate) struct Snapshot {
    pub pgn: String,
    pub review: Box<ReviewResult>,
}

/// The one export in flight, keyed by the workspace review that owns it.
enum Pending {
    /// Waiting for the native save dialog.
    Picking { key: u64, snapshot: Snapshot },
    /// Submitted to the backend as `request_id`.
    Writing { key: u64, request_id: u64 },
    /// The review closed while its dialog was open. The dialog's answer
    /// still arrives and must be discarded, so no other export may start
    /// until then: it would otherwise take this stale answer as its own.
    Abandoned,
}

impl Pending {
    fn key(&self) -> Option<u64> {
        match self {
            Self::Picking { key, .. } | Self::Writing { key, .. } => Some(*key),
            Self::Abandoned => None,
        }
    }
}

#[derive(Default)]
pub struct ExportState {
    /// Lazily started save-dialog worker.
    pub dialog: Option<crate::file_dialog::FileDialog>,
    pending: Option<Pending>,
    outcome: Option<(u64, Result<(), String>)>,
    next_request: u64,
}

impl ExportState {
    /// Whether an export is waiting for the dialog or the backend.
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    /// The review whose export is in flight.
    pub(crate) fn pending_key(&self) -> Option<u64> {
        self.pending.as_ref().and_then(Pending::key)
    }
    /// The last outcome of `key`'s export, if it is the latest one.
    pub(crate) fn outcome_for(&self, key: Option<u64>) -> Option<&Result<(), String>> {
        let (owner, outcome) = self.outcome.as_ref()?;
        (Some(*owner) == key).then_some(outcome)
    }
    /// Starts an export of `key`; refused while another one is in flight.
    pub(crate) fn begin(&mut self, key: u64, snapshot: Snapshot) -> bool {
        if self.busy() {
            return false;
        }
        self.pending = Some(Pending::Picking { key, snapshot });
        self.outcome = None;
        true
    }
    /// A finished save dialog. A chosen path yields the request to submit
    /// with its fresh ID; a cancelled dialog ends the export silently.
    pub(crate) fn picked(
        &mut self,
        result: Result<Option<std::path::PathBuf>, String>,
    ) -> Option<(u64, std::path::PathBuf, Snapshot)> {
        let (key, snapshot) = match self.pending.take() {
            Some(Pending::Picking { key, snapshot }) => (key, snapshot),
            // The answer of an abandoned dialog only frees the slot.
            Some(Pending::Abandoned) | None => return None,
            // A stray answer never touches a submitted export.
            writing @ Some(Pending::Writing { .. }) => {
                self.pending = writing;
                return None;
            }
        };
        match result {
            Ok(Some(path)) => {
                self.next_request += 1;
                let request_id = self.next_request;
                self.pending = Some(Pending::Writing { key, request_id });
                Some((request_id, path, snapshot))
            }
            Ok(None) => None,
            Err(error) => {
                self.outcome = Some((key, Err(format!("Seletor de arquivos: {error}"))));
                None
            }
        }
    }
    /// The backend refused the submission (for example, a busy queue).
    pub(crate) fn rejected(&mut self, request_id: u64, error: String) {
        self.finish(request_id, Err(error));
    }
    /// A backend result; results of superseded or cancelled requests are
    /// ignored.
    pub(crate) fn finish(&mut self, request_id: u64, result: Result<(), String>) {
        let Some(Pending::Writing {
            key,
            request_id: current,
        }) = self.pending
        else {
            return;
        };
        if current != request_id {
            return;
        }
        self.pending = None;
        self.outcome = Some((key, result));
    }
    /// Forgets the export of a closed review. Returns the backend request
    /// to cancel, if one was already submitted.
    pub(crate) fn forget(&mut self, key: u64) -> Option<u64> {
        if self
            .outcome
            .as_ref()
            .is_some_and(|(owner, _)| *owner == key)
        {
            self.outcome = None;
        }
        if self.pending_key() != Some(key) {
            return None;
        }
        match self.pending.take() {
            Some(Pending::Writing { request_id, .. }) => Some(request_id),
            Some(Pending::Picking { .. }) => {
                self.pending = Some(Pending::Abandoned);
                None
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        Snapshot {
            pgn: "1. e4 *".into(),
            review: Box::new(crate::fixtures::result()),
        }
    }

    #[test]
    fn chosen_path_submits_and_only_its_result_finishes() {
        let mut export = ExportState::default();
        assert!(export.begin(7, snapshot()));
        assert!(!export.begin(8, snapshot()), "one export at a time");
        let (request, path, _) = export
            .picked(Ok(Some("/tmp/a.pgn".into())))
            .expect("a chosen path is submitted");
        assert_eq!(path, std::path::PathBuf::from("/tmp/a.pgn"));
        export.finish(request + 1, Ok(()));
        assert!(export.busy(), "a stale result is ignored");
        export.finish(request, Ok(()));
        assert!(!export.busy());
        assert_eq!(export.outcome_for(Some(7)), Some(&Ok(())));
        assert_eq!(export.outcome_for(Some(8)), None);
    }

    #[test]
    fn cancelled_dialog_and_dialog_failure_end_the_export() {
        let mut export = ExportState::default();
        export.begin(1, snapshot());
        assert!(export.picked(Ok(None)).is_none());
        assert!(!export.busy());
        assert_eq!(export.outcome_for(Some(1)), None);

        export.begin(1, snapshot());
        assert!(export.picked(Err("sem portal".into())).is_none());
        assert!(matches!(export.outcome_for(Some(1)), Some(Err(_))));
    }

    #[test]
    fn rejected_submission_reports_and_frees_the_slot() {
        let mut export = ExportState::default();
        export.begin(3, snapshot());
        let (request, ..) = export.picked(Ok(Some("/tmp/b.pgn".into()))).unwrap();
        export.rejected(request, "Fila de exportação ocupada".into());
        assert!(!export.busy());
        assert!(matches!(export.outcome_for(Some(3)), Some(Err(_))));
    }

    #[test]
    fn closing_the_review_cancels_its_submitted_export() {
        let mut export = ExportState::default();
        export.begin(4, snapshot());
        assert_eq!(export.forget(4), None, "nothing submitted while picking");
        assert!(export.busy(), "the open dialog still owns the slot");
        assert!(
            !export.begin(9, snapshot()),
            "a stale answer must not be reused"
        );
        assert!(export.picked(Ok(Some("/tmp/c.pgn".into()))).is_none());
        assert!(!export.busy());

        export.begin(4, snapshot());
        let (request, ..) = export.picked(Ok(Some("/tmp/c.pgn".into()))).unwrap();
        assert_eq!(export.forget(5), None);
        assert_eq!(export.forget(4), Some(request));
        export.finish(request, Ok(()));
        assert_eq!(export.outcome_for(Some(4)), None);
    }
}
