//! Session actor: open/analyze/cancel/close with per-generation
//! registration.
//!
//! Serializes intents per session ID and filters envelope delivery by the
//! generation registered at open. Closes run concurrently, so one slow
//! teardown never blocks other sessions; intents for an ID whose close is
//! in flight wait, in order, until its teardown finished.
use super::super::{
    Inner, Lifecycle, LifecycleOrigin, OWNER,
    queue::{self, Intent, Merge},
};
use crate::review::{
    session::ReviewSessions,
    types::{LiveRequest, LiveSettings, ReviewConfig, ReviewError, ReviewErrorCode},
};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

pub(in crate::runtime) enum SessionIntent {
    Open {
        id: String,
        config: Box<ReviewConfig>,
        generation: u64,
    },
    Analyze {
        id: String,
        request_id: u64,
        live: Box<(LiveRequest, LiveSettings)>,
    },
    Cancel {
        id: String,
        request_id: u64,
    },
    Close {
        id: String,
    },
}

impl SessionIntent {
    fn id(&self) -> &str {
        match self {
            Self::Open { id, .. }
            | Self::Analyze { id, .. }
            | Self::Cancel { id, .. }
            | Self::Close { id } => id,
        }
    }
}

impl Intent for SessionIntent {
    fn merge(&self, newer: &Self) -> Merge {
        if self.id() != newer.id() {
            return Merge::Keep;
        }
        match (self, newer) {
            // Latest navigation wins: only the newest live request matters.
            (
                Self::Analyze {
                    request_id: old, ..
                },
                Self::Analyze {
                    request_id: new, ..
                },
            )
            | (
                Self::Cancel {
                    request_id: old, ..
                },
                Self::Cancel {
                    request_id: new, ..
                },
            ) => {
                if new >= old {
                    Merge::Replace
                } else {
                    Merge::Absorb
                }
            }
            // A pending request already covered by a newer cancellation
            // would only start to be cancelled: drop it.
            (
                Self::Analyze {
                    request_id: old, ..
                },
                Self::Cancel {
                    request_id: new, ..
                },
            ) if old <= new => Merge::Drop,
            // Closing makes pending live work of the same session moot.
            (Self::Analyze { .. } | Self::Cancel { .. }, Self::Close { .. }) => Merge::Drop,
            // A repeated close adds nothing: one `Closed` acknowledges both.
            (Self::Close { .. }, Self::Close { .. }) => Merge::Absorb,
            _ => Merge::Stop,
        }
    }
    fn urgent(&self) -> bool {
        matches!(self, Self::Cancel { .. } | Self::Close { .. })
    }
    fn follows(&self, earlier: &Self) -> bool {
        self.id() == earlier.id()
    }
}

type CloseOutcome = (String, crate::review::types::Result<()>);

/// Session actor state: closes in flight and the intents waiting on them.
struct SessionActor {
    inner: Arc<Inner>,
    sessions: Arc<ReviewSessions>,
    closes: tokio::task::JoinSet<CloseOutcome>,
    closing: HashMap<tokio::task::Id, String>,
    /// Intents for IDs whose close is in flight, replayed in order after it.
    deferred: HashMap<String, VecDeque<SessionIntent>>,
}

pub(in crate::runtime) async fn run(inner: Arc<Inner>, sessions: Arc<ReviewSessions>) {
    let mut actor = SessionActor {
        inner,
        sessions,
        closes: tokio::task::JoinSet::new(),
        closing: HashMap::new(),
        deferred: HashMap::new(),
    };
    loop {
        tokio::select! {
            biased;
            Some(done) = actor.closes.join_next_with_id(), if !actor.closes.is_empty() => {
                actor.finish_close(done);
            }
            intent = actor.inner.sessions.recv() => {
                let Some(intent) = intent else { break };
                actor.dispatch(intent);
            }
        }
    }
    // Shutdown: await in-flight teardowns; deferred intents are dropped.
    actor.deferred.clear();
    // Signal every search before waiting on a potentially slow teardown.
    actor.sessions.close_owner(OWNER);
    while let Some(done) = actor.closes.join_next_with_id().await {
        actor.finish_close(done);
    }
    actor.sessions.shutdown().await;
}

