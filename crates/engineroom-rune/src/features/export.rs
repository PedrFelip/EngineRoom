//! Annotated PGN export of a finished review.
//!
//! The frontend owns only the native save dialog and the presentation of
//! the outcome. Generating and writing the PGN is a backend task
//! ([`Command::ExportPgn`](crate::bridge::Command::ExportPgn)) tracked by
//! request ID, so a result is applied only to the export that asked for it.
//! These transitions are pure: `State` performs the dialog and bridge I/O
//! they request.
//!
//! Each review keeps its own annotation policy choice: the standard marks,
//! or a Luau policy (Coach, Worksheet or a user script) that the backend
//! runs sandboxed both for the export and for the in-memory preview.
use engineroom_backend::{
    export::{Annotations, ExportPolicy, LuauPolicy, luau::Annotated},
    review::types::{FocusSide, ReviewResult},
};
use std::collections::HashMap;

/// What the review being exported contributed when the user asked.
pub(crate) struct Snapshot {
    pub pgn: String,
    pub review: Box<ReviewResult>,
    pub policy: ExportPolicy,
}

/// Annotation policy offered on the Summary card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum PolicyChoice {
    #[default]
    Standard,
    Coach,
    Worksheet,
    Custom,
}

impl PolicyChoice {
    pub(crate) const ALL: [Self; 4] = [Self::Standard, Self::Coach, Self::Worksheet, Self::Custom];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Standard => "Padrão",
            Self::Coach => "Coach",
            Self::Worksheet => "Worksheet",
            Self::Custom => "Personalizado",
        }
    }
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Standard => "Marca erros e erros graves com a alternativa do motor.",
            Self::Coach => {
                "Script Luau: marca blunders e mostra até quatro meios-lances da melhor linha."
            }
            Self::Worksheet => {
                "Script Luau: pergunta pelo melhor lance antes de cada lance desafiante, sem revelar a linha do motor."
            }
            Self::Custom => "Usa um script .luau local para decidir todas as anotações.",
        }
    }
}

/// A user policy loaded through the backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CustomScript {
    pub name: String,
    pub source: String,
}

/// One review's export choices.
#[derive(Clone, Debug, Default)]
pub(crate) struct ExportChoice {
    pub policy: PolicyChoice,
    pub custom: Option<CustomScript>,
    /// Lets a custom script read engine lines. Never applies to Worksheet.
    pub engine_lines: bool,
    /// Last failure picking or loading a custom script.
    pub script_error: Option<String>,
}

impl ExportChoice {
    /// The backend policy, or `None` while Personalizado has no script.
    pub(crate) fn policy(&self, focus_side: FocusSide) -> Option<ExportPolicy> {
        let annotations = match self.policy {
            PolicyChoice::Standard => Annotations::Standard,
            PolicyChoice::Coach => Annotations::Luau(LuauPolicy::Coach),
            PolicyChoice::Worksheet => Annotations::Luau(LuauPolicy::Worksheet),
            PolicyChoice::Custom => Annotations::Luau(LuauPolicy::Custom {
                source: self.custom.as_ref()?.source.clone(),
                engine_lines: self.engine_lines,
            }),
        };
        Some(ExportPolicy {
            annotations,
            focus_side,
        })
    }
}

/// Lifecycle of the annotation preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreviewStatus {
    Loading,
    Ready,
    Error,
}

/// The in-memory annotation preview of one review. Its cursor is a
/// half-move independent of the review's ply, so walking annotations never
/// changes the review's navigation, tab or variations.
pub(crate) struct Preview {
    pub flipped: bool,
    pub key: u64,
    pub policy: PolicyChoice,
    pub request_id: u64,
    pub status: PreviewStatus,
    pub data: Option<Box<Annotated>>,
    pub error: Option<String>,
    pub cursor: usize,
}

impl Preview {
    /// The row shown at the cursor.
    pub(crate) fn current(&self) -> Option<&engineroom_backend::export::luau::PlyPreview> {
        self.data.as_ref()?.plies.get(self.cursor.checked_sub(1)?)
    }
    /// Number of rows carrying an annotation.
    pub(crate) fn annotation_count(&self) -> usize {
        self.data.as_ref().map_or(0, |data| {
            data.plies.iter().filter(|row| row.has_annotation()).count()
        })
    }
    /// One-based position of the cursor among annotated rows.
    pub(crate) fn annotation_index(&self) -> usize {
        self.data.as_ref().map_or(0, |data| {
            data.plies
                .iter()
                .take(self.cursor)
                .filter(|row| row.has_annotation())
                .count()
        })
    }
    /// Moves to the next (`forward`) or previous annotated row.
    pub(crate) fn step(&mut self, forward: bool) {
        let Some(data) = &self.data else {
            return;
        };
        let annotated = |ply: &usize| data.plies[ply - 1].has_annotation();
        let target = if forward {
            (self.cursor + 1..=data.plies.len()).find(annotated)
        } else {
            (1..self.cursor).rev().find(annotated)
        };
        if let Some(ply) = target {
            self.cursor = ply;
        }
    }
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
    /// Policy choice per review key; dropped when the review closes.
    pub(crate) choices: HashMap<u64, ExportChoice>,
    /// Lazily started `.luau` picker and the review waiting for it.
    pub script_dialog: Option<crate::file_dialog::FileDialog>,
    pub(crate) script_pick: Option<u64>,
    /// Backend script read in flight: `(request_id, review key, file name)`.
    pub(crate) script_load: Option<(u64, u64, String)>,
    /// The open annotation preview, if any.
    pub(crate) preview: Option<Preview>,
    next_job: u64,
    /// Lazily started save-dialog worker.
    pub dialog: Option<crate::file_dialog::FileDialog>,
    pending: Option<Pending>,
    outcome: Option<(u64, Result<(), String>)>,
    next_request: u64,
}

