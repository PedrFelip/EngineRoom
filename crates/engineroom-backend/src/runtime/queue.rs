//! Bounded intake mailboxes and the coalescing event outbox.
//!
//! Neither side ever blocks the host thread or a session task:
//!
//! - A [`Mailbox`] admits work until its capacity, then rejects ordinary
//!   intents with [`BackendError::Busy`]. Superseded intents are merged in
//!   place (latest navigation wins), and urgent intents (cancellations and
//!   closes) are always admitted and served before ordinary work of other
//!   keys, never before earlier work of their own key.
//! - The [`Outbox`] keeps one ordered stream per category. Review envelopes
//!   are consolidated per session: intermediate progress keeps only its
//!   latest value, live results superseded by a newer request are dropped
//!   (the host rejects them by request ID anyway), and per-index win%
//!   progress beyond a per-session limit evicts the oldest progress. Every
//!   other envelope (warnings, the current request's live results, and the
//!   terminal `Completed` / fatal `Error`) is always delivered, and
//!   envelopes are only removed or appended, so sequence numbers stay
//!   increasing.
use super::api::{BackendError, BackendEvent, DataEvent, Lifecycle, PuzzleEvent, Queue};
use crate::{
    imports,
    review::types::{Envelope, Event},
};
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
};
use tokio::sync::Notify;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// How a queued intent relates to a newer one, scanning from the newest
/// queued intent backwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Merge {
    /// Unrelated (another key): keep it and keep scanning.
    Keep,
    /// Same key but not mergeable (for example, an open or close between
    /// two analyses): keep it and stop, so per-key order is preserved.
    Stop,
    /// The newer intent takes the queued one's place.
    Replace,
    /// The queued intent is obsolete and is removed; keep scanning.
    Drop,
    /// The newer intent adds nothing; it is accepted and discarded.
    Absorb,
}

/// Queueing policy of one intent type.
pub(crate) trait Intent {
    /// Relation of `self` (queued) to `newer`.
    fn merge(&self, _newer: &Self) -> Merge {
        Merge::Keep
    }
    /// Admitted even at capacity and served ahead of other keys' work.
    fn urgent(&self) -> bool {
        false
    }
    /// Whether `self` must stay behind `earlier` (same key ordering).
    fn follows(&self, _earlier: &Self) -> bool {
        false
    }
}

/// Applies the merge policy of `item` against `items`, scanning from the
/// newest. Returns `None` when `item` was absorbed or replaced a queued
/// intent, or `Some(item)` when it still has to be appended.
pub(crate) fn merge_into<T: Intent>(items: &mut VecDeque<T>, item: T) -> Option<T> {
    let mut index = items.len();
    while index > 0 {
        index -= 1;
        match items[index].merge(&item) {
            Merge::Keep => {}
            Merge::Stop => break,
            Merge::Absorb => return None,
            Merge::Drop => {
                items.remove(index);
            }
            Merge::Replace => {
                items[index] = item;
                return None;
            }
        }
    }
    Some(item)
}

struct MailboxState<T> {
    items: VecDeque<T>,
    closed: bool,
}

/// Bounded single-consumer intent queue with merge and priority policies.
pub(crate) struct Mailbox<T> {
    state: Mutex<MailboxState<T>>,
    notify: Notify,
    capacity: usize,
    queue: Queue,
}

impl<T: Intent> Mailbox<T> {
    pub(crate) fn new(queue: Queue, capacity: usize) -> Self {
        Self {
            state: Mutex::new(MailboxState {
                items: VecDeque::new(),
                closed: false,
            }),
            notify: Notify::new(),
            capacity,
            queue,
        }
    }

    /// Queues `item` without blocking.
    ///
    /// # Errors
    /// [`BackendError::Closed`] after [`Self::close`], and
    /// [`BackendError::Busy`] when full and `item` is not urgent.
    pub(crate) fn push(&self, item: T) -> Result<(), BackendError> {
        let mut state = lock(&self.state);
        if state.closed {
            return Err(BackendError::Closed);
        }
        let was_empty = state.items.is_empty();
        let Some(item) = merge_into(&mut state.items, item) else {
            // The original push already woke the single consumer.
            return Ok(());
        };
        if state.items.len() >= self.capacity && !item.urgent() {
            return Err(BackendError::Busy(self.queue));
        }
        state.items.push_back(item);
        drop(state);
        if was_empty {
            self.notify.notify_one();
        }
        Ok(())
    }

    fn pop(state: &mut MailboxState<T>) -> Option<T> {
        let urgent = state.items.iter().enumerate().position(|(i, item)| {
            item.urgent()
                && !state
                    .items
                    .iter()
                    .take(i)
                    .any(|earlier| item.follows(earlier))
        });
        state.items.remove(urgent.unwrap_or(0))
    }

    /// Takes the next intent, or `None` once closed and empty.
    pub(crate) async fn recv(&self) -> Option<T> {
        // A continuously ready custom queue must still let other actors run.
        // Yield before removing anything so select! can cancel this receive.
        tokio::task::consume_budget().await;
        loop {
            {
                let mut state = lock(&self.state);
                if let Some(item) = Self::pop(&mut state) {
                    return Some(item);
                }
                if state.closed {
                    return None;
                }
            }
            // notify_one stores a permit even if the push races this await.
            // There is exactly one receiver for each mailbox.
            self.notify.notified().await;
        }
    }

    /// Rejects new intents; queued ones are still delivered before `None`.
    pub(crate) fn close(&self) {
        lock(&self.state).closed = true;
        self.notify.notify_one();
    }

    /// Whether shutdown began. Admitted intents may still be queued.
    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        lock(&self.state).items.len()
    }

    #[cfg(test)]
    pub(crate) fn try_pop(&self) -> Option<T> {
        Self::pop(&mut lock(&self.state))
    }
}

