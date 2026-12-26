//! Import intents: PGN files, the file picker and Chess.com search.
//!
//! State transitions live on `features::import`; these intents add the
//! bridge/file-dialog effects and the hand-off to the chosen game.
use super::{ImportSource, Page, State};
use crate::features::{import::ChessComImport, study::StudyInput};

impl State {
    pub fn file_picker_available(&self) -> bool {
        self.import.file.dialog.is_some() || self.startup.enabled()
    }
    /// Runs what the study field holds: analyses the game, looks the username
    /// up or tells why the text is neither. Only this reaches the network.
    pub fn confirm_study(&mut self) {
        match &*self.import.study() {
            StudyInput::Empty => {}
            StudyInput::Game(_) => {
                self.import.source = ImportSource::Paste;
                let resumes_there = self.page == Page::Start;
                self.analyze_draft();
                // The start page now offers this review; its field is free.
                if resumes_there && self.page == Page::Review {
                    self.import.pgn.replace_text("");
                }
            }
            StudyInput::Username(name) => self.search_username(name),
            StudyInput::Invalid(error) => self.import.error = Some(error.clone()),
        }
    }
    /// Lists the Chess.com games of `name` on the review page.
    pub(crate) fn search_username(&mut self, name: &str) {
        if matches!(&*self.import.study(), StudyInput::Username(typed) if typed.eq_ignore_ascii_case(name))
        {
            self.import.pgn.replace_text("");
        }
        if self.page != Page::Home {
            self.navigate(Page::Home);
        }
        self.import.error = None;
        self.import.source = ImportSource::ChessCom;
        let chess = &self.import.chess;
        if chess.listing() && chess.searched_username.eq_ignore_ascii_case(name) {
            self.refresh_chesscom();
        } else {
            self.import.chess.username.replace_text(name);
            self.search_chesscom();
        }
    }
    /// The person edited the field. What it holds now is the game to analyse.
    pub(crate) fn study_edited(&mut self) {
        self.import.error = None;
        if matches!(
            &*self.import.study(),
            StudyInput::Game(_) | StudyInput::Invalid(_)
        ) {
            self.import.chess.unselect();
        }
    }
    /// Empties the field for another game.
    pub(crate) fn clear_study(&mut self) {
        self.import.pgn.replace_text("");
        self.study_edited();
        if self.import.chess.selected.is_none() {
            self.import.chess.select_first();
        }
    }

    // -- Chess.com ---------------------------------------------------------

