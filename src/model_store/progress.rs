// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Progress events while a model is downloaded and checked: stages, the current file and
//! its byte counts. Totals describe the current file only, never a safety limit.

use hf_hub::api::tokio::Progress;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// The steps of downloading and checking a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelProvisionStage {
    /// Provisioning started.
    Started,
    /// Looking for the model in the local cache.
    CheckingCache,
    /// Finding the exact revision to download.
    ResolvingRevision,
    /// Started downloading one file.
    FileStarted,
    /// Download in progress.
    Downloading,
    /// One file finished downloading.
    FileDownloaded,
    /// Checking a file's hash.
    VerifyingFile,
    /// The model was already in the cache.
    CacheHit,
    /// The model is ready.
    Completed,
    /// Provisioning was cancelled.
    Cancelled,
    /// Provisioning failed.
    Failed,
}

/// One progress event while a model is provisioned.
#[derive(Debug, Clone, Serialize)]
pub struct ModelProgressEvent {
    /// Version of the event format.
    pub schema_version: &'static str,
    /// Hub repository id of the model.
    pub model_id: String,
    /// The requested revision.
    pub revision: String,
    /// The current step.
    pub stage: ModelProvisionStage,
    /// The file being handled, if any.
    pub file: Option<String>,
    /// Index of that file, from zero.
    pub file_index: Option<usize>,
    /// Number of files in the model.
    pub file_count: usize,
    /// Size of the current file in bytes.
    pub file_bytes: u64,
    /// SDK counters may include a resumed prefix; this is not network wire traffic.
    pub downloaded_bytes: u64,
    /// Total size of all files, if known.
    pub total_bytes: Option<u64>,
    /// Time since provisioning started, in milliseconds.
    pub elapsed_ms: u64,
    /// Extra detail, such as an error message.
    pub message: Option<String>,
}

/// Receives model provisioning events.
pub trait ModelProgressObserver: Send + Sync {
    /// Receives one download progress event.
    fn event(&self, event: &ModelProgressEvent);
}

impl<F: Fn(&ModelProgressEvent) + Send + Sync> ModelProgressObserver for F {
    /// Calls the closure with the event.
    fn event(&self, event: &ModelProgressEvent) {
        self(event)
    }
}

/// Collects download progress reported by the Hub client.
#[derive(Clone, Default)]
pub(crate) struct HubProgress {
    /// Bytes downloaded and the total size, if known.
    pub state: Arc<Mutex<(u64, Option<u64>)>>,
}

impl HubProgress {
    /// Bytes downloaded so far and the total size, when known.
    pub fn snapshot(&self) -> (u64, Option<u64>) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Progress for HubProgress {
    /// Starts a new file: resets the count and records its size.
    async fn init(&mut self, size: usize, _filename: &str) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = (0, Some(size as u64));
    }

    /// Adds downloaded bytes.
    async fn update(&mut self, size: usize) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.0 = s.0.saturating_add(size as u64);
    }

    /// Nothing to do when a file completes.
    async fn finish(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Hub progress callback records the real file size and the downloaded bytes.
    #[test]
    fn sdk_callback_tracks_real_total_and_updates() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut progress = HubProgress::default();
            progress.init(12, "file").await;
            progress.update(5).await;
            progress.update(2).await;
            assert_eq!(progress.snapshot(), (7, Some(12)));
            progress.finish().await;
            assert_eq!(progress.snapshot(), (7, Some(12)));
        });
    }
}