/// Counters of the outbox consolidation policy, for tests and diagnostics.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OutboxStats {
    /// Intermediate progress replaced by a newer value.
    pub coalesced: u64,
    /// Live envelopes dropped because a newer request superseded them.
    pub superseded: u64,
    /// Progress envelopes evicted by the per-session limit.
    pub evicted: u64,
}

#[derive(Default)]
struct OutboxState {
    imports: VecDeque<imports::Event>,
    data: VecDeque<DataEvent>,
    files: VecDeque<Result<String, BackendError>>,
    lifecycle: VecDeque<Lifecycle>,
    review: VecDeque<(u64, Envelope)>,
    stats: OutboxStats,
}

/// Queued progress envelopes allowed per session generation before the
/// oldest is evicted.
pub(crate) const SESSION_LIMIT: usize = 256;

/// Consolidating, never-blocking event queue drained by the host.
#[derive(Default)]
pub(crate) struct Outbox {
    state: Mutex<OutboxState>,
}

fn live(event: &Event) -> bool {
    matches!(
        event,
        Event::LiveStarted { .. }
            | Event::LiveCompleted { .. }
            | Event::Classification { .. }
            | Event::Error { fen: Some(_), .. }
    )
}

/// The slot an intermediate envelope occupies: a newer envelope in the same
/// slot replaces it. `None` for envelopes that are never coalesced.
fn slot(event: &Event) -> Option<(u8, usize)> {
    match event {
        Event::Progress { progress } => Some(match &progress.update {
            None => (0, 0),
            Some(update) => (1, update.index),
        }),
        Event::LiveStarted { .. } => Some((2, 0)),
        _ => None,
    }
}

impl Outbox {
    pub(crate) fn push_import(&self, event: imports::Event) {
        lock(&self.state).imports.push_back(event);
    }
    pub(crate) fn push_data(&self, event: DataEvent) {
        let data = &mut lock(&self.state).data;
        // Only the latest import progress matters to a slow host.
        if let (
            Some(DataEvent::Puzzle(PuzzleEvent::UpdateProgress(queued))),
            DataEvent::Puzzle(PuzzleEvent::UpdateProgress(newest)),
        ) = (data.back_mut(), &event)
        {
            *queued = *newest;
            return;
        }
        data.push_back(event);
    }
    pub(crate) fn push_file(&self, result: Result<String, BackendError>) {
        lock(&self.state).files.push_back(result);
    }
    pub(crate) fn push_lifecycle(&self, event: Lifecycle) {
        lock(&self.state).lifecycle.push_back(event);
    }

    /// Queues one envelope of `generation`, consolidating its session's
    /// backlog. Never blocks and never refuses the envelope.
    pub(crate) fn push_review(&self, generation: u64, envelope: Envelope) {
        let mut guard = lock(&self.state);
        let state = &mut *guard;
        let same = |(g, queued): &(u64, Envelope)| {
            *g == generation && queued.session_id == envelope.session_id
        };
        if let Some(newest) = envelope.request_id {
            let before = state.review.len();
            state.review.retain(|entry| {
                !(same(entry)
                    && live(&entry.1.event)
                    && entry.1.request_id.is_some_and(|old| old < newest))
            });
            state.stats.superseded += (before - state.review.len()) as u64;
        }
        if let Some(wanted) = slot(&envelope.event) {
            // At most one entry per slot. Search newest first: replacing a
            // recent update does not change the session's progress count.
            let progress = matches!(envelope.event, Event::Progress { .. });
            let mut count = 0;
            let mut oldest = None;
            let mut replacement = None;
            for (index, entry) in state.review.iter().enumerate().rev() {
                if !same(entry) {
                    continue;
                }
                if slot(&entry.1.event) == Some(wanted) {
                    replacement = Some(index);
                    break;
                }
                if progress && matches!(entry.1.event, Event::Progress { .. }) {
                    count += 1;
                    oldest = Some(index);
                }
            }
            if let Some(index) = replacement {
                state.review.remove(index);
                state.stats.coalesced += 1;
            } else if count >= SESSION_LIMIT
                && let Some(index) = oldest
            {
                state.review.remove(index);
                state.stats.evicted += 1;
            }
        }
        state.review.push_back((generation, envelope));
    }

    /// Drains every category in the host's processing order: imports,
    /// data, files, lifecycle, then review envelopes. Order is guaranteed
    /// within a category (and per session for envelopes), not across
    /// categories. Review envelopes are kept only while `current(session)`
    /// is their generation.
    pub(crate) fn drain(&self, current: impl Fn(&str) -> Option<u64>) -> Vec<BackendEvent> {
        let mut state = lock(&self.state);
        let mut events = Vec::with_capacity(
            state.imports.len()
                + state.data.len()
                + state.files.len()
                + state.lifecycle.len()
                + state.review.len(),
        );
        events.extend(state.imports.drain(..).map(BackendEvent::Import));
        events.extend(state.data.drain(..).map(BackendEvent::Data));
        events.extend(state.files.drain(..).map(BackendEvent::File));
        events.extend(state.lifecycle.drain(..).map(BackendEvent::Lifecycle));
        let review: Vec<_> = state.review.drain(..).collect();
        drop(state);
        events.extend(
            review
                .into_iter()
                .filter(|(generation, envelope)| current(&envelope.session_id) == Some(*generation))
                .map(|(_, envelope)| BackendEvent::Review(envelope)),
        );
        events
    }

    pub(crate) fn stats(&self) -> OutboxStats {
        lock(&self.state).stats
    }
}

#[cfg(test)]
mod metrics;
#[cfg(test)]
mod tests;
