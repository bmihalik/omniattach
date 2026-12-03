// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Run context of facade conversions: policy (external tools, size limits, timeout),
//! cancellation, progress observers and the per-job context passed to converters.

use crate::{Error, Result};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

#[cfg(feature = "backends")]
pub use omniattach_backends::CancellationToken;

/// A shared flag that asks a conversion to stop.
#[cfg(not(feature = "backends"))]
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<std::sync::atomic::AtomicBool>);

#[cfg(not(feature = "backends"))]
impl CancellationToken {
    /// Requests cancellation.
    pub fn cancel(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// True once cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Rules a conversion must follow: external tools, sizes, time and scratch location.
#[derive(Debug, Clone)]
pub struct Policy {
    /// Allow routes that run external programs.
    pub allow_external: bool,
    /// Largest accepted input file.
    pub max_input_bytes: u64,
    /// Largest total size of output files.
    pub max_export_bytes: u64,
    /// Most output files.
    pub max_export_files: usize,
    /// Cooperative deadline; arbitrary converter code cannot be forcibly interrupted.
    pub timeout: Option<Duration>,
    /// Directory for temporary files, or the system default.
    pub scratch_parent: Option<std::path::PathBuf>,
}

impl Default for Policy {
    /// External tools off, 512 MiB input and export limits, no timeout.
    fn default() -> Self {
        Self {
            allow_external: false,
            max_input_bytes: 512 * 1024 * 1024,
            max_export_bytes: 512 * 1024 * 1024,
            max_export_files: 10000,
            timeout: None,
            scratch_parent: None,
        }
    }
}

/// The stages of a conversion.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Copying and checking the input.
    Staging,
    /// Running the converter.
    Converting,
    /// Finished.
    Completed,
    /// Failed.
    Failed,
}

/// One progress event of a conversion.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProgressEvent {
    /// Route id.
    pub route: String,
    /// The current stage.
    pub stage: Stage,
    /// Time since the conversion started, in milliseconds.
    pub elapsed_ms: u64,
    /// Extra detail, if any.
    pub message: Option<String>,
}

/// Receives conversion progress events.
pub trait ProgressObserver: Send + Sync {
    /// Receives one progress event.
    fn event(&self, event: &ProgressEvent);
}

impl<F: Fn(&ProgressEvent) + Send + Sync> ProgressObserver for F {
    /// Calls the closure with the event.
    fn event(&self, event: &ProgressEvent) {
        self(event)
    }
}

/// An observer that ignores all events.
#[derive(Debug, Default)]
pub struct SilentProgress;

impl ProgressObserver for SilentProgress {
    /// Ignores the event.
    fn event(&self, _: &ProgressEvent) {}
}

/// Serializes each event as one JSON line, holding stderr's lock for the entire record.
#[derive(Debug, Default)]
pub struct NdjsonProgress;

impl ProgressObserver for NdjsonProgress {
    /// Writes the event to stderr as one JSON line.
    fn event(&self, event: &ProgressEvent) {
        use std::io::Write;
        let mut stderr = std::io::stderr().lock();
        if let Ok(json) = serde_json::to_string(event) {
            let _ = writeln!(stderr, "{json}");
        }
    }
}

/// Policy, cancellation and progress reporting for conversions.
#[derive(Clone)]
pub struct FacadeContext {
    /// The rules to follow.
    pub policy: Policy,
    /// Stops the conversion when set.
    pub cancellation: CancellationToken,
    /// Receives progress events.
    pub progress: Arc<dyn ProgressObserver>,
}

impl Default for FacadeContext {
    /// Default policy, a fresh cancellation token and no progress output.
    fn default() -> Self {
        Self {
            policy: Policy::default(),
            cancellation: CancellationToken::default(),
            progress: Arc::new(SilentProgress),
        }
    }
}

impl FacadeContext {
    /// Allows or forbids external tool routes.
    pub fn with_external(mut self, allow: bool) -> Self {
        self.policy.allow_external = allow;
        self
    }

    /// Sends progress events to `progress`.
    pub fn with_progress(mut self, progress: impl ProgressObserver + 'static) -> Self {
        self.progress = Arc::new(progress);
        self
    }
}

/// The context of one running conversion, with its start time and deadline.
#[derive(Clone)]
pub struct JobContext {
    /// The shared context.
    context: FacadeContext,
    /// When the conversion started.
    start: Instant,
    /// When it must stop, if there is a time limit.
    deadline: Option<Instant>,
    /// The route being run.
    route: String,
}

impl JobContext {
    /// Starts a job for `route`, fixing its deadline from the policy timeout.
    pub(crate) fn new(context: &FacadeContext, route: &str) -> Result<Self> {
        let start = Instant::now();
        let deadline = context
            .policy
            .timeout
            .map(|d| {
                start
                    .checked_add(d)
                    .ok_or_else(|| Error::Configuration("deadline duration overflow".into()))
            })
            .transpose()?;
        Ok(Self {
            context: context.clone(),
            start,
            deadline,
            route: route.into(),
        })
    }

    /// The same job, reported under another route id.
    pub(crate) fn for_route(&self, route: &str) -> Self {
        let mut result = self.clone();
        result.route = route.into();
        result
    }

    /// Fails when the job was cancelled or its deadline passed.
    pub fn check(&self) -> Result<()> {
        if self.context.cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            return Err(Error::Deadline);
        }
        Ok(())
    }

    /// The policy of this job.
    pub fn policy(&self) -> &Policy {
        &self.context.policy
    }

    /// The cancellation token of this job.
    pub fn cancellation(&self) -> &CancellationToken {
        &self.context.cancellation
    }

    /// Time left until the deadline, if there is one.
    pub fn remaining(&self) -> Option<Duration> {
        self.deadline
            .map(|d| d.saturating_duration_since(Instant::now()))
    }

    /// Time since the job started.
    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    /// Sends a progress event for `stage` with an optional message.
    pub fn report(&self, stage: Stage, message: Option<String>) {
        self.context.progress.event(&ProgressEvent {
            route: self.route.clone(),
            stage,
            elapsed_ms: self.start.elapsed().as_millis().min(u64::MAX as u128) as u64,
            message,
        });
    }
}