    pub fn cancel_chesscom(&mut self) {
        let id = self.import.chess.invalidate();
        if let Some(bridge) = &self.bridge {
            let _ = bridge.send(crate::bridge::Command::CancelChessCom { request_id: id });
        }
    }
    /// Drops the username, its games and what was saved of them.
    pub fn forget_chesscom(&mut self) {
        self.cancel_chesscom();
        self.preferences.chess_username.clear();
        let chess = &mut self.import.chess;
        chess.clear_results();
        chess.warning = None;
        chess.skipped = None;
        chess.username.replace_text("");
        chess.searched_username.clear();
        if let Some(bridge) = &self.bridge {
            let _ = bridge.send(crate::bridge::Command::ForgetSearch);
        }
    }
    /// Asks once for the listing of an earlier run. It never uses the network.
    pub(crate) fn sync_saved_search(&mut self) {
        if self.page == Page::Home
            && !self.preferences.chess_username.is_empty()
            && let Some(bridge) = &self.bridge
            && self.import.chess.ask_saved()
        {
            let _ = bridge.query(crate::bridge::Query::SavedSearch);
        }
    }
    pub(crate) fn apply_saved_search(&mut self, saved: engineroom_backend::imports::SavedSearch) {
        let user = &self.preferences.chess_username;
        if self.import.chess.restore(saved, user) {
            self.select_newest();
        }
    }
    /// Selects the first game listed, unless the field already chose one.
    fn select_newest(&mut self) {
        if self.import.chess.selected_key.is_none()
            && matches!(
                &*self.import.study(),
                StudyInput::Empty | StudyInput::Username(_)
            )
        {
            self.import.chess.select_first();
        }
    }
    /// Searches the games of `chess.username` from the newest.
    pub fn search_chesscom(&mut self) {
        self.import.chess.clear_results();
        self.start_chess_search(|chess| chess.search_request(None));
    }
    /// Reads the listed games again, keeping them until the answer.
    pub fn refresh_chesscom(&mut self) {
        let user = self.import.chess.searched_username.clone();
        self.import.chess.username.replace_text(user);
        self.start_chess_search(ChessComImport::refresh);
    }
    pub fn next_chesscom(&mut self) {
        if self.import.chess.loading {
            return;
        }
        // Keep the cursor while the request is pending: a cancel or an error must
        // leave "Mais partidas" available to retry the same page. A successful
        // completion replaces it with the next cursor.
        if let Some(cursor) = self.import.chess.cursor.clone() {
            self.start_chess_search(|chess| chess.search_request(Some(cursor)));
        }
    }
    fn start_chess_search(
        &mut self,
        request: impl FnOnce(&mut ChessComImport) -> engineroom_backend::imports::SearchRequest,
    ) {
        self.cancel_chesscom();
        self.import.chess.error = None;
        let request = request(&mut self.import.chess);
        match self
            .bridge
            .as_ref()
            .ok_or_else(|| "Serviço de importação indisponível.".to_string())
            .and_then(|bridge| {
                bridge
                    .send(crate::bridge::Command::SearchChessCom(request))
                    .map_err(|error| error.to_string())
            }) {
            Ok(()) => self.import.chess.loading = true,
            Err(error) => {
                self.import.chess.invalidate();
                self.import.chess.error = Some(error);
            }
        }
    }
    /// Routes one Chess.com import event; stale request ids are ignored.
    pub(super) fn apply_import_event(&mut self, event: engineroom_backend::imports::Event) -> bool {
        use engineroom_backend::imports::EventBody;
        if event.request_id != self.import.chess.request_id() {
            return false;
        }
        self.import.chess.loading = false;
        match event.body {
            EventBody::Completed { result } => {
                self.preferences.chess_username = self.import.chess.searched_username.clone();
                if self.import.chess.append_page(result) {
                    self.select_newest();
                }
                if let (Some(bridge), Some(saved)) = (&self.bridge, self.import.chess.to_save()) {
                    let _ = bridge.send(crate::bridge::Command::SaveSearch(Box::new(saved)));
                }
            }
            EventBody::Error { error } => {
                // The games on screen, if any, are still the last ones read.
                self.import.chess.invalidate();
                self.import.chess.error = Some(error.to_string());
            }
        }
        true
    }
    pub fn select_chesscom(&mut self, index: usize) {
        if self.avatars.is_none()
            && let Some(wake) = &self.startup.wake
        {
            self.setup_avatars(wake.clone());
        }
        if let Some(game) = self.import.chess.games.get(index) {
            let players = [game.white.username.clone(), game.black.username.clone()];
            let pgn = game.pgn.clone();
            let searched = self.import.chess.searched_username.clone();
            self.import.pgn.replace_text(pgn);
            self.cancel_chesscom();
            self.prepare();
            if self.page == Page::Configure {
                // Verified provenance: this PGN came from a search for
                // `searched`. Only a unique exact match to one PGN player
                // identifies the user; otherwise the suggestion stays.
                let data = self.data_mut();
                let (white, black) = (data.game.white.clone(), data.game.black.clone());
                crate::features::training::infer_chesscom_focus(
                    &mut data.focus,
                    &searched,
                    &white,
                    &black,
                );
                let key = crate::avatar::game_key(&self.import.pgn.text);
                if let Some(avatars) = &mut self.avatars {
                    for (side, name) in players.iter().enumerate() {
                        avatars.request(&key, side, Some(name));
                    }
                }
                self.data_mut().game.avatar_key = Some(key);
            }
        }
    }
    /// Starts the analysis of a searched game, keeping the avatars and the
    /// player side that [`Self::select_chesscom`] resolves.
    pub fn analyze_chesscom(&mut self, index: usize) {
        // The field may hold another game; it stays there.
        let draft = self.import.pgn.text.clone();
        self.select_chesscom(index);
        if self.page == Page::Configure {
            self.start_review();
        }
        self.import.pgn.replace_text(draft);
    }
    /// Chooses a listed game. Pressing it twice in a row analyses it.
    pub fn press_chesscom(&mut self, index: usize) {
        if self.import.chess.press(index, std::time::Instant::now()) {
            self.analyze_chesscom(index);
        }
    }

