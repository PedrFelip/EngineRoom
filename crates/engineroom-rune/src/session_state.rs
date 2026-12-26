//! Persistent workspace capture and deferred restoration on the UI boundary.
use super::{Page, State};
use crate::{
    checkpoint_entries::Entries,
    session_store::{Delta, Event, Globals, Restored, SavedPlay, SavedSession, Store},
    session_style::SessionKey,
    startup::{GlobalStamp, WorkspaceStamp},
};
use std::sync::mpsc;

impl State {
    pub fn setup_startup(&mut self, wake: rune::Waker) {
        self.page = Page::Start;
        self.startup.wake = Some(wake.clone());
        self.start_backend();
        match crate::desktop_paths::data_dir() {
            Ok(dir) => {
                self.startup.store =
                    Some(Store::open(dir.join("workspace.json"), move || (wake)()));
            }
            Err(e) => {
                self.startup.error = Some(e.to_string());
                self.startup.loaded = true;
            }
        }
    }
    fn start_backend(&mut self) {
        if !self.startup.backend_started {
            self.startup.backend_started = true;
            if self.bridge.is_none() {
                let wake = self
                    .startup
                    .wake
                    .as_ref()
                    .expect("native startup waker")
                    .clone();
                let (sender, receiver) = mpsc::channel();
                self.startup.backend = Some(receiver);
                std::thread::spawn(move || {
                    let result = crate::bridge::Bridge::from_environment(wake.clone());
                    let _ = sender.send(result);
                    (wake)();
                });
            }
        }
    }
    #[cfg(test)]
    pub(crate) fn workspace_document(&self) -> crate::session_store::Document {
        crate::session_store::Document {
            version: 1,
            reviews: self
                .workspace
                .reviews
                .iter()
                .map(|entry| entry.persisted())
                .collect(),
            plays: self.play.sessions.iter().map(SavedPlay::capture).collect(),
            session_order: self.sessions.order.clone(),
            pgn: self.import.pgn.text.clone(),
            globals: self.workspace_globals(),
        }
    }

