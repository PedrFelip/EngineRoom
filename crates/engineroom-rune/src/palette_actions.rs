//! Quick search intents: what it lists for the current screen, and running it.
use super::{Appearance, Page, SettingsSection, State};
use crate::{
    bridge::{GameList, ListScope, Query},
    features::palette::{PaletteAction as Action, PaletteEntry, PaletteGroup},
};
use engineroom_backend::{db::games::GameFilter, db::games::GameSummary, text_search::TextSearch};

impl State {
    /// Whether nothing on screen would lose its place to the search.
    pub(crate) fn can_open_palette(&self) -> bool {
        (!self.startup.enabled() || self.startup.loaded)
            && !self.review.dialog_open()
            && self.sessions.folder_editor.is_none()
            && self.sessions.drag.is_none()
            && self.sessions.menu.is_none()
            && self.sessions.folder_menu.is_none()
            && self.sessions.list_menu.is_none()
            && self.history.menu.is_none()
            && !self.history.delete_pending
            && self.promotion_pending().is_none()
            && !self.resign_pending()
            && self.puzzles.round.promotion.is_none()
            && !(self.training_active() && self.training.intro_running())
    }

    pub(crate) fn open_palette(&mut self) {
        if self.palette.open || !self.can_open_palette() {
            return;
        }
        self.review.select_open = false;
        self.palette.show();
        self.refresh_recent();
    }

    /// Searches every saved review for the new text.
    pub(crate) fn palette_edited(&mut self) {
        let Some(request_id) = self.palette.edited() else {
            return;
        };
        let Some(bridge) = &self.bridge else {
            self.palette.loading = false;
            return;
        };
        let result = bridge.query(Query::ListGames(GameList {
            scope: ListScope::Search,
            request_id,
            cursor: None,
            filter: GameFilter {
                text: self.palette.text().to_owned(),
                ..GameFilter::default()
            },
        }));
        if let Err(error) = result {
            self.palette.apply(request_id, Err(error.to_string()));
        }
    }

    /// Everything the search offers now, in the order it is listed.
    pub(crate) fn palette_entries(&self) -> Vec<PaletteEntry> {
        let text = self.palette.text();
        let mut search = TextSearch::new(text);
        let names = self.session_names();
        let mut entries: Vec<_> = self
            .session_groups()
            .iter()
            .flat_map(|group| group.entries.iter())
            .map(|&key| PaletteEntry {
                group: PaletteGroup::Sessions,
                action: Action::Session(key),
                title: names.get(&key).cloned().unwrap_or_default(),
                detail: self
                    .session_state(key)
                    .map(|state| state.title().to_owned())
                    .unwrap_or_default(),
                words: "",
            })
            .filter(|entry| {
                let Action::Session(key) = entry.action else {
                    return false;
                };
                search.is_empty()
                    || search.matches(&[
                        &entry.title,
                        &entry.detail,
                        &self.session_title(key).unwrap_or_default(),
                        self.session_folder(key)
                            .map_or("", |folder| folder.name.as_str()),
                    ])
            })
            .collect();
        let saved = |game: &GameSummary| PaletteEntry {
            group: PaletteGroup::Reviews,
            action: Action::Review(game.id),
            title: format!("{} × {}", game.white, game.black),
            detail: {
                let date = crate::components::history::display_date(&game.created_at);
                let day = date.split(' ').next().unwrap_or_default();
                format!("{} · {day}", game.result)
            },
            words: "",
        };
        if text.is_empty() {
            entries.extend(self.history.recent.iter().map(saved));
            if entries.is_empty() {
                entries = self.palette_commands();
            }
            return entries;
        }
        // The database already matched these; late ones answer an older text.
        entries.extend(self.palette.results.iter().map(saved));
        entries.extend(
            self.palette_commands()
                .into_iter()
                .filter(|entry| entry.matches(&mut search)),
        );
        if engineroom_backend::imports::username(text).is_ok() {
            entries.push(PaletteEntry {
                group: PaletteGroup::Actions,
                action: Action::SearchChess(text.to_owned()),
                title: format!("Buscar partidas de {text} no Chess.com"),
                detail: "Exige internet".into(),
                words: "",
            });
        }
        entries
    }

