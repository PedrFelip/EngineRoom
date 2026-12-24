//! History actor: isolated queue over the injected [`Library`] port, so
//! storage work never delays session intents.
use super::super::{
    BackendError, DataEvent, GameList, Inner, Library, Service,
    queue::{Intent, Merge},
};
use crate::review::types::ReviewError;
use std::{future::Future, sync::Arc};

pub(in crate::runtime) enum HistoryIntent {
    ListGames(GameList),
    Previews(Vec<i64>),
    StorageStats,
    ClearCache,
    ClearHistory,
    LoadGame(i64, bool, u64),
    DeleteGame(i64),
}

impl Intent for HistoryIntent {
    /// Merges only with the newest queued intent, so results keep the
    /// submission order and reads never move ahead of mutations.
    fn merge(&self, newer: &Self) -> Merge {
        match (self, newer) {
            (Self::ListGames(queued), Self::ListGames(newer))
                if queued.scope == newer.scope
                    && queued.cursor.is_none()
                    && newer.cursor.is_none() =>
            {
                Merge::Replace
            }
            (Self::Previews(_), Self::Previews(_))
            | (Self::StorageStats, Self::StorageStats)
            | (Self::LoadGame(..), Self::LoadGame(..)) => Merge::Replace,
            (Self::ClearCache, Self::ClearCache) | (Self::ClearHistory, Self::ClearHistory) => {
                Merge::Absorb
            }
            (Self::DeleteGame(queued), Self::DeleteGame(id)) if queued == id => Merge::Absorb,
            _ => Merge::Stop,
        }
    }
}

/// Runs one history-port call, or reports `service` as unavailable.
async fn with_library<'a, T, F>(
    library: Option<&'a Arc<dyn Library>>,
    service: Service,
    call: impl FnOnce(&'a dyn Library) -> F,
) -> Result<T, BackendError>
where
    F: Future<Output = Result<T, ReviewError>> + 'a,
{
    match library {
        Some(library) => call(library.as_ref()).await.map_err(BackendError::Review),
        None => Err(BackendError::Unavailable(service)),
    }
}

pub(in crate::runtime) async fn run(inner: Arc<Inner>, history: Option<Arc<dyn Library>>) {
    let library = history.as_ref();
    while let Some(intent) = inner.history.recv().await {
        // Once the host is closing, spend the remaining grace on writes.
        if inner.history.is_closed()
            && matches!(
                intent,
                HistoryIntent::ListGames(_)
                    | HistoryIntent::Previews(_)
                    | HistoryIntent::StorageStats
                    | HistoryIntent::LoadGame(..)
            )
        {
            continue;
        }
        let event = match intent {
            HistoryIntent::ListGames(GameList {
                scope,
                request_id,
                cursor,
                filter,
            }) => {
                let append = cursor.is_some();
                let result = with_library(library, Service::History, |library| {
                    library.list_games(scope.page(), cursor, filter)
                })
                .await;
                DataEvent::Games {
                    scope,
                    request_id,
                    append,
                    result,
                }
            }
            HistoryIntent::Previews(ids) => DataEvent::GamePreviews(
                with_library(library, Service::History, |library| {
                    library.game_previews(ids)
                })
                .await,
            ),
            HistoryIntent::LoadGame(id, reanalyze, request_id) => {
                let result = with_library(library, Service::History, |library| {
                    library.review_config(id)
                })
                .await
                .map(|config| config.map(Box::new));
                DataEvent::Game(result, reanalyze, request_id)
            }
            HistoryIntent::DeleteGame(id) => {
                let result =
                    with_library(library, Service::History, |library| library.delete_game(id))
                        .await;
                DataEvent::Deleted(id, result)
            }
            HistoryIntent::StorageStats => DataEvent::Storage(
                with_library(library, Service::Storage, |library| library.storage_stats()).await,
            ),
            HistoryIntent::ClearCache => DataEvent::Cleared(
                with_library(library, Service::Storage, |library| library.clear_cache()).await,
                false,
            ),
            HistoryIntent::ClearHistory => DataEvent::Cleared(
                with_library(library, Service::Storage, |library| library.clear_games()).await,
                true,
            ),
        };
        inner.data(event);
    }
}
