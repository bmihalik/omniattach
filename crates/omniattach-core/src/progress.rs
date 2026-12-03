// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Throttled progress telemetry with weighted overall ratios.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::bundle::{Diagnostic, SourceSpan};

/// What a progress count measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressUnit {
    /// Bytes of input.
    Bytes,
    /// Document pages.
    Pages,
    /// Presentation slides.
    Slides,
    /// Spreadsheet sheets.
    Sheets,
    /// Table rows.
    Rows,
    /// XML records.
    XmlRecords,
    /// Milliseconds of media.
    Milliseconds,
    /// Video frames.
    Frames,
    /// Video shots.
    Shots,
    /// Generic processing steps.
    Steps,
}

/// Work done out of the total, in one unit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ratio {
    /// Amount done so far.
    pub completed: u64,
    /// Total amount, if known.
    pub total: Option<u64>,
    /// What the amounts measure.
    pub unit: ProgressUnit,
}

impl Ratio {
    /// Completed share in 0.0..=1.0, or None when the total is unknown.
    pub fn fraction(&self) -> Option<f32> {
        self.total
            .filter(|&t| t > 0)
            .map(|t| ((self.completed as f64 / t as f64).clamp(0.0, 1.0)) as f32)
    }

    /// Completed share in percent, or None when the total is unknown.
    pub fn percent(&self) -> Option<f32> {
        self.fraction().map(|f| f * 100.0)
    }
}

/// The progress of a job at one moment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressSnapshot {
    /// Index of the current stage, from zero.
    pub stage_index: u32,
    /// Number of stages in the job.
    pub stage_count: u32,
    /// Name of the current stage.
    pub stage_name: String,
    /// Progress inside the current stage.
    pub stage_ratio: Ratio,
    /// Progress of the whole job, from 0 to 1, if known.
    pub overall_ratio: Option<f32>,
    /// Progress of the whole job in percent, if known.
    pub overall_percent: Option<f32>,
    /// Time since the stage started, in milliseconds.
    pub elapsed_ms: u64,
    /// Units done per second, if known.
    pub rate_per_sec: Option<f32>,
    /// Estimated time left, in milliseconds, if known.
    pub eta_ms: Option<u64>,
}

/// Receives progress snapshots and diagnostics while a job runs.
pub trait ProgressSink: Send + Sync {
    /// Receives one progress snapshot.
    fn on_progress(&self, snapshot: ProgressSnapshot);

    /// Receives one warning or error raised during a stage.
    fn on_diagnostic(&self, diagnostic: Diagnostic);
}

/// A sink that ignores everything.
pub struct NoopProgressSink;

impl ProgressSink for NoopProgressSink {
    /// Drops the snapshot.
    fn on_progress(&self, _: ProgressSnapshot) {}

    /// Drops the diagnostic.
    fn on_diagnostic(&self, _: Diagnostic) {}
}

/// A sink that writes each event to stderr as one JSON line.
pub struct NdjsonStderrSink;

impl ProgressSink for NdjsonStderrSink {
    /// Writes the snapshot to stderr as one JSON line.
    fn on_progress(&self, snapshot: ProgressSnapshot) {
        if let Ok(line) = serde_json::to_string(&snapshot) {
            eprintln!("{line}");
        }
    }

    /// Writes the diagnostic to stderr as one JSON line.
    fn on_diagnostic(&self, diagnostic: Diagnostic) {
        if let Ok(line) = serde_json::to_string(&diagnostic) {
            eprintln!("{line}");
        }
    }
}

