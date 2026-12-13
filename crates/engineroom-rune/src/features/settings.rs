//! Settings: preference persistence and local storage maintenance.
use crate::state::Preferences;

/// Snapshot bookkeeping for the preference writer thread.
#[derive(Default)]
pub struct PreferenceSync {
    pub(crate) store: Option<crate::preferences::Store>,
    pub(crate) saved: Option<Preferences>,
    pub(crate) queued: Option<Preferences>,
    pub error: Option<String>,
}

impl PreferenceSync {
    /// Applies writer acknowledgements and queues `current` when it differs
    /// from what is saved or already queued. Returns whether to repaint.
    pub(crate) fn poll(&mut self, current: &Preferences) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let mut changed = false;
        for event in store.drain() {
            match event {
                // The ACK carries the exact snapshot that reached disk. Advance
                // the checkpoint only here; enqueueing is not a save.
                Ok(saved) => {
                    if self.queued.as_ref() == Some(&saved) {
                        self.queued = None;
                    }
                    if &saved == current {
                        self.error = None;
                    }
                    self.saved = Some(saved);
                    changed = true;
                }
                // Recoverable: the worker keeps retrying the same snapshot with
                // backoff. Do not re-enqueue from the UI thread or we would spin.
                Err(error) => {
                    self.error = Some(error);
                    changed = true;
                }
            }
        }
        if self.queued.as_ref().or(self.saved.as_ref()) != Some(current) {
            store.save(current.clone());
            self.queued = Some(current.clone());
        }
        changed
    }
}

/// Cache/history statistics and the destructive maintenance actions.
#[derive(Default)]
pub struct StorageState {
    pub stats: Option<engineroom_backend::db::stats::StorageStats>,
    pub loading: bool,
    pub error: Option<String>,
    pub message: Option<String>,
    pub confirm_clear_history: bool,
}

impl StorageState {
    pub(crate) fn submitted(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.loading = true;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn request_clear_history(&mut self) {
        if !self.loading {
            self.confirm_clear_history = true;
            self.message = None;
        }
    }

    pub(crate) fn apply_stats(
        &mut self,
        result: Result<engineroom_backend::db::stats::StorageStats, String>,
    ) {
        self.loading = false;
        match result {
            Ok(stats) => self.stats = Some(stats),
            Err(error) => self.error = Some(error),
        }
    }

    /// Returns whether the clear succeeded (stats must then be refreshed).
    pub(crate) fn apply_cleared(&mut self, result: Result<(), String>, history: bool) -> bool {
        self.loading = false;
        match result {
            Ok(()) => {
                self.message = Some(
                    if history {
                        "Histórico apagado."
                    } else {
                        "Cache limpo."
                    }
                    .into(),
                );
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_clear_confirmation_and_outcomes() {
        let mut storage = StorageState {
            loading: true,
            ..StorageState::default()
        };
        storage.request_clear_history();
        assert!(
            !storage.confirm_clear_history,
            "busy storage cannot confirm"
        );
        storage.loading = false;
        storage.message = Some("old".into());
        storage.request_clear_history();
        assert!(storage.confirm_clear_history);
        assert!(storage.message.is_none());
        storage.submitted(Ok(()));
        assert!(storage.loading);
        assert!(storage.apply_cleared(Ok(()), true));
        assert_eq!(storage.message.as_deref(), Some("Histórico apagado."));
        assert!(!storage.apply_cleared(Err("disk".into()), false));
        assert_eq!(storage.error.as_deref(), Some("disk"));
    }

    #[test]
    fn preference_sync_without_a_store_is_inert() {
        let mut sync = PreferenceSync::default();
        assert!(!sync.poll(&Preferences::default()));
        assert!(sync.queued.is_none());
    }
}