    fn workspace_globals(&self) -> Globals {
        Globals {
            active_review: self.workspace.active,
            active_play: self.play.active,
            page: self.page.persisted(),
            previous_page: self.previous_page.persisted(),
            section: self.section.persisted(),
            import_source: self.import.source,
            profile: self.profile(),
            depth: self.depth(),
            manual_time: self.manual_time(),
            sidebar: (self.sidebar.is_open(), self.sidebar.width()),
            inspector: (self.review_sidebar.is_open(), self.review_sidebar.width()),
            draft_fields: crate::session_store::DraftFields {
                history_filter: self.history.filter.text.clone(),
                chess_username: self.import.chess.username.text.clone(),
                chess_filter: self.import.chess.filter.text.clone(),
                chess_speed: self.import.chess.speed,
            },
            play_rating: self.play.rating,
            play_side: self.play.side,
            last_session: self.sessions.last_visited,
            presentation: Some(self.preferences.sessions.clone()),
        }
    }
    pub(crate) fn restore_workspace(&mut self, restored: Restored) {
        let Restored {
            globals,
            session_order,
            pgn,
            reviews,
            plays,
            draft,
        } = restored;
        self.workspace.reviews = Entries::restored(reviews);
        self.play.sessions = Entries::restored(plays);
        self.sessions.order = session_order;
        self.normalize_session_order();
        if let Some(presentation) = globals.presentation {
            self.preferences.sessions = presentation;
        }
        self.workspace.next_key = self
            .workspace
            .reviews
            .iter()
            .map(|v| v.key)
            .max()
            .unwrap_or(0);
        self.play.next_key = self.play.sessions.iter().map(|v| v.key).max().unwrap_or(0);
        self.workspace.active = None;
        self.play.active = None;
        self.page = Page::Home;
        if let Some(key) = globals.active_play {
            self.activate_play(key);
        }
        if let Some(key) = globals.active_review {
            self.activate_review(key);
        }
        self.import.pgn.replace_text(pgn);
        self.history
            .filter
            .replace_text(globals.draft_fields.history_filter);
        self.import
            .chess
            .username
            .replace_text(globals.draft_fields.chess_username);
        self.import
            .chess
            .filter
            .replace_text(globals.draft_fields.chess_filter);
        self.import.chess.speed = globals.draft_fields.chess_speed.min(4);
        // An earlier version left the searched username in the study field.
        if globals.import_source == super::ImportSource::ChessCom
            && self
                .import
                .pgn
                .text
                .trim()
                .eq_ignore_ascii_case(self.import.chess.username.text.trim())
        {
            self.import.pgn.replace_text("");
        }
        self.play.rating = globals
            .play_rating
            .clamp(crate::play::MIN_ELO, crate::play::MAX_ELO);
        self.play.side = globals.play_side;
        self.import.source = globals.import_source;
        self.workspace.default_profile = globals.profile;
        self.workspace.default_depth = globals.depth.clamp(1, 128);
        self.workspace.default_manual_time = globals.manual_time;
        self.sidebar.set_open(globals.sidebar.0);
        self.sidebar.set_width(globals.sidebar.1);
        self.review_sidebar.set_open(globals.inspector.0);
        self.review_sidebar.set_width(globals.inspector.1);
        self.section = globals.section;
        self.previous_page = globals.previous_page;
        if let Some(game) = draft {
            let flipped = self.workspace.draft.board.flipped;
            self.workspace.draft = crate::state::ReviewData::draft(game, flipped);
        }
        if self.previous_page == Page::Review && self.workspace.active.is_none() {
            self.previous_page = Page::Home;
        }
        self.page = match globals.page {
            Page::Review if self.workspace.active.is_none() => Page::Home,
            page => page,
        };
        // Selecting the restored sessions above counted as visits.
        self.sessions.last_visited = globals.last_session.or(match self.page {
            Page::Review => self.workspace.active.map(SessionKey::Review),
            Page::Play => self.play.active.map(SessionKey::Play),
            _ => None,
        });
        if self.page != Page::Review && self.page != Page::Play {
            // The draft was just replaced above (or is empty); review
            // selections stay in their entries for when Review reopens.
            self.workspace.draft.board.promotion = None;
            self.workspace.draft.board.selected_square = None;
        }
    }
    pub fn poll_startup(&mut self) -> bool {
        if !self.startup.enabled() {
            return false;
        }
        let mut changed = false;
        let events = self
            .startup
            .store
            .as_ref()
            .map_or_else(Vec::new, Store::drain);
        for event in events {
            match event {
                Event::Loaded(initial) => {
                    match initial {
                        Ok(restored) => {
                            if let Some(restored) = restored {
                                let has_presentation = restored.globals.presentation.is_some();
                                self.restore_workspace(*restored);
                                // The app always opens on the start page.
                                self.navigate(Page::Start);
                                self.startup.submitted =
                                    has_presentation.then(|| self.workspace_stamp());
                                self.sessions.order_dirty = false;
                            }
                            self.startup.writable = true;
                        }
                        Err(error) => self.startup.error = Some(error),
                    }
                    self.startup.loaded = true;
                    changed = true;
                }
                Event::Saved { result, requested } => {
                    if requested {
                        self.startup.checkpoint_in_flight = false;
                    }
                    let error = result.err();
                    changed |= error != self.startup.error;
                    self.startup.error = error;
                }
            }
        }
        if let Some(result) = self
            .startup
            .backend
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            match result {
                Ok(bridge) => self.bridge = Some(bridge),
                Err(e) => self.bridge_error = Some(e),
            }
            self.startup.backend = None;
            changed = true;
        }
        if self.startup.loaded && self.bridge.is_some() && !self.startup.ready_reported {
            self.startup.ready_reported = true;
            self.resume_restored_reviews();
            match self.page {
                Page::History => self.refresh_history(),
                Page::Start => self.refresh_recent(),
                _ => {}
            }
            if self.page == Page::Settings && self.section == super::SettingsSection::Storage {
                self.refresh_storage();
            }
            if std::env::var_os("ENGINE_ROOM_STARTUP_METRICS").is_some() {
                println!("ENGINE_ROOM_READY");
            }
        }
        if self.page == Page::Review
            && self.data().game.avatar_key.is_some()
            && self.avatars.is_none()
        {
            let wake = self
                .startup
                .wake
                .as_ref()
                .expect("native startup waker")
                .clone();
            self.setup_avatars(wake);
        }
        if self.page == Page::Review && self.startup.avatar_key != self.data().game.avatar_key {
            self.startup.avatar_key = self.data().game.avatar_key.clone();
            let key = self.data().game.avatar_key.clone();
            if let (Some(key), Some(avatars)) = (&key, &mut self.avatars) {
                avatars.request(key, 0, None);
                avatars.request(key, 1, None);
            }
        }
        changed
    }

    pub(crate) fn checkpoint_workspace(
        &mut self,
        now: f64,
        wake_after: impl FnOnce(std::time::Duration),
    ) -> bool {
        if !self.startup.writable || self.startup.checkpoint_in_flight {
            return false;
        }
        let stamp = self.workspace_stamp();
        if self.startup.unsent_checkpoint.is_some() || !self.workspace_is_dirty(stamp) {
            return false;
        }
        let elapsed = now - self.startup.last_checkpoint;
        if elapsed < 1.0 {
            wake_after(std::time::Duration::from_secs_f64(
                (1.0 - elapsed).clamp(0.01, 1.0),
            ));
            return false;
        }
        self.startup.last_checkpoint = now;
        let delta = self.capture_checkpoint(stamp);
        if let Some(store) = &self.startup.store {
            match store.save(delta) {
                Ok(()) => self.startup.checkpoint_in_flight = true,
                Err(unsent) => {
                    self.startup.unsent_checkpoint = Some(unsent);
                    self.startup.error = Some("Gravador de sessões indisponível.".into());
                    return true;
                }
            }
        }
        false
    }

    fn workspace_is_dirty(&self, stamp: WorkspaceStamp) -> bool {
        self.startup.submitted != Some(stamp)
            || self.sessions.order_dirty
            || self.workspace.reviews.is_dirty()
            || self.play.sessions.is_dirty()
    }

    fn workspace_stamp(&self) -> WorkspaceStamp {
        WorkspaceStamp {
            globals: GlobalStamp {
                active_review: self.workspace.active,
                active_play: self.play.active,
                last_session: self.sessions.last_visited,
                page: self.page.persisted(),
                previous_page: self.previous_page.persisted(),
                section: self.section.persisted(),
                import_source: self.import.source,
                review: (self.profile(), self.depth(), self.manual_time()),
                sidebar: (self.sidebar.is_open(), self.sidebar.width().to_bits()),
                inspector: (
                    self.review_sidebar.is_open(),
                    self.review_sidebar.width().to_bits(),
                ),
                draft_revisions: [
                    self.history.filter.revision(),
                    self.import.chess.username.revision(),
                    self.import.chess.filter.revision(),
                ],
                chess_speed: self.import.chess.speed,
                presentation_revision: self.sessions.presentation_revision,
                play: (self.play.rating, self.play.side),
            },
            pgn_revision: self.import.pgn.revision(),
        }
    }

    #[cfg(test)]
    pub(crate) fn take_workspace_changes(&mut self) -> Delta {
        self.capture_checkpoint(self.workspace_stamp())
    }

    fn capture_checkpoint(&mut self, stamp: WorkspaceStamp) -> Delta {
        let previous = self.startup.submitted.replace(stamp);
        let globals =
            (previous.map(|p| p.globals) != Some(stamp.globals)).then(|| self.workspace_globals());
        let pgn = (previous.map(|p| p.pgn_revision) != Some(stamp.pgn_revision))
            .then(|| self.import.pgn.text.clone());
        let order_dirty = std::mem::take(&mut self.sessions.order_dirty);
        let order = (previous.is_none() || order_dirty).then(|| self.sessions.order.clone());
        let (reviews, closed_reviews) = self.workspace.reviews.take_changes(|entry| {
            (
                SessionKey::Review(entry.key),
                Some(SavedSession::Review(Box::new(entry.persisted()))),
            )
        });
        let (plays, closed_plays) = self.play.sessions.take_changes(|entry| {
            (
                SessionKey::Play(entry.key),
                Some(SavedSession::Play(SavedPlay::capture(entry))),
            )
        });
        let sessions = reviews
            .into_iter()
            .chain(plays)
            .chain(
                closed_reviews
                    .into_iter()
                    .map(|key| (SessionKey::Review(key), None)),
            )
            .chain(
                closed_plays
                    .into_iter()
                    .map(|key| (SessionKey::Play(key), None)),
            )
            .collect();
        Delta {
            globals,
            order,
            pgn,
            sessions,
        }
    }

    #[cfg(test)]
    fn legacy_workspace_signature(&self, pgn_hash: u64) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for value in [
            self.page as u8,
            self.previous_page as u8,
            self.section.persisted() as u8,
            self.import.source as u8,
            self.profile() as u8,
            self.data().review_tab as u8,
        ] {
            value.hash(&mut hash);
        }
        pgn_hash.hash(&mut hash);
        self.sessions.order.hash(&mut hash);
        (
            &self.history.filter.text,
            &self.import.chess.username.text,
            &self.import.chess.filter.text,
            self.import.chess.speed,
            self.play.rating,
            self.play.side as u8,
        )
            .hash(&mut hash);
        (
            self.workspace.active,
            self.play.active,
            self.data().ply,
            self.flipped(),
            self.compact_panel(),
            self.depth(),
            self.manual_time(),
            self.workspace.default_profile as u8,
            self.workspace.default_depth,
            self.workspace.default_manual_time,
            self.data().result().is_some(),
            self.data().real_progress,
        )
            .hash(&mut hash);
        (
            self.sidebar.is_open(),
            self.sidebar.width().to_bits(),
            self.review_sidebar.is_open(),
            self.review_sidebar.width().to_bits(),
        )
            .hash(&mut hash);
        (
            self.selected_square(),
            self.promotion_pending(),
            self.active_variation(),
            self.data().selected_candidate,
        )
            .hash(&mut hash);
        self.data().variations.revision().hash(&mut hash);
        // Every entry hashes its own data, active or not, so background
        // progress/cursor changes dirty the checkpoint exactly like
        // visible ones when they are selected.
        for entry in &self.workspace.reviews {
            entry.folder_id.hash(&mut hash);
            entry.checkpoint_hash(&mut hash);
        }
        if self.workspace.active.is_none() {
            self.workspace.draft.checkpoint_hash(&mut hash);
        }
        for entry in &self.play.sessions {
            (
                entry.key,
                entry.game.human.is_white(),
                entry.game.rating,
                entry.game.moves.len(),
                entry.game.result,
                entry.cursor,
                entry.board.flipped,
                entry.board.promotion,
                &entry.folder_id,
            )
                .hash(&mut hash);
        }
        hash.finish()
    }
    pub fn flush_workspace(&mut self) {
        if !self.startup.writable {
            return;
        }
        self.poll_bridge();
        let stamp = self.workspace_stamp();
        let mut delta = self.capture_checkpoint(stamp);
        if let Some(mut unsent) = self.startup.unsent_checkpoint.take() {
            unsent.merge(delta);
            delta = *unsent;
        }
        if let Some(store) = &self.startup.store
            && let Err(error) = store.flush(delta)
        {
            eprintln!("workspace save: {error}");
        }
    }
}