/// Tracks the progress of one stage and sends throttled snapshots to a sink.
pub struct StageReporter {
    /// Where snapshots are sent.
    sink: Arc<dyn ProgressSink>,
    /// When the stage started.
    started: Instant,
    /// Index of this stage, from zero.
    stage_index: u32,
    /// Number of stages in the job.
    stage_count: u32,
    /// Name of this stage.
    stage_name: &'static str,
    /// What the counts measure.
    unit: ProgressUnit,
    /// Share of the whole job finished before this stage, from 0 to 1.
    base_weight: f32,
    /// Share of the whole job this stage covers, from 0 to 1.
    stage_weight: f32,
    /// Amount done so far.
    completed: AtomicU64,
    /// Total amount, or zero when unknown.
    total: AtomicU64,
    /// Elapsed time of the last snapshot sent, used for throttling.
    last_emit_ms: AtomicU64,
    /// Progress in thousandths at the last snapshot, used for throttling.
    last_permille: AtomicU64,
}

impl StageReporter {
    /// A reporter for one stage of a job. `base_weight` and `stage_weight` place this stage
    /// inside the overall 0..1 progress.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sink: Arc<dyn ProgressSink>,
        stage_index: u32,
        stage_count: u32,
        stage_name: &'static str,
        unit: ProgressUnit,
        total: Option<u64>,
        base_weight: f32,
        stage_weight: f32,
    ) -> Self {
        Self {
            sink,
            started: Instant::now(),
            stage_index,
            stage_count,
            stage_name,
            unit,
            base_weight,
            stage_weight,
            completed: AtomicU64::new(0),
            total: AtomicU64::new(total.unwrap_or(0)),
            last_emit_ms: AtomicU64::new(0),
            last_permille: AtomicU64::new(0),
        }
    }

    /// Sets the number of units the stage will process.
    pub fn set_total(&self, total: u64) {
        self.total.store(total, Ordering::Relaxed);
    }

    /// Adds `delta` completed units and reports progress.
    pub fn inc(&self, delta: u64) {
        let current = self.completed.fetch_add(delta, Ordering::Relaxed) + delta;
        self.update(current);
    }

    /// Records the completed unit count and emits a snapshot at most every 100 ms or 1%, and
    /// always on completion. The snapshot carries the overall ratio, rate and estimated time
    /// left.
    pub fn update(&self, completed: u64) {
        self.completed.store(completed, Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        let elapsed_ms = self.started.elapsed().as_millis() as u64;
        let permille = completed
            .saturating_mul(1000)
            .checked_div(total)
            .unwrap_or(0);
        let finished = total > 0 && completed >= total;

        let due = finished
            || elapsed_ms.saturating_sub(self.last_emit_ms.load(Ordering::Relaxed)) >= 100
            || (total > 0
                && permille.saturating_sub(self.last_permille.load(Ordering::Relaxed)) >= 10);
        if !due {
            return;
        }
        self.last_emit_ms.store(elapsed_ms, Ordering::Relaxed);
        self.last_permille.store(permille, Ordering::Relaxed);

        let ratio = Ratio {
            completed,
            total: (total > 0).then_some(total),
            unit: self.unit,
        };
        let overall_ratio = ratio
            .fraction()
            .map(|f| (self.base_weight + f * self.stage_weight).clamp(0.0, 1.0));
        let rate_per_sec = (elapsed_ms > 0).then(|| completed as f32 * 1000.0 / elapsed_ms as f32);
        let eta_ms = match (ratio.total, rate_per_sec) {
            (Some(t), Some(r)) if r > 0.0 && completed < t => {
                Some(((t - completed) as f32 / r * 1000.0) as u64)
            }
            _ => None,
        };

        self.sink.on_progress(ProgressSnapshot {
            stage_index: self.stage_index,
            stage_count: self.stage_count,
            stage_name: self.stage_name.into(),
            stage_ratio: ratio,
            overall_ratio,
            overall_percent: overall_ratio.map(|r| r * 100.0),
            elapsed_ms,
            rate_per_sec,
            eta_ms,
        });
    }

    /// Sends a warning diagnostic tagged with this stage.
    pub fn warn(&self, code: &str, message: impl Into<String>, span: Option<SourceSpan>) {
        self.sink.on_diagnostic(Diagnostic {
            code: code.into(),
            severity: "warning".into(),
            stage: self.stage_name.into(),
            message: message.into(),
            span,
        });
    }
}
