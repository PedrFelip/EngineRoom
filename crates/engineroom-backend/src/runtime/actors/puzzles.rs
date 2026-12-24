//! Puzzle actor: ordered queue over the injected [`PuzzleStore`] port.
//!
//! Library replacements do not run here. They are a tracked task (see
//! `runtime::puzzles`), so a long import never delays an attempt or the next
//! puzzle.
use super::super::{BackendError, Inner, PuzzleEvent, Service, TaskKind, queue::Intent};
use engineroom_application::puzzles::{Attempt, History, PuzzleStore, Recent, Score, StoreResult};
use std::sync::Arc;

pub(in crate::runtime) enum PuzzleIntent {
    Load,
    Next {
        rating: i32,
        topic: Option<&'static str>,
        recent: Box<Recent>,
    },
    Overview(History),
    History(usize),
    Record {
        score: Score,
        attempt: Attempt,
        daily: Option<i64>,
    },
    SetGoal(u32),
}

impl Intent for PuzzleIntent {
    /// Writes are the player's progress: a full queue never refuses them,
    /// they keep their submission order and later reads already see them.
    fn urgent(&self) -> bool {
        matches!(self, Self::Record { .. } | Self::SetGoal(_))
    }
}

/// Runs one blocking store call outside the async workers.
async fn with_store<T: Send + 'static>(
    store: Option<&Arc<dyn PuzzleStore>>,
    call: impl FnOnce(&dyn PuzzleStore) -> StoreResult<T> + Send + 'static,
) -> Result<T, BackendError> {
    let store = store
        .ok_or(BackendError::Unavailable(Service::Puzzles))?
        .clone();
    tokio::task::spawn_blocking(move || call(store.as_ref()))
        .await
        .map_err(|_| BackendError::TaskFailed(TaskKind::Puzzles))?
        .map_err(|error| BackendError::Puzzle(error.to_string()))
}

pub(in crate::runtime) async fn run(inner: Arc<Inner>) {
    let store = inner.puzzle_store.as_ref();
    while let Some(intent) = inner.puzzles.recv().await {
        // After shutdown began nobody reads the answers. Only writes matter.
        if inner.puzzles.is_closed() && !intent.urgent() {
            continue;
        }
        inner.puzzle(match intent {
            PuzzleIntent::Load => {
                PuzzleEvent::Loaded(with_store(store, |s| s.load()).await.map(Box::new))
            }
            PuzzleIntent::Next {
                rating,
                topic,
                recent,
            } => PuzzleEvent::Next {
                topic,
                result: with_store(store, move |s| s.next(rating, topic, &recent))
                    .await
                    .map(Box::new),
            },
            PuzzleIntent::Overview(history) => PuzzleEvent::Overview(
                with_store(store, move |s| s.overview(history))
                    .await
                    .map(Box::new),
            ),
            PuzzleIntent::History(page) => PuzzleEvent::History {
                page,
                result: with_store(store, move |s| s.history(page)).await,
            },
            PuzzleIntent::Record {
                score,
                attempt,
                daily,
            } => PuzzleEvent::Saved(
                with_store(store, move |s| s.record(score, &attempt, daily)).await,
            ),
            PuzzleIntent::SetGoal(solves) => {
                PuzzleEvent::Saved(with_store(store, move |s| s.set_goal(solves)).await)
            }
        });
    }
}