impl SessionActor {
    fn dispatch(&mut self, intent: SessionIntent) {
        if let Some(waiting) = self.deferred.get_mut(intent.id()) {
            // Waiting intents follow the mailbox policy, and opens already
            // superseded by a later close are dropped (that close's `Closed`
            // acknowledges them). Per ID this leaves at most a close, the
            // current open, and one cancel followed by one analysis, so a
            // stuck teardown cannot grow this queue.
            let inner = &self.inner;
            let stale = |queued: &SessionIntent| match queued {
                SessionIntent::Open { id, generation, .. } => {
                    inner.registered(id) != Some(*generation)
                }
                _ => false,
            };
            // Re-merge after pruning: removing a stale open can make two
            // closes adjacent, and they must coalesce.
            let pending = std::mem::take(waiting);
            for queued in pending.into_iter().chain(std::iter::once(intent)) {
                if stale(&queued) {
                    continue;
                }
                if let Some(queued) = queue::merge_into(waiting, queued) {
                    waiting.push_back(queued);
                }
            }
            return;
        }
        let inner = &self.inner;
        match intent {
            SessionIntent::Open {
                id,
                config,
                generation,
            } => {
                if inner.registered(&id) != Some(generation) {
                    return;
                }
                let publisher = inner.clone();
                match self.sessions.open(&id, OWNER, *config, move |event| {
                    if publisher.registered(&event.session_id) == Some(generation) {
                        publisher.outbox.push_review(generation, event);
                        publisher.notify();
                    }
                    // Never refuse: a full outbox consolidates instead.
                    true
                }) {
                    Ok(()) => inner.lifecycle(Lifecycle::Opened { id }),
                    Err(error) => {
                        inner.unregister(&id, generation);
                        inner.lifecycle(Lifecycle::Error {
                            id,
                            error,
                            origin: LifecycleOrigin::Open,
                        });
                    }
                }
            }
            SessionIntent::Analyze {
                id,
                request_id,
                live,
            } => {
                let (request, settings) = *live;
                if let Err(error) = self
                    .sessions
                    .analyze_position(&id, OWNER, request_id, request, settings)
                {
                    inner.lifecycle(Lifecycle::Error {
                        id,
                        error,
                        origin: LifecycleOrigin::Analyze,
                    });
                }
            }
            SessionIntent::Cancel { id, request_id } => {
                if let Err(error) = self.sessions.enqueue_live_cancel(&id, OWNER, request_id) {
                    inner.lifecycle(Lifecycle::Error {
                        id,
                        error,
                        origin: LifecycleOrigin::Cancel,
                    });
                }
            }
            SessionIntent::Close { id } => {
                let sessions = self.sessions.clone();
                let key = id.clone();
                let task = self.closes.spawn(async move {
                    let result = sessions.close(&key, OWNER).await;
                    (key, result)
                });
                self.closing.insert(task.id(), id.clone());
                self.deferred.insert(id, VecDeque::new());
            }
        }
    }

    fn finish_close(
        &mut self,
        done: Result<(tokio::task::Id, CloseOutcome), tokio::task::JoinError>,
    ) {
        let (id, result) = match done {
            Ok((task, (id, result))) => {
                self.closing.remove(&task);
                (id, result)
            }
            Err(error) => {
                let Some(id) = self.closing.remove(&error.id()) else {
                    return;
                };
                let failure =
                    ReviewError::new(ReviewErrorCode::Session, "close", error.to_string());
                (id, Err(failure))
            }
        };
        self.inner.lifecycle(match result {
            Ok(()) => Lifecycle::Closed { id: id.clone() },
            Err(error) => Lifecycle::Error {
                id: id.clone(),
                error,
                origin: LifecycleOrigin::Close,
            },
        });
        for intent in self.deferred.remove(&id).unwrap_or_default() {
            self.dispatch(intent);
        }
    }
}