static DEFAULT_CHOICE: std::sync::LazyLock<ExportChoice> =
    std::sync::LazyLock::new(ExportChoice::default);

impl ExportState {
    /// The policy choice of review `key`.
    pub(crate) fn choice(&self, key: Option<u64>) -> &ExportChoice {
        key.and_then(|key| self.choices.get(&key))
            .unwrap_or(&DEFAULT_CHOICE)
    }
    pub(crate) fn choice_mut(&mut self, key: u64) -> &mut ExportChoice {
        self.choices.entry(key).or_default()
    }
    /// A fresh ID for a preview or script read.
    pub(crate) fn next_job(&mut self) -> u64 {
        self.next_job += 1;
        self.next_job
    }
    /// A script read finished: stores it on its review when still current.
    pub(crate) fn script_loaded(&mut self, request_id: u64, result: Result<String, String>) {
        let Some((current, key, name)) = self.script_load.take_if(|(id, ..)| *id == request_id)
        else {
            return;
        };
        let _ = current;
        let choice = self.choice_mut(key);
        match result {
            Ok(source) => {
                choice.custom = Some(CustomScript { name, source });
                choice.script_error = None;
            }
            Err(error) => choice.script_error = Some(error),
        }
    }
    /// A preview result; stale or foreign results are ignored.
    pub(crate) fn preview_finished(
        &mut self,
        request_id: u64,
        result: Result<Box<Annotated>, String>,
    ) {
        let Some(preview) = self
            .preview
            .as_mut()
            .filter(|preview| preview.request_id == request_id)
        else {
            return;
        };
        match result {
            Ok(data) => {
                let rows = data.plies.len();
                if preview.cursor == 0 && rows > 0 {
                    // Ply 0 has no row: land on the first annotation.
                    preview.cursor = data
                        .plies
                        .iter()
                        .position(|row| row.has_annotation())
                        .map_or(1, |index| index + 1);
                }
                preview.cursor = preview.cursor.min(rows);
                preview.status = PreviewStatus::Ready;
                preview.error = None;
                preview.data = Some(data);
            }
            Err(error) => {
                preview.status = PreviewStatus::Error;
                preview.error = Some(error);
                preview.data = None;
            }
        }
    }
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
        self.choices.remove(&key);
        if self
            .preview
            .as_ref()
            .is_some_and(|preview| preview.key == key)
        {
            self.preview = None;
        }
        self.script_load.take_if(|(_, owner, _)| *owner == key);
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

    #[test]
    fn custom_policy_needs_a_script_and_worksheet_never_discloses_lines() {
        let mut choice = ExportChoice {
            policy: PolicyChoice::Custom,
            engine_lines: true,
            ..ExportChoice::default()
        };
        assert!(choice.policy(FocusSide::White).is_none());
        choice.custom = Some(CustomScript {
            name: "a.luau".into(),
            source: "return {annotations={}}".into(),
        });
        assert!(matches!(
            choice.policy(FocusSide::Black).unwrap().annotations,
            Annotations::Luau(LuauPolicy::Custom {
                engine_lines: true,
                ..
            })
        ));
        choice.policy = PolicyChoice::Worksheet;
        let policy = choice.policy(FocusSide::Black).unwrap();
        assert_eq!(policy.annotations, Annotations::Luau(LuauPolicy::Worksheet));
        assert_eq!(policy.focus_side, FocusSide::Black);
    }

    #[test]
    fn script_reads_and_previews_apply_only_to_their_request() {
        let mut export = ExportState::default();
        let id = export.next_job();
        export.script_load = Some((id, 3, "p.luau".into()));
        export.script_loaded(id + 1, Ok("stale".into()));
        assert!(export.choice(Some(3)).custom.is_none());
        export.script_loaded(id, Ok("return {}".into()));
        assert_eq!(
            export.choice(Some(3)).custom.as_ref().unwrap().name,
            "p.luau"
        );
        assert!(
            export.choice(Some(4)).custom.is_none(),
            "choices are per review"
        );

        export.preview = Some(Preview {
            flipped: false,
            key: 3,
            policy: PolicyChoice::Coach,
            request_id: 9,
            status: PreviewStatus::Loading,
            data: None,
            error: None,
            cursor: 0,
        });
        export.preview_finished(8, Err("stale".into()));
        assert_eq!(
            export.preview.as_ref().unwrap().status,
            PreviewStatus::Loading
        );
        export.preview_finished(9, Err("falhou".into()));
        assert_eq!(
            export.preview.as_ref().unwrap().status,
            PreviewStatus::Error
        );
        export.forget(3);
        assert!(export.preview.is_none() && export.choices.is_empty());
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            pgn: "1. e4 *".into(),
            review: Box::new(crate::fixtures::result()),
            policy: Default::default(),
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
