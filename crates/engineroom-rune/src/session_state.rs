//! Persistent workspace capture and deferred restoration on the UI boundary.
use super::{Page, State};
use crate::session_store::{Document, Event, Restored, SavedPlay, Store};
use std::sync::mpsc;

impl State {
    pub fn setup_startup(&mut self, wake: rune::Waker) {
        self.startup.wake = Some(wake.clone());
        self.start_backend();
        match crate::desktop_paths::data_dir() {
            Ok(dir) => {
                let (store, initial) = Store::open(dir.join("workspace.json"), move || (wake)());
                self.startup.store = Some(store);
                // The initial read is synchronous: setup runs before the first
                // frame, so the window opens already showing the restored
                // workspace instead of a loading state.
                match initial {
                    Ok(Some(restored)) => self.restore_workspace(*restored),
                    Ok(None) => {}
                    Err(e) => self.startup.error = Some(e),
                }
                self.startup.loaded = true;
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
    pub(crate) fn workspace_document(&self) -> Document {
        Document {
            version: 1,
            reviews: self
                .workspace
                .reviews
                .iter()
                .map(|v| v.persisted())
                .collect(),
            plays: self.play.sessions.iter().map(SavedPlay::capture).collect(),
            active_review: self.workspace.active,
            active_play: self.play.active,
            page: self.page,
            previous_page: self.previous_page,
            section: self.section,
            session_order: self.sessions.order.clone(),
            pgn: self.import.pgn.text.clone(),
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
        }
    }
    pub(crate) fn restore_workspace(&mut self, restored: Restored) {
        let Restored {
            document: d,
            reviews,
            plays,
            draft,
        } = restored;
        self.workspace.reviews = reviews;
        self.play.sessions = plays;
        self.sessions.order = d.session_order.clone();
        self.normalize_session_order();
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
        if let Some(key) = d.active_play {
            self.activate_play(key);
        }
        if let Some(key) = d.active_review {
            self.activate_review(key);
        }
        self.import.pgn.replace_text(d.pgn);
        self.history
            .filter
            .replace_text(d.draft_fields.history_filter);
        self.import
            .chess
            .username
            .replace_text(d.draft_fields.chess_username);
        self.import
            .chess
            .filter
            .replace_text(d.draft_fields.chess_filter);
        self.import.chess.speed = d.draft_fields.chess_speed.min(4);
        self.play.rating = d
            .play_rating
            .clamp(crate::play::MIN_ELO, crate::play::MAX_ELO);
        self.play.side = d.play_side;
        self.import.source = d.import_source;
        self.workspace.default_profile = d.profile;
        self.workspace.default_depth = d.depth.clamp(1, 128);
        self.workspace.default_manual_time = d.manual_time;
        self.sidebar.set_open(d.sidebar.0);
        self.sidebar.set_width(d.sidebar.1);
        self.review_sidebar.set_open(d.inspector.0);
        self.review_sidebar.set_width(d.inspector.1);
        self.section = d.section;
        self.previous_page = d.previous_page;
        if let Some(game) = draft {
            let flipped = self.workspace.draft.flipped;
            self.workspace.draft = crate::state::ReviewData {
                game,
                flipped,
                ..crate::state::ReviewData::default()
            };
        }
        if self.previous_page == Page::Review && self.workspace.active.is_none() {
            self.previous_page = Page::Home;
        }
        self.page = match d.page {
            Page::Review if self.workspace.active.is_none() => Page::Home,
            page => page,
        };
        if self.page != Page::Review && self.page != Page::Play {
            // The draft was just replaced above (or is empty); review
            // selections stay in their entries for when Review reopens.
            self.workspace.draft.promotion_pending = None;
            self.workspace.draft.selected_square = None;
        }
    }
    pub fn poll_startup(&mut self, now: f64, tx: &mut rune::Tx) -> bool {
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
                Event::Saved(Err(e)) => self.startup.error = Some(e),
                Event::Saved(Ok(())) => {}
            }
            changed = true;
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
            if self.page == Page::History {
                self.refresh_history();
            }
            if self.page == Page::Settings && self.section == super::SettingsSection::Storage {
                self.refresh_storage();
            }
            changed = true;
        }
        if self.startup.loaded && self.bridge.is_some() {
            self.resume_restored_reviews();
            if !self.startup.ready_reported {
                self.startup.ready_reported = true;
                if std::env::var_os("ENGINE_ROOM_STARTUP_METRICS").is_some() {
                    println!("ENGINE_ROOM_READY");
                }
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
        if self.startup.loaded {
            let signature = self.workspace_signature();
            match self.startup.last_signature {
                None => self.startup.last_signature = Some(signature),
                Some(saved) if saved != signature => {
                    let elapsed = now - self.startup.last_checkpoint;
                    if elapsed >= 1.0 {
                        self.startup.last_checkpoint = now;
                        self.startup.last_signature = Some(signature);
                        let doc = self.workspace_document();
                        if let Some(store) = &self.startup.store {
                            store.save(doc);
                        }
                    } else {
                        tx.wake_after(std::time::Duration::from_secs_f64(
                            (1.0 - elapsed).clamp(0.01, 1.0),
                        ));
                    }
                }
                _ => {}
            }
        }
        changed
    }
    pub(crate) fn workspace_signature(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for value in [
            self.page as u8,
            self.previous_page as u8,
            self.section as u8,
            self.import.source as u8,
            self.profile() as u8,
            self.data().review_tab as u8,
        ] {
            value.hash(&mut hash);
        }
        self.import.pgn.signature_hash().hash(&mut hash);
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
            self.data().real_result.is_some(),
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
                entry.flipped,
                entry.promotion,
                &entry.folder_id,
            )
                .hash(&mut hash);
        }
        hash.finish()
    }
    pub fn flush_workspace(&mut self) {
        if !self.startup.enabled() {
            return;
        }
        // A close before hydration must preserve the existing file rather than
        // replace it with the initial empty screen.
        if !self.startup.loaded {
            return;
        }
        self.poll_bridge();
        let doc = self.workspace_document();
        if let Some(store) = &self.startup.store
            && let Err(error) = store.flush(doc)
        {
            eprintln!("workspace save: {error}");
        }
    }
}

#[cfg(test)]
mod revision_tests {
    use super::State;