#[cfg(test)]
mod revision_tests {
    use super::State;

    /// Plays the human move `text` in match `index`, leaving the engine to move.
    fn human_move(state: &mut State, index: usize, text: &str) {
        let game = &mut state.play.sessions[index].game;
        let m = text
            .parse::<shakmaty::uci::UciMove>()
            .unwrap()
            .to_move(game.position())
            .unwrap();
        game.push(m).unwrap();
    }

    #[test]
    fn same_length_draft_edits_and_variation_changes_are_saved() {
        use crate::session_store::SavedSession;
        let mut state = State::fixture();
        state.import.pgn.replace_text("1. e4 *");
        state.capture_checkpoint(state.workspace_stamp());
        state.import.pgn.replace_text("1. d4 *");
        let draft = state.capture_checkpoint(state.workspace_stamp());
        assert_eq!(draft.pgn.as_deref(), Some("1. d4 *"));
        assert!(draft.sessions.is_empty());
        state.explore_candidate();
        let delta = state.capture_checkpoint(state.workspace_stamp());
        let [(_, Some(SavedSession::Review(review)))] = delta.sessions.as_slice() else {
            panic!("only the changed review should be captured");
        };
        assert_eq!(review.view.active_variation, Some(0));
        assert!(!review.view.variations.is_empty());
    }

