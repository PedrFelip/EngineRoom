//! Effects of the export card: annotation policy, Luau script picking and
//! the in-memory annotation preview. The backend owns script reads, Luau
//! execution and disclosure rules; this module only routes intents.
use super::State;
use crate::bridge::{BackendError, Command};
use crate::features::export::{PolicyChoice, Preview, PreviewStatus};
use engineroom_backend::export::ExportPolicy;

impl State {
    /// The active review's export choice.
    pub fn export_choice(&self) -> &crate::features::export::ExportChoice {
        self.export.choice(self.workspace.active)
    }
    /// The policy the active review would export with, if complete.
    pub(crate) fn export_policy(&self) -> Option<ExportPolicy> {
        self.export_choice().policy(self.focus().side)
    }
    pub fn export_select_policy(&mut self, policy: PolicyChoice) {
        let Some(key) = self.workspace.active else {
            return;
        };
        self.export.choice_mut(key).policy = policy;
    }
    pub fn export_toggle_engine_lines(&mut self) {
        let Some(key) = self.workspace.active else {
            return;
        };
        let choice = self.export.choice_mut(key);
        choice.engine_lines = !choice.engine_lines;
    }
    pub fn script_loading(&self) -> bool {
        self.export
            .script_load
            .as_ref()
            .is_some_and(|(_, key, _)| Some(*key) == self.workspace.active)
            || (self.export.script_pick.is_some()
                && self.export.script_pick == self.workspace.active)
    }
    /// Opens the `.luau` picker for the active review.
    pub fn export_pick_script(&mut self) {
        let Some(key) = self.workspace.active else {
            return;
        };
        if self.export.script_pick.is_some() || self.export.script_load.is_some() {
            return;
        }
        if self.export.script_dialog.is_none()
            && let Some(wake) = &self.startup.wake
        {
            let wake = wake.clone();
            match crate::file_dialog::FileDialog::luau_script(move || wake()) {
                Ok(dialog) => self.export.script_dialog = Some(dialog),
                Err(error) => {
                    self.export.choice_mut(key).script_error =
                        Some(format!("Seletor de arquivos indisponível: {error}"));
                    return;
                }
            }
        }
        let Some(dialog) = &self.export.script_dialog else {
            self.export.choice_mut(key).script_error =
                Some("Seletor de arquivos indisponível.".into());
            return;
        };
        if let Err(error) = dialog.request() {
            self.export.script_dialog = None;
            self.export.choice_mut(key).script_error =
                Some(format!("Seletor de arquivos indisponível: {error}"));
            return;
        }
        self.export.script_pick = Some(key);
    }
    /// A finished `.luau` pick: the backend reads and bounds the file.
    pub(super) fn apply_script_pick(
        &mut self,
        result: Result<Option<std::path::PathBuf>, crate::file_dialog::DialogError>,
    ) {
        let Some(key) = self.export.script_pick.take() else {
            return;
        };
        if !self.workspace.reviews.iter().any(|entry| entry.key == key) {
            return;
        }
        let path = match result {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(error) => {
                self.export.choice_mut(key).script_error =
                    Some(format!("Seletor de arquivos indisponível: {error}"));
                return;
            }
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "script.luau".into());
        let request_id = self.export.next_job();
        let sent = match &self.bridge {
            Some(bridge) => bridge.send(Command::LoadLuauScript { request_id, path }),
            None => Err(BackendError::Closed),
        };
        match sent {
            Ok(()) => self.export.script_load = Some((request_id, key, name)),
            Err(error) => self.export.choice_mut(key).script_error = Some(error.to_string()),
        }
    }
    pub fn preview_open(&self) -> bool {
        self.export
            .preview
            .as_ref()
            .is_some_and(|preview| Some(preview.key) == self.workspace.active)
    }
    pub(crate) fn preview(&self) -> Option<&Preview> {
        self.export
            .preview
            .as_ref()
            .filter(|preview| Some(preview.key) == self.workspace.active)
    }
    pub fn can_preview_annotations(&self) -> bool {
        self.can_export_pgn()
            && self.export_choice().policy != PolicyChoice::Standard
            && self.export_policy().is_some()
    }
    /// Runs the selected Luau policy in memory and opens its preview.
    pub fn open_annotation_preview(&mut self) {
        if !self.can_preview_annotations() {
            return;
        }
        self.exit_training();
        let (Some(key), Some(policy), Some(review)) = (
            self.workspace.active,
            self.export_policy(),
            self.data().result().clone(),
        ) else {
            return;
        };
        let Some(pgn) = self
            .workspace
            .reviews
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| entry.config.pgn.clone())
        else {
            return;
        };
        self.review.export_open = false;
        let request_id = self.export.next_job();
        let choice = self.export_choice().policy;
        self.export.preview = Some(Preview {
            flipped: false,
            key,
            policy: choice,
            request_id,
            status: PreviewStatus::Loading,
            data: None,
            error: None,
            cursor: 0,
        });
        let sent = match &self.bridge {
            Some(bridge) => bridge.send(Command::PreviewAnnotations {
                request_id,
                pgn,
                review: Box::new(review),
                policy,
            }),
            None => Err(BackendError::Closed),
        };
        if let Err(error) = sent {
            self.export
                .preview_finished(request_id, Err(error.to_string()));
        }
    }
    /// Closes the preview without touching the review's navigation.
    pub fn close_annotation_preview(&mut self) {
        self.export.preview = None;
    }
    pub fn preview_step(&mut self, forward: bool) {
        if let Some(preview) = self
            .export
            .preview
            .as_mut()
            .filter(|preview| Some(preview.key) == self.workspace.active)
        {
            preview.step(forward);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        bridge::Bridge,
        features::export::Snapshot,
        state::{Page, ReviewTab},
    };
    use engineroom_backend::{
        db::mode::Mode,
        export::{Annotations, LuauPolicy},
        review::{
            engine::{Cancellation, EngineFactory, EnginePort, Task},
            repository::Repository,
            types::{RawPosition, Result, ReviewError, ReviewErrorCode},
        },
    };
    use std::{
        sync::{Arc, mpsc},
        time::{Duration, Instant},
    };

    struct NoEngine;
    impl EngineFactory for NoEngine {
        fn acquire<'a>(&'a self, _: &'a Cancellation) -> Task<'a, Result<Box<dyn EnginePort>>> {
            Box::pin(async {
                Err(ReviewError::new(
                    ReviewErrorCode::EngineSpawn,
                    "test.acquire",
                    "export tests never use an engine",
                ))
            })
        }
    }

    struct EmptyRepo;
    impl Repository for EmptyRepo {
        fn lookup<'a>(
            &'a self,
            fens: &'a [String],
            _: Mode,
            _: u32,
            _: u32,
        ) -> Task<'a, Result<Vec<Option<RawPosition>>>> {
            Box::pin(async move { Ok(vec![None; fens.len()]) })
        }
        fn put<'a>(
            &'a self,
            _: &'a [RawPosition],
            _: Mode,
            _: u32,
            _: u32,
        ) -> Task<'a, Result<()>> {
            Box::pin(async { Ok(()) })
        }
        fn save<'a>(
            &'a self,
            _: &'a engineroom_backend::review::types::ReviewConfig,
            _: &'a engineroom_backend::review::types::ReviewResult,
        ) -> Task<'a, Result<()>> {
            Box::pin(async { Ok(()) })
        }
        fn drain(&self) -> Task<'_, ()> {
            Box::pin(async {})
        }
    }

    fn state_with_bridge() -> (State, mpsc::Receiver<()>) {
        let (tx, wake) = mpsc::channel();
        let mut state = State::fixture();
        state.page = Page::Review;
        state.bridge = Some(
            Bridge::with_ports(
                Arc::new(NoEngine),
                Arc::new(EmptyRepo),
                Arc::new(move || {
                    let _ = tx.send(());
                }),
            )
            .expect("test bridge"),
        );
        (state, wake)
    }

    fn pump(state: &mut State, wake: &mpsc::Receiver<()>, done: impl Fn(&State) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !done(state) {
            assert!(Instant::now() < deadline, "export queue timeout");
            let _ = wake.recv_timeout(Duration::from_millis(50));
            state.poll_bridge();
        }
    }

    fn temp_path(label: &str, extension: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "engineroom-export-{label}-{}-{}.{extension}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ))
    }

    #[test]
    fn policy_choice_is_per_review_and_dropped_with_it() {
        let mut state = State::fixture();
        state.page = Page::Review;
        let first = state.workspace.active.expect("review");
        state.export_select_policy(PolicyChoice::Worksheet);
        assert_eq!(
            state.export_policy().expect("policy").annotations,
            Annotations::Luau(LuauPolicy::Worksheet)
        );
        assert_eq!(
            state.export_policy().expect("policy").focus_side,
            state.focus().side
        );
        state.close_review(first);
        assert!(state.export.choices.is_empty());
        assert_eq!(state.export_choice().policy, PolicyChoice::Standard);
    }

    #[test]
    fn custom_policy_without_a_script_cannot_export_or_preview() {
        let mut state = State::fixture();
        state.page = Page::Review;
        state.export_select_policy(PolicyChoice::Custom);
        assert!(!state.can_export_pgn());
        assert!(!state.can_preview_annotations());
        state.export_select_policy(PolicyChoice::Standard);
        assert!(state.can_export_pgn());
        assert!(!state.can_preview_annotations(), "Standard has no preview");
    }

    #[test]
    fn preview_runs_on_the_backend_and_never_touches_review_navigation() {
        let (mut state, wake) = state_with_bridge();
        state.go_to(5);
        state.set_review_tab(ReviewTab::Summary);
        state.export_select_policy(PolicyChoice::Coach);
        state.open_annotation_preview();
        assert!(state.preview_open());
        assert_eq!(
            state.preview().expect("preview").status,
            PreviewStatus::Loading
        );
        pump(&mut state, &wake, |s| {
            s.preview()
                .is_some_and(|p| p.status != PreviewStatus::Loading)
        });
        let preview = state.preview().expect("preview");
        assert_eq!(preview.status, PreviewStatus::Ready, "{:?}", preview.error);
        let current = preview.current().expect("annotated row");
        assert!(current.has_annotation(), "lands on the first annotation");
        let first = preview.cursor;
        state.preview_step(true);
        assert!(state.preview().expect("preview").cursor >= first);
        assert_eq!(state.ply(), 5, "preview has its own cursor");
        assert_eq!(state.review_tab(), ReviewTab::Summary);
        state.close_annotation_preview();
        assert!(!state.preview_open());
        assert_eq!(state.ply(), 5);
    }

    #[test]
    fn worksheet_preview_and_export_never_leak_the_engine_line() {
        let (mut state, wake) = state_with_bridge();
        state.export_select_policy(PolicyChoice::Worksheet);
        state.open_annotation_preview();
        pump(&mut state, &wake, |s| {
            s.preview()
                .is_some_and(|p| p.status != PreviewStatus::Loading)
        });
        let data = state
            .preview()
            .and_then(|p| p.data.as_ref())
            .expect("worksheet preview");
        assert!(data.plies.iter().any(|row| row.has_annotation()));
        for row in &data.plies {
            assert!(
                row.variation.is_empty(),
                "worksheet row has a line: {row:?}"
            );
            assert!(row.nag.is_none() && row.comment_after.is_none());
        }
        let preview_pgn = data.pgn.clone();

        let key = state.workspace.active.expect("review");
        let path = temp_path("worksheet", "pgn");
        let snapshot = Snapshot {
            pgn: state.active_review().expect("review").config.pgn.clone(),
            review: Box::new(state.real_result().clone().expect("result")),
            policy: state.export_policy().expect("worksheet"),
        };
        assert!(state.export.begin(key, snapshot));
        state.apply_export_pick(Ok(Some(path.clone())));
        pump(&mut state, &wake, |s| s.export_outcome().is_some());
        assert_eq!(state.export_outcome(), Some(&Ok(())));
        let written = std::fs::read_to_string(&path).expect("exported PGN");
        std::fs::remove_file(&path).expect("remove export");
        assert_eq!(
            written, preview_pgn,
            "export matches the preview byte for byte"
        );
        assert!(written.contains("Exercício"));
        // Comments may hold parentheses (the prompt does); variations may not.
        let mut depth = 0;
        let moves: String = written
            .chars()
            .filter(|c| {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => return depth == 0,
                }
                false
            })
            .collect();
        assert!(!moves.contains('('), "a variation leaked: {written}");
    }

    #[test]
    fn custom_script_is_read_by_the_backend_and_applies_to_its_review() {
        let (mut state, wake) = state_with_bridge();
        let key = state.workspace.active.expect("review");
        state.export_select_policy(PolicyChoice::Custom);
        let path = temp_path("custom", "luau");
        std::fs::write(
            &path,
            "return { annotations = { { ply = 1, commentAfter = \"Abertura\" } } }",
        )
        .expect("write script");
        state.export.script_pick = Some(key);
        state.apply_script_pick(Ok(Some(path.clone())));
        assert!(state.script_loading());
        pump(&mut state, &wake, |s| !s.script_loading());
        std::fs::remove_file(&path).expect("remove script");
        let choice = state.export_choice();
        assert!(choice.script_error.is_none(), "{:?}", choice.script_error);
        assert!(
            choice
                .custom
                .as_ref()
                .is_some_and(|c| c.name.ends_with(".luau"))
        );
        assert!(state.can_preview_annotations());

        state.open_annotation_preview();
        pump(&mut state, &wake, |s| {
            s.preview()
                .is_some_and(|p| p.status != PreviewStatus::Loading)
        });
        let row = state
            .preview()
            .and_then(|p| p.current())
            .expect("custom annotation");
        assert_eq!(row.ply, 1);
        assert_eq!(row.comment_after.as_deref(), Some("Abertura"));
    }

    #[test]
    fn wrong_extension_and_failing_script_report_structured_errors() {
        let (mut state, wake) = state_with_bridge();
        let key = state.workspace.active.expect("review");
        state.export_select_policy(PolicyChoice::Custom);
        let path = temp_path("not-luau", "txt");
        std::fs::write(&path, "return {}").expect("write file");
        state.export.script_pick = Some(key);
        state.apply_script_pick(Ok(Some(path.clone())));
        pump(&mut state, &wake, |s| !s.script_loading());
        std::fs::remove_file(&path).expect("remove file");
        assert!(state.export_choice().script_error.is_some());
        assert!(state.export_choice().custom.is_none());

        state.export.choice_mut(key).custom = Some(crate::features::export::CustomScript {
            name: "quebrado.luau".into(),
            source: "error('falhou')".into(),
        });
        state.open_annotation_preview();
        pump(&mut state, &wake, |s| {
            s.preview()
                .is_some_and(|p| p.status != PreviewStatus::Loading)
        });
        let preview = state.preview().expect("preview");
        assert_eq!(preview.status, PreviewStatus::Error);
        assert!(
            preview
                .error
                .as_deref()
                .is_some_and(|e| e.contains("Script Luau")),
            "{:?}",
            preview.error
        );
    }

    #[test]
    fn stale_preview_results_are_ignored_after_closing() {
        let (mut state, wake) = state_with_bridge();
        state.export_select_policy(PolicyChoice::Coach);
        state.open_annotation_preview();
        state.close_annotation_preview();
        // Let the backend answer the abandoned request.
        let _ = wake.recv_timeout(Duration::from_secs(5));
        state.poll_bridge();
        assert!(state.export.preview.is_none());
    }
}