    #[test]
    fn signature_observes_same_length_edits_and_divergent_variations() {
        let mut state = State::default();
        state.import.pgn.replace_text("1. e4 *");
        let first = state.workspace_signature();
        assert_eq!(first, state.workspace_signature());
        state.import.pgn.replace_text("1. d4 *");
        assert_ne!(first, state.workspace_signature());

        let root = state.variations_mut().root(0, shakmaty::Chess::default());
        let original = state.variations().clone();
        let before = state.workspace_signature();
        for text in ["e2e4", "d2d4"] {
            let m = text
                .parse::<shakmaty::uci::UciMove>()
                .unwrap()
                .to_move(&shakmaty::Chess::default())
                .unwrap();
            state.variations_mut().append(root, m);
            let after = state.workspace_signature();
            assert_ne!(before, after);
            *state.variations_mut() = original.clone();
            assert_eq!(before, state.workspace_signature());
        }
    }

    #[test]
    fn signature_ignores_draft_revision_bumps_without_text_change() {
        let mut state = State::default();
        state.import.pgn.replace_text("1. e4 *");
        let first = state.workspace_signature();
        // Replacing with identical text bumps the revision (selection-only
        // edits bump it too) but must not change the signature.
        state.import.pgn.replace_text("1. e4 *");
        assert_eq!(first, state.workspace_signature());
        let _ = std::ops::DerefMut::deref_mut(&mut state.import.pgn);
        assert_eq!(first, state.workspace_signature());
    }

    #[test]
    fn signature_observes_cursor_and_class_changes() {
        let mut state = State::default();
        let root = state.variations_mut().root(0, shakmaty::Chess::default());
        for token in ["e2e4", "e7e5"] {
            let m = token
                .parse::<shakmaty::uci::UciMove>()
                .unwrap()
                .to_move(&state.variations().current(root).position)
                .unwrap();
            state.variations_mut().append(root, m);
        }
        let before = state.workspace_signature();
        state.variations_mut()[root].cursor = 0;
        assert_ne!(before, state.workspace_signature());
        state.variations_mut()[root].cursor = 2;
        let cursor_back = state.workspace_signature();
        state.variations_mut().set_class(
            root,
            1,
            Some(engineroom_backend::review::types::Classification::Bom),
        );
        assert_ne!(cursor_back, state.workspace_signature());
    }

    #[test]
    fn signature_observes_session_order_and_folder_changes() {
        let mut state = crate::fixtures::workspace_scene();
        assert!(
            state.workspace.reviews.len() >= 2,
            "scene needs two reviews"
        );
        let before = state.workspace_signature();
        state.sessions.order.reverse();
        assert_ne!(before, state.workspace_signature());
        state.sessions.order.reverse();
        assert_eq!(before, state.workspace_signature());

        let active = state.workspace.active;
        let inactive = state
            .workspace
            .reviews
            .iter()
            .position(|entry| Some(entry.key) != active)
            .expect("an inactive review");
        state.workspace.reviews[inactive].folder_id = Some("folder-1".into());
        assert_ne!(before, state.workspace_signature());
        state.workspace.reviews[inactive].folder_id = None;
        assert_eq!(before, state.workspace_signature());
    }

    #[test]
    #[ignore = "opt-in workspace checkpoint benchmark"]
    fn checkpoint_poll_bench() {
        use std::{hint::black_box, time::Instant};
        let mut state = State::default();
        for size in [0, 1_000_000] {
            state.import.pgn.replace_text(" ".repeat(size));
            let start = Instant::now();
            for _ in 0..20_000 {
                black_box(black_box(&state).workspace_signature());
            }
            println!(
                "{size} draft bytes, {:?} per poll",
                start.elapsed() / 20_000
            );
        }
    }
}
