//! Settings intents: preferences, storage maintenance and the engine probe.
//!
//! State transitions live on `features::settings`; these intents add the
//! preference store, bridge requests and page navigation.
use super::{Appearance, Page, State};

impl State {
    pub fn setup_preferences(&mut self, wake: rune::Waker) {
        match crate::desktop_paths::data_dir() {
            Ok(base) => {
                if let Err(error) = crate::preference_migration::migrate_first_launch(&base) {
                    self.preference_sync.error = Some(error);
                }
                let (store, initial) =
                    crate::preferences::Store::open(base.join("preferences.json"), move || {
                        (wake)()
                    });
                match initial {
                    Ok(Some(preferences)) => {
                        self.import
                            .chess
                            .username
                            .replace_text(&preferences.chess_username);
                        self.preferences = preferences.clone();
                        self.preference_sync.saved = Some(preferences);
                    }
                    Ok(None) => {}
                    Err(error) => self.preference_sync.error = Some(error),
                }
                self.preference_sync.store = Some(store);
            }
            Err(error) => {
                self.preference_sync.error =
                    Some(format!("Diretório de preferências indisponível: {error}"));
            }
        }
    }
    pub(super) fn poll_preferences(&mut self) -> bool {
        self.preference_sync.poll(&self.preferences)
    }
    #[cfg(test)]
    pub(crate) fn set_preference_store(&mut self, store: crate::preferences::Store) {
        self.preference_sync.store = Some(store);
    }
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.preferences.appearance = appearance;
    }
    pub fn toggle_live_engine(&mut self) {
        self.preferences.live_engine = !self.preferences.live_engine;
    }
    pub fn open_settings(&mut self) {
        if self.page != Page::Settings {
            self.navigate(Page::Settings);
        }
        if self.section == super::SettingsSection::Storage && !self.storage.loading {
            self.refresh_storage();
        }
    }
    pub(crate) fn show_settings(&mut self, section: super::SettingsSection) {
        self.section = section;
        self.open_settings();
    }
    pub fn refresh_storage(&mut self) {
        if let Some(bridge) = &self.bridge {
            let result = bridge
                .query(crate::bridge::Query::StorageStats)
                .map_err(|error| error.to_string());
            self.storage.submitted(result);
        }
    }
    pub fn request_clear_history(&mut self) {
        self.storage.request_clear_history();
    }
    pub fn cancel_clear_history(&mut self) {
        self.storage.confirm_clear_history = false;
    }
    pub fn clear_storage(&mut self, history: bool) {
        if self.storage.loading {
            return;
        }
        self.storage.confirm_clear_history = false;
        if let Some(bridge) = &self.bridge {
            let result = bridge
                .send(if history {
                    crate::bridge::Command::ClearHistory
                } else {
                    crate::bridge::Command::ClearCache
                })
                .map_err(|error| error.to_string());
            if result.is_ok() {
                self.storage.message = None;
            }
            self.storage.submitted(result);
        }
    }
    pub(super) fn apply_storage_cleared(&mut self, result: Result<(), String>, history: bool) {
        if self.storage.apply_cleared(result, history) {
            if history {
                self.history.cleared();
            }
            self.refresh_storage();
        }
    }
    pub fn start_engine_probe(&mut self) {
        if matches!(self.engine_probe, crate::engine_probe::Status::Running) {
            return;
        }
        if let Some(bridge) = &self.bridge {
            self.engine_probe = match bridge.send(crate::bridge::Command::StartProbe) {
                Ok(()) => crate::engine_probe::Status::Running,
                Err(error) => crate::engine_probe::Status::Error(error.to_string()),
            };
        } else {
            self.engine_probe =
                crate::engine_probe::Status::Error("Serviço de motor indisponível.".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reopening_storage_requests_statistics() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = State::fixture();
        s.bridge = Some(crate::bridge::Bridge::with_data_dir(dir.path().into()));
        s.section = crate::state::SettingsSection::Storage;
        s.open_settings();
        assert!(s.storage.loading);
    }
}