    // -- Files -------------------------------------------------------------

    pub fn pick_pgn_file(&mut self) {
        if self.import.file.dialog.is_none()
            && let Some(wake) = &self.startup.wake
        {
            let wake = wake.clone();
            match crate::file_dialog::FileDialog::new(move || wake()) {
                Ok(dialog) => self.import.file.dialog = Some(dialog),
                Err(error) => {
                    self.import.error = Some(format!("Seletor de arquivos: {error}"));
                    return;
                }
            }
        }
        let Some(dialog) = &self.import.file.dialog else {
            self.import.error = Some("Seletor de arquivos indisponível.".into());
            return;
        };
        match dialog.request() {
            Ok(()) => {
                self.import.file.pending_picks += 1;
                self.import.file.context = Some(self.import.context(self.page));
                self.import.error = None;
            }
            Err(error) => self.import.error = Some(format!("Seletor de arquivos: {error}")),
        }
    }
    pub fn drop_pgn_files(&mut self, files: &[std::path::PathBuf]) {
        if (self.startup.enabled() && !self.startup.loaded) || self.import.file.busy() {
            return;
        }
        if let [path] = files {
            self.read_pgn_path(path.clone());
        } else {
            self.import.error = Some("Escolha apenas um arquivo PGN.".into());
        }
    }
    fn read_pgn_path(&mut self, path: std::path::PathBuf) {
        if !crate::file_dialog::accepts_pgn_path(&path) {
            self.import.error = Some("Escolha um arquivo com extensão .pgn ou .txt.".into());
            return;
        }
        match self
            .bridge
            .as_ref()
            .ok_or_else(|| "Serviço de importação indisponível.".to_string())
            .and_then(|bridge| {
                bridge
                    .send(crate::bridge::Command::ReadFile(path))
                    .map_err(|error| error.to_string())
            }) {
            Ok(()) => {
                self.import.file.loading = true;
                self.import.file.context = Some(self.import.context(self.page));
                self.import.error = None;
            }
            Err(error) => self.import.error = Some(error),
        }
    }
    /// A finished file read: only the context that requested it may use it.
    pub(super) fn apply_file_read(&mut self, result: Result<String, String>) {
        let current = self.import.context(self.page);
        if !self.import.file.finish_read(&current) {
            return;
        }
        match result {
            Ok(pgn) => {
                self.import.pgn.replace_text(&pgn);
                self.study_edited();
                if let StudyInput::Invalid(error) = &*self.import.study() {
                    self.import.error = Some(error.clone());
                }
            }
            Err(error) => self.import.error = Some(error),
        }
    }
    /// A finished picker dialog; a chosen path starts the read.
    pub(super) fn apply_file_pick(
        &mut self,
        result: Result<Option<std::path::PathBuf>, crate::file_dialog::DialogError>,
    ) {
        self.import.file.finish_pick();
        match result {
            Ok(Some(path))
                if self.import.file.context.as_ref() == Some(&self.import.context(self.page)) =>
            {
                self.read_pgn_path(path);
            }
            Ok(_) => {}
            Err(error) => self.import.error = Some(format!("Seletor de arquivos: {error}")),
        }
    }
}
