// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Run context of facade conversions: policy (external tools, size limits, timeout),
//! cancellation, progress observers and the per-job context passed to converters.

use crate::{Error, Result};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A shared flag that asks a conversion, and the processes it runs, to stop.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<std::sync::atomic::AtomicBool>);

impl CancellationToken {
    /// Requests cancellation; running and future steps stop.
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
    /// Input, output and parser work limits.
    pub limits: crate::Limits,
    /// Cooperative deadline; arbitrary converter code cannot be forcibly interrupted.
    pub timeout: Option<Duration>,
    /// Directory for temporary files, or the system default.
    pub scratch_parent: Option<std::path::PathBuf>,
}

impl Default for Policy {
    /// External tools off, default limits (512 MiB input and output), no timeout.
    fn default() -> Self {
        Self {
            allow_external: false,
            limits: crate::Limits::default(),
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
    /// What happened inside the converting stage (a part done, a phase or a tool run); only
    /// set on [`Stage::Converting`] events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<ProgressStep>,
}

/// The kind of input part a [`ProgressStep::Part`] counts.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PartUnit {
    /// A PDF page.
    Page,
    /// A presentation slide.
    Slide,
    /// A workbook sheet.
    Sheet,
    /// An EPUB chapter (spine item).
    Chapter,
    /// A MOBI/AZW3 text record.
    Record,
}

/// A step inside the converting stage.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProgressStep {
    /// `done` of `total` parts of the input are read (`total` is unknown for some inputs).
    Part {
        /// What is counted.
        unit: PartUnit,
        /// Parts finished so far.
        done: u64,
        /// All parts, when known.
        total: Option<u64>,
    },
    /// A named phase started, such as `pdf_elements` (tables and equations of a PDF).
    Phase {
        /// The phase name.
        name: String,
    },
    /// An external tool started.
    ToolStarted {
        /// The program name (file name only).
        tool: String,
    },
    /// An external tool finished.
    ToolFinished {
        /// The program name (file name only).
        tool: String,
        /// How long it ran, in milliseconds.
        elapsed_ms: u64,
        /// Whether it exited successfully.
        ok: bool,
    },
}

/// Receives the steps of one conversion; the parsers report through it
/// (`documents::Options::progress`).
#[derive(Clone)]
pub struct StepObserver(pub Arc<dyn Fn(&ProgressStep) + Send + Sync>);

impl StepObserver {
    /// Reports one step.
    pub fn step(&self, step: ProgressStep) {
        (self.0)(&step)
    }

    /// Reports that `done` of `total` parts of kind `unit` are read.
    pub fn part(&self, unit: PartUnit, done: usize, total: Option<usize>) {
        self.step(ProgressStep::Part {
            unit,
            done: done as u64,
            total: total.map(|n| n as u64),
        })
    }
}

impl std::fmt::Debug for StepObserver {
    /// Shows only the type; the callback cannot be printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StepObserver(..)")
    }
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

/// Writes each event to stderr as one readable line, such as
/// `[  1.2s] documents: page 3/12` or `[  2.0s] documents: tesseract finished (ok, 310 ms)`.
#[derive(Debug, Default)]
pub struct TextProgress;

impl TextProgress {
    /// The line for one event, without the line end.
    pub fn line(event: &ProgressEvent) -> String {
        let what = match (&event.step, &event.stage) {
            (Some(ProgressStep::Part { unit, done, total }), _) => {
                let unit = serde_json::to_value(unit)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                match total {
                    Some(total) => format!("{unit} {done}/{total}"),
                    None => format!("{unit} {done}"),
                }
            }
            (Some(ProgressStep::Phase { name }), _) => name.replace('_', " "),
            (Some(ProgressStep::ToolStarted { tool }), _) => format!("{tool} started"),
            (
                Some(ProgressStep::ToolFinished {
                    tool,
                    elapsed_ms,
                    ok,
                }),
                _,
            ) => format!(
                "{tool} finished ({}, {elapsed_ms} ms)",
                if *ok { "ok" } else { "failed" }
            ),
            (None, stage) => {
                let stage = serde_json::to_value(stage)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .unwrap_or_default();
                match &event.message {
                    Some(message) => format!("{stage}: {message}"),
                    None => stage,
                }
            }
        };
        let line = format!(
            "[{:>6.1}s] {}: {what}",
            event.elapsed_ms as f64 / 1000.0,
            event.route
        );
        // Messages may hold tool output; keep the record on one line.
        line.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect()
    }
}

impl ProgressObserver for TextProgress {
    /// Writes the event's line to stderr.
    fn event(&self, event: &ProgressEvent) {
        use std::io::Write;
        let _ = writeln!(std::io::stderr().lock(), "{}", Self::line(event));
    }
}

/// Policy, cancellation and progress reporting for conversions.
#[derive(Clone)]
pub struct Context {
    /// The rules to follow.
    pub policy: Policy,
    /// Stops the conversion when set.
    pub cancellation: CancellationToken,
    /// Receives progress events.
    pub progress: Arc<dyn ProgressObserver>,
}

impl Default for Context {
    /// Default policy, a fresh cancellation token and no progress output.
    fn default() -> Self {
        Self {
            policy: Policy::default(),
            cancellation: CancellationToken::default(),
            progress: Arc::new(SilentProgress),
        }
    }
}

impl Context {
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
    context: Context,
    /// When the conversion started.
    start: Instant,
    /// When it must stop, if there is a time limit.
    deadline: Option<Instant>,
    /// The route being run.
    route: String,
}

impl JobContext {
    /// Starts a job for `route`, fixing its deadline from the policy timeout.
    pub(crate) fn new(context: &Context, route: &str) -> Result<Self> {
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
        self.send(stage, message, None);
    }

    /// Sends a [`Stage::Converting`] event for one step (a part done, a phase or a tool run).
    pub fn step(&self, step: ProgressStep) {
        self.send(Stage::Converting, None, Some(step));
    }

    /// A [`StepObserver`] that reports the steps of this job; hand it to the parsers.
    pub fn step_observer(&self) -> StepObserver {
        let job = self.clone();
        StepObserver(Arc::new(move |step: &ProgressStep| job.step(step.clone())))
    }

    /// Sends one event to the observer.
    fn send(&self, stage: Stage, message: Option<String>, step: Option<ProgressStep>) {
        self.context.progress.event(&ProgressEvent {
            route: self.route.clone(),
            stage,
            elapsed_ms: self.start.elapsed().as_millis().min(u64::MAX as u128) as u64,
            message,
            step,
        });
    }
}