    /// The commands available on the current screen.
    fn palette_commands(&self) -> Vec<PaletteEntry> {
        let mut commands = Vec::new();
        let mut add = |action: Action, title: &str, detail: &str, words: &'static str| {
            commands.push(PaletteEntry {
                group: PaletteGroup::Actions,
                action,
                title: title.into(),
                detail: detail.into(),
                words,
            });
        };
        let review = self.page == Page::Review;
        let playing = self.page == Page::Play && self.play.game().is_some();
        let free = !self.training_active() && !self.preview_open();
        if (review || playing) && free {
            add(Action::Flip, "Virar tabuleiro", "F", "girar inverter");
            if review && self.has_critical() {
                add(Action::NextMistake, "Próximo erro", "Shift →", "lance");
            }
            if review && self.can_export_pgn() {
                add(Action::Export, "Exportar PGN", "", "salvar arquivo");
            }
            add(
                Action::SidePanel,
                if self.review_sidebar.is_open() {
                    "Ocultar painel de lances"
                } else {
                    "Mostrar painel de lances"
                },
                "Ctrl Alt B",
                "lances análise foco painel lateral abas resumo",
            );
        }
        add(Action::NewGame, "Nova partida", "", "jogar stockfish");
        if self.file_picker_available() && !self.import.file.busy() {
            add(
                Action::OpenFile,
                "Abrir arquivo PGN",
                "",
                "importar revisar",
            );
        }
        add(Action::Train, "Treinar puzzles", "", "exercício tática");
        let daily = self.puzzles.overview.as_ref();
        if daily.is_some_and(|overview| overview.daily.is_some()) {
            add(Action::DailyPuzzle, "Puzzle diário", "", "hoje");
        }
        for (page, title) in [
            (Page::Start, "Ir para Início"),
            (Page::Home, "Ir para Revisar"),
            (Page::Puzzles, "Ir para Puzzles"),
            (Page::History, "Ir para Histórico"),
        ] {
            if page != self.page {
                add(Action::Go(page), title, "", "abrir tela");
            }
        }
        add(Action::NewFolder, "Nova pasta", "", "sessões organizar");
        add(
            Action::Sidebar,
            if self.sidebar.is_open() {
                "Recolher barra lateral"
            } else {
                "Abrir barra lateral"
            },
            "Ctrl B",
            "menu navegação",
        );
        let (appearance, title) = match self.preferences.appearance {
            Appearance::Light => (Appearance::Dark, "Usar tema escuro"),
            _ => (Appearance::Light, "Usar tema claro"),
        };
        add(Action::Appearance(appearance), title, "", "aparência cores");
        add(
            Action::Sound,
            if self.preferences.sound {
                "Desativar sons"
            } else {
                "Ativar sons"
            },
            "",
            "áudio volume",
        );
        add(
            Action::Motion,
            if self.preferences.reduced_motion {
                "Ativar animações"
            } else {
                "Reduzir animações"
            },
            "",
            "movimento",
        );
        for (section, title, words) in [
            (
                SettingsSection::Preferences,
                "Configurações: Preferências",
                "tema som animações",
            ),
            (
                SettingsSection::Analysis,
                "Configurações: Análise",
                "motor linhas stockfish",
            ),
            (
                SettingsSection::Shortcuts,
                "Configurações: Atalhos",
                "teclado teclas ajuda",
            ),
            (
                SettingsSection::Storage,
                "Configurações: Dados",
                "armazenamento cache limpar",
            ),
            (
                SettingsSection::About,
                "Configurações: Sobre",
                "versão atualização",
            ),
        ] {
            add(Action::Settings(section), title, "", words);
        }
        commands
    }

    pub(crate) fn run_palette(&mut self, action: Action) {
        self.palette.close();
        match action {
            Action::Session(key) => self.activate_session(key),
            Action::Review(id) => {
                // The list tells how the opening goes, and what went wrong.
                if !matches!(self.page, Page::Start | Page::History) {
                    self.navigate(Page::History);
                }
                self.history_open(id, false);
            }
            Action::Go(page) => self.navigate(page),
            Action::NewGame => self.open_play_setup(),
            Action::OpenFile => {
                if !matches!(self.page, Page::Start | Page::Home) {
                    self.navigate(Page::Home);
                }
                self.pick_pgn_file();
            }
            Action::Train => {
                self.navigate(Page::Puzzles);
                self.puzzles.open_adaptive();
            }
            Action::DailyPuzzle => self.open_daily_puzzle(),
            Action::NewFolder => self.edit_folder(None, None),
            Action::Flip => self.flip_board(),
            Action::Export => self.review.export_open = true,
            Action::NextMistake => self.cycle_critical(),
            Action::SidePanel => self.review_sidebar.toggle(),
            Action::Sidebar => self.toggle_sidebar(),
            Action::Appearance(appearance) => self.set_appearance(appearance),
            Action::Sound => self.preferences.sound = !self.preferences.sound,
            Action::Motion => self.preferences.reduced_motion = !self.preferences.reduced_motion,
            Action::Settings(section) => self.show_settings(section),
            Action::SearchChess(name) => self.search_username(&name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(state: &State) -> Vec<String> {
        state
            .palette_entries()
            .into_iter()
            .map(|entry| entry.title)
            .collect()
    }

    fn typed(state: &mut State, text: &str) -> Vec<PaletteEntry> {
        state.palette.query.replace_text(text);
        state.palette_edited();
        state.palette_entries()
    }

    #[test]
    fn sessions_match_full_names_and_folders_together() {
        let mut s = State::fixture();
        let review = &mut s.workspace.reviews[0];
        review.title = "José Silva × Ana Costa".into();
        let key = crate::session_style::SessionKey::Review(review.key);
        s.edit_folder(None, Some(key));
        s.sessions.folder_name.replace_text("Preparação");
        s.save_folder();
        s.open_palette();
        for text in ["jose", "ana", "preparacao", "ana preparacao"] {
            assert!(
                typed(&mut s, text)
                    .iter()
                    .any(|e| e.action == Action::Session(key)),
                "{text}"
            );
        }
    }

    #[test]
    fn it_opens_with_sessions_and_recent_reviews_or_with_the_commands() {
        let mut state = crate::fixtures::play_scene(2);
        state.history.recent = crate::fixtures::saved_reviews();
        state.open_palette();
        let groups: Vec<_> = state.palette_entries().iter().map(|e| e.group).collect();
        assert_eq!(groups[..3], [PaletteGroup::Sessions; 3]);
        assert_eq!(groups[3..], [PaletteGroup::Reviews; 3]);

        let mut state = State::default();
        state.open_palette();
        assert!(titles(&state).contains(&"Nova partida".to_owned()));
    }

    #[test]
    fn commands_follow_the_screen_and_ignore_accents() {
        let mut state = State::fixture();
        state.navigate(Page::Home);
        state.open_palette();
        assert!(
            !typed(&mut state, "virar")
                .iter()
                .any(|e| e.action == Action::Flip)
        );
        let entries = typed(&mut state, "HISTORICO");
        assert_eq!(entries[0].action, Action::Go(Page::History));
        // One word may be a username, but never the first offer.
        assert_eq!(
            entries.last().unwrap().action,
            Action::SearchChess("HISTORICO".into())
        );
        assert!(typed(&mut state, "duas palavras").is_empty());

        let key = state.workspace.reviews[0].key;
        state.palette.close();
        state.activate_review(key);
        state.open_palette();
        let entries = typed(&mut state, "virar");
        assert_eq!(entries[0].action, Action::Flip);
        let flipped = state.flipped();
        state.run_palette(Action::Flip);
        assert_ne!(state.flipped(), flipped);
        assert!(!state.palette.open);
    }

    #[test]
    fn opening_search_dismisses_the_settings_selector() {
        let mut s = State::fixture();
        s.show_settings(SettingsSection::Analysis);
        s.review.select_open = true;
        s.open_palette();
        assert!(s.palette.open && !s.review.select_open);
        s.palette.close();
        assert_eq!(s.page, Page::Settings);
    }

    #[test]
    fn it_never_opens_over_something_that_owns_the_screen() {
        let mut state = State::fixture();
        state.edit_folder(None, None);
        state.open_palette();
        assert!(!state.palette.open);
        state.sessions.folder_editor = None;
        state.review.export_open = true;
        state.open_palette();
        assert!(!state.palette.open);
        state.review.export_open = false;
        state.puzzles.round.promotion = Some(1);
        state.open_palette();
        assert!(!state.palette.open);
        state.puzzles.round.promotion = None;
        state.open_palette();
        assert!(state.palette.open);
    }
}
