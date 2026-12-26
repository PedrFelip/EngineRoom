//! Chess.com import actor: one owner-scoped search at a time.
use super::super::{DataEvent, Inner, OWNER, queue::Intent, queue::Merge};
use crate::imports::{self, ImportTasks};
use std::sync::Arc;

pub(in crate::runtime) enum ImportIntent {
    Search(imports::SearchRequest),
    Cancel(String),
    Load,
    Save(Box<imports::SavedSearch>),
    Forget,
}

impl Intent for ImportIntent {
    fn merge(&self, newer: &Self) -> Merge {
        match (self, newer) {
            // A newer search replaces the owner's pending one.
            (Self::Search(queued), Self::Search(newer)) if queued.owner == newer.owner => {
                Merge::Replace
            }
            (Self::Search(queued), Self::Cancel(id)) if queued.request_id == *id => Merge::Drop,
            // The newest listing is the one to keep, and forgetting drops it.
            (Self::Save(_), Self::Save(_) | Self::Forget) => Merge::Replace,
            (Self::Cancel(queued), Self::Cancel(id)) if queued == id => Merge::Absorb,
            _ => Merge::Keep,
        }
    }
    fn urgent(&self) -> bool {
        matches!(self, Self::Cancel(_) | Self::Save(_) | Self::Forget)
    }
    fn follows(&self, earlier: &Self) -> bool {
        match (self, earlier) {
            (Self::Cancel(id), Self::Search(search)) => search.request_id == *id,
            _ => false,
        }
    }
}

/// Runs one disk operation outside the async workers.
async fn with_store(
    store: Option<&Arc<dyn imports::SearchStore>>,
    call: impl FnOnce(&dyn imports::SearchStore) + Send + 'static,
) {
    if let Some(store) = store.cloned() {
        let _ = tokio::task::spawn_blocking(move || call(store.as_ref())).await;
    }
}

/// Drains the import mailbox over the injected HTTP port; on shutdown it
/// waits for the running search to stop before returning.
pub(in crate::runtime) async fn run(
    inner: Arc<Inner>,
    http: Arc<dyn imports::Http>,
    searches: Option<Arc<dyn imports::SearchStore>>,
) {
    let tasks = ImportTasks::new(http);
    while let Some(intent) = inner.imports.recv().await {
        match intent {
            ImportIntent::Search(request) => {
                let id = request.request_id.clone();
                let publisher = inner.clone();
                if let Err(error) = tasks
                    .replace(request, move |event| {
                        publisher.outbox.push_import(event);
                        publisher.notify();
                    })
                    .await
                {
                    inner.outbox.push_import(imports::Event {
                        request_id: id,
                        body: imports::EventBody::Error { error },
                    });
                    inner.notify();
                }
            }
            ImportIntent::Load => {
                let publisher = inner.clone();
                with_store(searches.as_ref(), move |store| {
                    publisher.data(DataEvent::SavedSearch(store.load().map(Box::new)));
                })
                .await;
            }
            ImportIntent::Save(search) => {
                with_store(searches.as_ref(), move |store| {
                    let _ = store.save(&search);
                })
                .await;
            }
            ImportIntent::Forget => {
                with_store(searches.as_ref(), |store| {
                    let _ = store.forget();
                })
                .await;
            }
            ImportIntent::Cancel(id) => {
                let _ = tasks.cancel(OWNER, &id).await;
            }
        }
    }
    if let Some(shutdown) = tasks.begin_shutdown() {
        shutdown.await;
    }
}