    #[test]
    fn background_review_marks_resume_transitions_but_skips_live_events() {
        use crate::{session_store::SavedSession, session_style::SessionKey};
        use engineroom_backend::review::types::{Envelope, Event, Progress};

        let mut state = crate::fixtures::workspace_scene();
        let review = &mut state.workspace.reviews[1];
        let key = review.key;
        review.data.session.open("background".into());
        review.data.real_progress = None;
        let result = state.workspace.reviews[0].data.result().clone().unwrap();
        state.capture_checkpoint(state.workspace_stamp());
        let route = |state: &mut State, sequence, event| {
            assert_eq!(
                state.workspace.route_envelope(Envelope {
                    session_id: "background".into(),
                    sequence,
                    request_id: None,
                    event,
                }),
                Some(false)
            );
        };
        let progress = |completed| Event::Progress {
            progress: Progress {
                stage: "test".into(),
                completed,
                total: 17,
                current_ply: completed,
                phase: None,
                cached_positions: 0,
                engine_positions: completed,
                remaining_budget_ms: None,
                update: None,
            },
        };
        route(&mut state, 1, progress(1));
        let delta = state.capture_checkpoint(state.workspace_stamp());
        assert!(matches!(delta.sessions.as_slice(), [
            (SessionKey::Review(saved), Some(SavedSession::Review(review)))
        ] if *saved == key && review.resume));

        route(&mut state, 2, progress(2));
        route(&mut state, 3, Event::LiveStarted { fen: String::new() });
        assert!(!state.workspace_is_dirty(state.workspace_stamp()));
        route(&mut state, 4, Event::Completed { result });
        let delta = state.capture_checkpoint(state.workspace_stamp());
        assert!(matches!(delta.sessions.as_slice(), [
            (SessionKey::Review(saved), Some(SavedSession::Review(review)))
        ] if *saved == key && !review.resume && review.config.initial_result.is_some()));
    }

    #[test]
    fn selecting_another_match_only_captures_globals_and_closing_emits_a_tombstone() {
        use crate::session_style::SessionKey;

        let mut state = crate::fixtures::play_scene(2);
        state.activate_play(1);
        state.take_workspace_changes();
        state.activate_play(2);
        let delta = state.take_workspace_changes();
        assert_eq!(delta.globals.unwrap().active_play, Some(2));
        assert!(delta.sessions.is_empty());

        state.close_play(1);
        let delta = state.take_workspace_changes();
        assert!(matches!(
            delta.sessions.as_slice(),
            [(SessionKey::Play(1), None)]
        ));
        assert_eq!(delta.order.unwrap().last(), Some(&SessionKey::Play(2)));
    }

    #[test]
    fn ignores_file_drop_while_workspace_is_restoring() {
        let mut state = State::default();
        state.startup.wake = Some(std::sync::Arc::new(|| {}));
        state.drop_pgn_files(&[]);
        assert!(state.import.error.is_none());
        state.startup.loaded = true;
        state.drop_pgn_files(&[]);
        assert!(state.import.error.is_some());
    }

