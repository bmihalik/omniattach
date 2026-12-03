// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Backend contract shared by native parsers and external-process adapters.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::bundle::{
    AssetRef, Derivation, Diagnostic, Document, Product, SourceManifest, Table, Timeline,
};
use crate::progress::StageReporter;
use crate::xml_spec::XmlTableSpec;

/// How a backend uses the machine, so the scheduler can limit parallel runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionClass {
    /// Runs on the CPU in this process.
    CpuBound,
    /// Uses a native library that allows only one call at a time.
    GlobalMutexNative,
    /// Runs an external program.
    ExternalProcess,
    /// Uses a local GPU or other accelerator.
    LocalAccelerator,
}

/// A level of conversion a backend can offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityProfile {
    /// The backend's normal conversion.
    Default,
    /// PDF text only.
    PdfText,
    /// PDF text with layout such as tables and images.
    PdfLayout,
    /// PDF with OCR for scanned pages.
    PdfOcr,
    /// PDF with equations and other scientific content.
    PdfScientific,
    /// XML converted with a given table mapping.
    XmlExplicitSpec,
    /// XML converted with a mapping found automatically, only when it is unambiguous.
    XmlAutoUnambiguous,
    /// Video split into shots with key frames.
    ShotFrames,
    /// Audio converted to a transcript.
    AudioTranscript,
}

/// Static facts about a backend: what it reads, what it produces and how it runs.
#[derive(Debug, Clone)]
pub struct BackendDescriptor {
    /// Unique backend name.
    pub id: &'static str,
    /// Backend version.
    pub version: &'static str,
    /// Media types the backend reads.
    pub supported_mimes: &'static [&'static str],
    /// Capability profiles the backend offers.
    pub profiles: &'static [CapabilityProfile],
    /// Kinds of products the backend can produce.
    pub produces_products: &'static [&'static str],
    /// How the backend uses the machine.
    pub execution_class: ExecutionClass,
    /// Preference among backends for the same input; higher wins.
    pub priority: i32,
}

/// Whether a backend can run on this machine.
#[derive(Debug, Clone)]
pub enum Availability {
    /// The backend can run.
    Ready { version_info: Option<String> },
    /// The backend cannot run, with a code and the reason.
    Unavailable { code: &'static str, reason: String },
}

/// One conversion request given to a backend.
#[derive(Debug, Clone)]
pub struct ConversionJob {
    /// Facts about the input file.
    pub source: SourceManifest,
    /// Path of the input file.
    pub input_path: PathBuf,
    /// Kinds of products the caller wants.
    pub requested_products: Vec<String>,
    /// The capability profile to use.
    pub profile: CapabilityProfile,
    /// Table mapping for XML input, if given.
    pub xml_spec: Option<XmlTableSpec>,
    /// Score above which a video frame starts a new shot.
    pub shot_threshold: f32,
    /// Longest time between key frames, in milliseconds.
    pub max_shot_interval_ms: u64,
    /// Extra backend options as key and value pairs.
    pub options: BTreeMap<String, String>,
}

/// Where and how long a backend may work.
#[derive(Debug, Clone)]
pub struct ExecutionContext {
    /// Directory for output files.
    pub artifact_dir: PathBuf,
    /// Directory for temporary files.
    pub scratch_dir: PathBuf,
    /// Set to true to ask the backend to stop.
    pub cancel: Arc<AtomicBool>,
    /// Time limit in milliseconds.
    pub timeout_ms: u64,
}

impl ExecutionContext {
    /// True once cancellation was requested for this job.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Everything one conversion step produced.
#[derive(Debug, Clone, Default)]
pub struct StageOutput {
    /// Text documents.
    pub documents: Vec<Document>,
    /// Tables.
    pub tables: Vec<Table>,
    /// Media timelines.
    pub timelines: Vec<Timeline>,
    /// Files written, such as images and CSV files.
    pub assets: Vec<AssetRef>,
    /// Products made and their status.
    pub products: Vec<Product>,
    /// How the output was made, if recorded.
    pub derivation: Option<Derivation>,
}

/// A converter for one or more input formats.
pub trait Backend: Send + Sync {
    /// Static facts about the backend: id, accepted formats, profiles and priority.
    fn descriptor(&self) -> BackendDescriptor;

    /// Checks whether the backend can run here (tools found, model present). The default
    /// reports ready.
    fn probe_availability(&self) -> Availability {
        Availability::Ready { version_info: None }
    }

    /// Runs the backend on one job and returns its stage output, or a diagnostic on failure.
    #[allow(clippy::result_large_err)]
    fn execute(
        &self,
        job: &ConversionJob,
        ctx: &ExecutionContext,
        reporter: &StageReporter,
    ) -> Result<StageOutput, Diagnostic>;
}
