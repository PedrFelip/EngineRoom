//! The last Chess.com listing, kept so the games are there on the next start
//! without touching the network.
use super::{Cursor, RemoteGame};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

/// Most games kept. A longer listing leaves the saved one as it was.
pub const SAVED_GAMES: usize = 50;

/// One listing as it was on screen.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    pub username: String,
    /// Unix time of the search.
    pub fetched_at: i64,
    pub games: Vec<RemoteGame>,
    /// Where "more games" continues.
    pub cursor: Option<Cursor>,
}

/// Keeps one [`SavedSearch`]. Every method blocks on disk, so the runtime
/// calls it outside the async workers.
pub trait SearchStore: Send + Sync {
    /// The saved listing, or `None` when there is none that can be read.
    fn load(&self) -> Option<SavedSearch>;
    /// # Errors
    /// Returns an error if it was not saved; the previous one is then intact.
    fn save(&self, search: &SavedSearch) -> io::Result<()>;
    /// # Errors
    /// Returns an error if the listing is still there.
    fn forget(&self) -> io::Result<()>;
}

/// The desktop store: one JSON file.
pub(crate) struct SearchFile(pub(crate) PathBuf);

impl SearchStore for SearchFile {
    fn load(&self) -> Option<SavedSearch> {
        let mut saved: SavedSearch = serde_json::from_slice(&std::fs::read(&self.0).ok()?).ok()?;
        super::username(&saved.username).ok()?;
        saved.games.truncate(SAVED_GAMES);
        Some(saved)
    }
    fn save(&self, search: &SavedSearch) -> io::Result<()> {
        let partial = self.0.with_extension("json.partial");
        std::fs::write(&partial, serde_json::to_vec(search)?)?;
        std::fs::rename(partial, &self.0)
    }
    fn forget(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.0) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imports::Player;

    #[test]
    fn a_listing_survives_and_a_broken_file_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let store = SearchFile(dir.path().join("search.json"));
        assert!(store.load().is_none());
        store.forget().unwrap();
        let player = |name: &str| Player {
            username: name.into(),
            rating: Some(1500),
        };
        let game = RemoteGame {
            url: "https://example.invalid/1".into(),
            end_time: 7,
            time_class: Some("blitz".into()),
            white: player("ana"),
            black: player("bia"),
            result: "1-0".into(),
            pgn: "1. e4 *".into(),
        };
        store
            .save(&SavedSearch {
                username: "ana".into(),
                fetched_at: 42,
                games: vec![game; SAVED_GAMES + 1],
                cursor: None,
            })
            .unwrap();
        let saved = store.load().unwrap();
        assert_eq!((saved.username.as_str(), saved.fetched_at), ("ana", 42));
        assert_eq!(saved.games.len(), SAVED_GAMES);
        assert_eq!(saved.games[0].pgn, "1. e4 *");
        std::fs::write(&store.0, "{").unwrap();
        assert!(store.load().is_none());
        store.forget().unwrap();
        assert!(!store.0.exists());
    }
}