    #[test]
    fn last_edit_waits_for_the_checkpoint_deadline_and_previous_ack() {
        use crate::session_store::Store;
        use std::{
            sync::{Arc, mpsc},
            time::Duration,
        };

        let dir = tempfile::tempdir().unwrap();
        let (wake, events) = mpsc::channel();
        let mut state = State::default();
        state.startup.wake = Some(Arc::new(|| {}));
        state.startup.store = Some(Store::open(dir.path().join("workspace.json"), move || {
            let _ = wake.send(());
        }));
        let no_timer = |_| panic!("unexpected checkpoint timer");
        state.checkpoint_workspace(1.0, no_timer);
        assert!(!state.startup.checkpoint_in_flight);
        events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(state.poll_startup());
        assert!(state.startup.writable);

        let mut scheduled = None;
        state.checkpoint_workspace(0.75, |delay| scheduled = Some(delay));
        assert_eq!(scheduled, Some(Duration::from_millis(250)));
        assert!(!state.startup.checkpoint_in_flight);
        state.checkpoint_workspace(1.0, no_timer);
        assert!(state.startup.checkpoint_in_flight);

        state.import.pgn.replace_text("1. d4 *");
        state.checkpoint_workspace(2.0, no_timer);
        assert_eq!(state.startup.last_checkpoint, 1.0);
        events.recv_timeout(Duration::from_secs(5)).unwrap();
        state.poll_startup();
        assert!(!state.startup.checkpoint_in_flight);
        state.checkpoint_workspace(2.0, no_timer);
        events.recv_timeout(Duration::from_secs(5)).unwrap();
        state.poll_startup();
        assert!(!state.startup.checkpoint_in_flight);
        assert!(!state.workspace_is_dirty(state.workspace_stamp()));

        let (wake, events) = mpsc::channel();
        let mut reopened = State::default();
        reopened.startup.wake = Some(Arc::new(|| {}));
        reopened.startup.store = Some(Store::open(dir.path().join("workspace.json"), move || {
            let _ = wake.send(());
        }));
        events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(reopened.poll_startup());
        assert_eq!(reopened.import.pgn.text, "1. d4 *");
    }

    #[test]
    fn the_app_opens_on_the_start_page_and_never_writes_its_name() {
        use crate::{session_store::Store, session_style::SessionKey, state::Page};
        use std::{
            sync::{Arc, mpsc},
            time::Duration,
        };

        let mut state = crate::fixtures::play_scene(2);
        state.activate_play(1);
        state.navigate(Page::Start);
        state.show_settings(crate::state::SettingsSection::Shortcuts);
        assert_eq!(state.previous_page, Page::Start);
        let saved = |state: &State| serde_json::to_value(state.workspace_document()).unwrap();
        assert_eq!(saved(&state)["previous_page"], "Home");
        assert_eq!(saved(&state)["section"], "Preferences");
        state.navigate(Page::Start);
        let mut document = saved(&state);
        assert_eq!(document["page"], "Home");

        let open = |document: &serde_json::Value| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("workspace.json");
            std::fs::write(&path, document.to_string()).unwrap();
            let (wake, events) = mpsc::channel();
            let mut state = State::default();
            state.startup.wake = Some(Arc::new(|| {}));
            state.startup.store = Some(Store::open(path, move || {
                let _ = wake.send(());
            }));
            events.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(state.poll_startup());
            assert_eq!(state.startup.error, None);
            assert_eq!(state.page, Page::Start);
            assert_eq!(state.play.sessions.len(), 2);
            assert_eq!(state.workspace.reviews.len(), 1);
            state.session_to_continue().unwrap()
        };
        assert_eq!(open(&document), SessionKey::Play(1));

