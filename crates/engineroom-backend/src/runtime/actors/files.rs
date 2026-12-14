//! File actor: reads PGN imports through the injected [`FileReader`] port.
use super::super::{BackendError, FileReader, Inner, queue::Intent};
use std::{path::PathBuf, sync::Arc};

/// File reads never merge: each path gets its own result, in order.
impl Intent for PathBuf {}

pub(in crate::runtime) async fn run(inner: Arc<Inner>, files: Arc<dyn FileReader>) {
    while let Some(path) = inner.files.recv().await {
        let result = files
            .read_to_string(&path)
            .await
            .map_err(BackendError::File);
        inner.outbox.push_file(result);
        inner.notify();
    }
}