        // Older workspaces only know the page they were closed on.
        document.as_object_mut().unwrap().remove("last_session");
        let review = document["reviews"][0]["key"].as_u64().unwrap();
        document["active_review"] = review.into();
        for page in ["Home", "Configure", "Puzzles", "History", "Settings"] {
            document["page"] = page.into();
            document["pgn"] = "1. e4 *".into();
            assert_eq!(open(&document), SessionKey::Play(1), "{page}");
        }
        document["page"] = "Review".into();
        assert_eq!(open(&document), SessionKey::Review(review));
        document["page"] = "Play".into();
        document["active_play"] = 2.into();
        assert_eq!(open(&document), SessionKey::Play(2));
    }

    #[test]
    fn creating_collapsing_and_deleting_a_folder_captures_its_definition() {
        use crate::session_style::SessionKey;

        let mut state = crate::fixtures::play_scene(1);
        state.take_workspace_changes();
        state.edit_folder(None, Some(SessionKey::Play(1)));
        state.sessions.folder_name.replace_text("Torneio");
        state.save_folder();
        let created = state.take_workspace_changes();
        let presentation = created.globals.unwrap().presentation.unwrap();
        let folder = &presentation.folders[0];
        assert_eq!(folder.name, "Torneio");
        assert_eq!(created.sessions.len(), 1);

        state.toggle_folder(folder.id.clone());
        let collapsed = state.take_workspace_changes();
        assert!(
            collapsed
                .globals
                .unwrap()
                .presentation
                .unwrap()
                .collapsed_folders
                .contains(&folder.id)
        );
        assert!(collapsed.sessions.is_empty());

        state.delete_folder(&folder.id);
        let deleted = state.take_workspace_changes();
        assert!(
            deleted
                .globals
                .unwrap()
                .presentation
                .unwrap()
                .folders
                .is_empty()
        );
        assert_eq!(deleted.sessions.len(), 1);
    }

    #[test]
    fn groups_migrate_from_preferences_then_sqlite_is_authoritative() {
        use crate::{
            preferences,
            session_store::Store,
            session_style::{SessionColor, SessionFolder, SessionKey},
        };
        use std::{
            sync::{Arc, mpsc},
            time::Duration,
        };

        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("workspace.json");
        let settings = dir.path().join("preferences.json");
        let mut original = crate::fixtures::play_scene(1);
        let folder = SessionFolder {
            id: "cup".into(),
            name: "Copa".into(),
            color: SessionColor::Blue,
        };
        original.preferences.sessions.folders.push(folder.clone());
        original.move_session(SessionKey::Play(1), Some(folder.id.clone()));
        preferences::write(&settings, &original.preferences).unwrap();
        let mut document = original.workspace_document();
        document.globals.presentation = None;
        let json = serde_json::to_vec(&document).unwrap();
        std::fs::write(&legacy, &json).unwrap();

        let reopen = || {
            let (wake, events) = mpsc::channel();
            let mut state = State {
                preferences: preferences::read(&settings).unwrap().unwrap(),
                ..State::default()
            };
            state.startup.wake = Some(Arc::new(|| {}));
            state.startup.store = Some(Store::open(legacy.clone(), move || {
                let _ = wake.send(());
            }));
            events.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(state.poll_startup());
            assert!(state.startup.writable);
            state
        };

        let mut migrated = reopen();
        assert_eq!(migrated.session_folder(SessionKey::Play(1)), Some(&folder));
        migrated.flush_workspace();
        drop(migrated);
        assert_eq!(std::fs::read(&legacy).unwrap(), json);

        let mut conflicting = original.preferences.clone();
        conflicting.sessions.folders[0].name = "Preferência antiga".into();
        preferences::write(&settings, &conflicting).unwrap();
        let mut restored = reopen();
        assert_eq!(restored.session_folder(SessionKey::Play(1)), Some(&folder));
        restored.toggle_folder(folder.id.clone());
        restored.flush_workspace();
        drop(restored);
        let mut collapsed = reopen();
        assert!(
            collapsed
                .preferences
                .sessions
                .collapsed_folders
                .contains(&folder.id)
        );
        collapsed.delete_folder(&folder.id);
        collapsed.flush_workspace();
        drop(collapsed);

        let removed = reopen();
        assert!(removed.preferences.sessions.folders.is_empty());
        assert!(removed.play.sessions[0].folder_id.is_none());
    }

    #[test]
    fn captures_only_touched_sessions_and_metadata_records() {
        use crate::{
            session_store::SavedSession,
            session_style::{DragItem, InsertSide, SessionDropTarget, SessionKey},
        };
        let mut state = crate::fixtures::workspace_scene();
        state.start_play();
        state.start_play();
        let review = state.workspace.reviews[1].key;
        let active = state.play.active.expect("active game");
        assert_eq!(
            state
                .capture_checkpoint(state.workspace_stamp())
                .sessions
                .len(),
            4
        );
        assert!(!state.workspace_is_dirty(state.workspace_stamp()));

        // An engine reply belongs to the waiting game even on another page.
        human_move(&mut state, 0, "e2e4");
        state.play.sessions[0].request = Some(9);
        state.capture_checkpoint(state.workspace_stamp());
        state.receive_play_move(9, Ok("e7e5".into()));
        let delta = state.capture_checkpoint(state.workspace_stamp());
        assert!(matches!(
            delta.sessions.as_slice(),
            [(SessionKey::Play(1), Some(SavedSession::Play(_)))]
        ));
        assert!(delta.globals.is_none() && delta.order.is_none() && delta.pgn.is_none());

        state.open_settings();
        let delta = state.capture_checkpoint(state.workspace_stamp());
        assert!(delta.globals.is_some() && delta.sessions.is_empty());
        state.import.pgn.replace_text("1. d4 *");
        let delta = state.capture_checkpoint(state.workspace_stamp());
        assert_eq!(delta.pgn.as_deref(), Some("1. d4 *"));
        assert!(delta.globals.is_none() && delta.sessions.is_empty());

        state.apply_session_drop(
            DragItem::Session(SessionKey::Play(active)),
            SessionDropTarget::Reorder(DragItem::Session(SessionKey::Play(1)), InsertSide::Before),
        );
        let delta = state.capture_checkpoint(state.workspace_stamp());
        assert!(delta.order.is_some() && delta.sessions.is_empty());

        crate::fixtures::file_session(&mut state, review, crate::session_style::SessionColor::Blue);
        state.close_review(state.workspace.reviews[0].key);
        let delta = state.capture_checkpoint(state.workspace_stamp());
        assert!(matches!(delta.sessions.as_slice(), [
            (SessionKey::Review(changed), Some(SavedSession::Review(_))),
            (SessionKey::Review(1), None)
        ] if *changed == review));
        assert!(delta.order.is_some());
        assert!(!state.workspace_is_dirty(state.workspace_stamp()));
    }

    #[test]
    fn view_only_intents_do_not_capture_sessions() {
        use crate::{session_store::SavedSession, session_style::SessionKey, state::Page};

        let mut state = crate::fixtures::play_scene(1);
        state.navigate(Page::Home);
        state.take_workspace_changes();
        // Entering Play clears the match selection, which is never saved.
        state.navigate(Page::Play);
        state.click_square(62);
        assert_eq!(state.selected_square(), Some(62));
        state.set_compact_panel(true);
        state.clear_square_selection();
        let delta = state.take_workspace_changes();
        assert!(
            delta.sessions.is_empty(),
            "match view changes were captured"
        );
        state.flip_board();
        let delta = state.take_workspace_changes();
        assert!(matches!(
            delta.sessions.as_slice(),
            [(SessionKey::Play(1), Some(SavedSession::Play(_)))]
        ));

        let mut state = crate::fixtures::workspace_scene();
        state.take_workspace_changes();
        let tab = state.review_tab();
        state.set_review_tab(tab);
        state.select_candidate(state.selected_candidate());
        state.set_profile(state.profile());
        state.set_depth(state.depth());
        state.set_manual_time(state.manual_time());
        state.cancel_promotion();
        assert!(state.take_workspace_changes().sessions.is_empty());
        state.set_depth(state.depth() + 1);
        state.set_review_tab(crate::state::ReviewTab::Summary);
        let delta = state.take_workspace_changes();
        let [(_, Some(SavedSession::Review(review)))] = delta.sessions.as_slice() else {
            panic!("the active review should be captured once");
        };
        assert_eq!(review.view.tab, crate::state::ReviewTab::Summary);
        assert_eq!(review.view.depth, state.depth());
    }

    #[test]
    fn unsaved_engine_and_live_state_does_not_capture_sessions() {
        use crate::{session_store::SavedSession, session_style::SessionKey};

        let mut state = crate::fixtures::play_scene(1);
        state.take_workspace_changes();
        let request = 41;
        state.play.sessions[0].request = Some(request);
        state.play.sessions[0].error = Some("falhou".into());
        state.play.sessions[0].game.aid_error = Some("auxílio falhou".into());
        state.take_workspace_changes();
        state.retry_play();
        state.retry_play_aids();
        assert!(state.play.sessions[0].game.aid_error.is_none());
        state.stop_play_search();
        assert!(state.play.sessions[0].request.is_none());
        assert!(state.take_workspace_changes().sessions.is_empty());
        state.play.sessions[0].request = Some(request);
        state.take_workspace_changes();
        state.receive_play_move(request, Err("motor indisponível".into()));
        assert!(state.play.sessions[0].error.is_some());
        assert!(state.take_workspace_changes().sessions.is_empty());
        human_move(&mut state, 0, "g1f3");
        state.play.sessions[0].request = Some(request + 1);
        state.take_workspace_changes();
        state.receive_play_move(request + 1, Ok("b8d7".into()));
        assert!(matches!(
            state.take_workspace_changes().sessions.as_slice(),
            [(SessionKey::Play(1), Some(SavedSession::Play(_)))]
        ));

        let mut state = crate::fixtures::workspace_scene();
        state.navigate(crate::state::Page::Review);
        state.data_mut().session.open("live".into());
        state.take_workspace_changes();
        state.preferences.lines += 1;
        state.sync_live();
        state.stop_live_with_error("motor indisponível".into());
        assert!(state.live_error().is_some());
        // Pausing playback on the mainline changes nothing that is saved.
        state.toggle_playback();
        state.toggle_playback();
        assert!(state.take_workspace_changes().sessions.is_empty());
        // Playback that resets a saved field still captures the review.
        state.select_candidate(1);
        state.take_workspace_changes();
        state.toggle_playback();
        let delta = state.take_workspace_changes();
        let [(_, Some(SavedSession::Review(review)))] = delta.sessions.as_slice() else {
            panic!("the reset candidate must reach the checkpoint");
        };
        assert_eq!(review.view.selected_candidate, 0);
    }

    #[test]
    fn settings_without_an_active_review_change_only_the_defaults() {
        let mut state = crate::fixtures::workspace_scene();
        state.navigate(crate::state::Page::Home);
        assert!(state.workspace.active.is_none());
        state.take_workspace_changes();
        state.set_depth(31);
        state.set_profile(crate::state::Profile::Deep);
        state.set_manual_time(true);
        let delta = state.take_workspace_changes();
        assert!(delta.sessions.is_empty());
        let globals = delta.globals.expect("configure defaults are globals");
        assert_eq!(
            (globals.depth, globals.profile, globals.manual_time),
            (31, crate::state::Profile::Deep, true)
        );
    }

    #[test]
    fn edits_inside_the_checkpoint_window_survive_only_a_flush() {
        use crate::session_store::Store;
        use std::{
            sync::{Arc, mpsc},
            time::Duration,
        };

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let open = || {
            let (wake, events) = mpsc::channel();
            let mut state = State::default();
            state.startup.wake = Some(Arc::new(|| {}));
            state.startup.store = Some(Store::open(path.clone(), move || {
                let _ = wake.send(());
            }));
            events.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(state.poll_startup());
            (state, events)
        };

        let (mut state, events) = open();
        state.import.pgn.replace_text("1. d4 *");
        state.checkpoint_workspace(10.0, |_| panic!("deadline already passed"));
        events.recv_timeout(Duration::from_secs(5)).unwrap();
        state.poll_startup();
        // An abrupt exit inside the next one-second window loses this edit:
        // it only lives in the UI until the next checkpoint or a flush.
        state.import.pgn.replace_text("1. c4 *");
        drop(state);
        let (mut state, _events) = open();
        assert_eq!(state.import.pgn.text, "1. d4 *");

        state.import.pgn.replace_text("1. c4 *");
        state.flush_workspace();
        drop(state);
        let (state, _events) = open();
        assert_eq!(state.import.pgn.text, "1. c4 *");
    }

    #[test]
    #[ignore = "medição de gravações causadas por interações de visualização"]
    fn view_interaction_write_bench() {
        use crate::state::Page;
        for count in [10, 50] {
            let mut state = State::fixture();
            let template = state.workspace.reviews[0].clone();
            for _ in 1..count / 2 {
                state.workspace.draft = template.data.clone();
                state.register_review(template.config.clone());
            }
            for _ in 1..count / 2 {
                state.start_play();
                state.click_square(52);
                state.click_square(36);
            }
            // The visible match waits for the human, so square input is live.
            state.start_play();
            state.take_workspace_changes();
            let (mut captured, mut bytes) = (0, 0);
            for step in 0..100 {
                if step % 10 == 0 {
                    state.navigate(Page::Home);
                    state.navigate(Page::Play);
                }
                state.click_square(if step % 2 == 0 { 62 } else { 57 });
                assert!(state.selected_square().is_some());
                for (_, session) in state.take_workspace_changes().sessions {
                    use crate::session_store::SavedSession;
                    captured += 1;
                    bytes += match session {
                        Some(SavedSession::Review(review)) => serde_json::to_vec(&review),
                        Some(SavedSession::Play(play)) => serde_json::to_vec(&play),
                        None => Ok(Vec::new()),
                    }
                    .unwrap()
                    .len();
                }
            }
            println!(
                "{count} sessões | 100 checkpoints com seleção de casas e retorno a Play | {captured} sessões capturadas | {bytes} bytes de JSON"
            );
        }
    }

    #[test]
    #[ignore = "benchmark comparativo de persistência do workspace"]
    fn checkpoint_poll_bench() {
        use crate::session_store::{SavedSession, benchmark_writer};
        use std::{
            fs,
            hash::{Hash, Hasher},
            hint::black_box,
            io::Write,
            time::Instant,
        };

        const POLLS: u32 = 200_000;
        const CAPTURES: u32 = 200;
        const COMMITS: u32 = 30;

        for count in [10, 50, 100] {
            let mut state = State::fixture();
            let template = state.workspace.reviews[0].clone();
            for _ in 1..count / 2 {
                state.workspace.draft = template.data.clone();
                state.register_review(template.config.clone());
            }
            for _ in 0..count / 2 {
                state.start_play();
                state.click_square(52);
                state.click_square(36);
            }
            state.capture_checkpoint(state.workspace_stamp());
            let dir = match std::env::var_os("ENGINE_ROOM_BENCH_DIR") {
                Some(dir) => tempfile::tempdir_in(dir).unwrap(),
                None => tempfile::tempdir().unwrap(),
            };
            let legacy = dir.path().join("workspace.json");
            let temporary = legacy.with_extension("tmp");
            let mut write = benchmark_writer(
                dir.path().join("workspace.sqlite3"),
                state.workspace_document(),
            );

            let mut hash = std::collections::hash_map::DefaultHasher::new();
            state.import.pgn.text.hash(&mut hash);
            let pgn_hash = hash.finish();
            let start = Instant::now();
            for _ in 0..POLLS {
                black_box(black_box(&state).legacy_workspace_signature(pgn_hash));
            }
            let poll_before = start.elapsed() / POLLS;
            let start = Instant::now();
            for _ in 0..POLLS {
                let state = black_box(&state);
                black_box(state.workspace_is_dirty(state.workspace_stamp()));
            }
            let poll_after = start.elapsed() / POLLS;

            let start = Instant::now();
            for _ in 0..CAPTURES {
                black_box(black_box(&state).workspace_document());
            }
            let capture_before = start.elapsed() / CAPTURES;
            let start = Instant::now();
            for i in 0..CAPTURES {
                state.workspace.reviews[0].data.ply = i as usize % 2;
                let stamp = state.workspace_stamp();
                black_box(state.capture_checkpoint(stamp));
            }
            let capture_after = start.elapsed() / CAPTURES;

            let mut before_bytes = 0;
            let mut after_bytes = 0;
            let mut before_time = std::time::Duration::ZERO;
            let mut after_time = std::time::Duration::ZERO;
            for i in 0..COMMITS {
                state.workspace.reviews[0].data.ply = i as usize % 2;
                let mut doc = state.workspace_document();
                doc.globals.presentation = None;
                let delta = state.capture_checkpoint(state.workspace_stamp());
                let Some(SavedSession::Review(review)) = &delta.sessions[0].1 else {
                    panic!("one changed review");
                };
                after_bytes = serde_json::to_vec(review).unwrap().len();
                let start = Instant::now();
                let bytes = serde_json::to_vec(&doc).unwrap();
                let mut file = fs::File::create(&temporary).unwrap();
                file.write_all(&bytes).unwrap();
                file.sync_all().unwrap();
                fs::rename(&temporary, &legacy).unwrap();
                before_time += start.elapsed();
                before_bytes = bytes.len();
                let start = Instant::now();
                write(&delta);
                after_time += start.elapsed();
            }
            println!(
                "{count} sessões | poll {poll_before:?} -> {poll_after:?} | captura {capture_before:?} -> {capture_after:?} | commit {:?} -> {:?} | JSON {before_bytes} -> {after_bytes} bytes",
                before_time / COMMITS,
                after_time / COMMITS,
            );
        }
    }
}
