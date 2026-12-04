// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The result manifest of a backend run: source facts, text units with locations, assets, tool
//! invocations and diagnostics.

use serde::{Deserialize, Serialize};

/// Facts about an input file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Source {
    /// File name.
    pub name: String,
    /// File size in bytes.
    pub bytes: u64,
    /// SHA-256 hash of the content.
    pub sha256: String,
}

/// Where a piece of output comes from in the source.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Location {
    /// One-based PDF or image page; absent when the backend cannot supply it.
    pub page: Option<u32>,
    /// Start time in milliseconds, for media.
    pub start_ms: Option<u64>,
    /// End time in milliseconds, for media.
    pub end_ms: Option<u64>,
    /// Pixel coordinates in the image supplied to OCR, not PDF points.
    pub bbox: Option<BoundingBox>,
}

/// A rectangle on an image, in pixels.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BoundingBox {
    /// Left edge.
    pub left: u32,
    /// Top edge.
    pub top: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// The kinds of text a backend returns.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TextKind {
    /// The text of one page.
    Page,
    /// One word recognized by OCR.
    OcrWord,
    /// One transcript segment.
    Transcript,
    /// A Markdown document.
    Markdown,
}

/// One piece of text returned by a backend.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TextUnit {
    /// What kind of text it is.
    pub kind: TextKind,
    /// The text.
    pub text: String,
    /// Where it comes from.
    pub location: Location,
    /// Native backend score, not a calibrated probability (e.g. Tesseract 0..100).
    pub confidence: Option<f64>,
}

/// The kinds of files a backend returns.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    /// A converted document.
    ConvertedDocument,
    /// An audio file.
    Audio,
    /// A video frame.
    Frame,
    /// Any other file.
    Attachment,
}

/// A file returned by a backend.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Asset {
    /// Relative path inside the owned ArtifactBundle workspace.
    pub path: String,
    /// Media type of the file.
    pub media_type: String,
    /// What kind of file it is.
    pub kind: AssetKind,
    /// File size in bytes.
    pub bytes: u64,
    /// Where its content comes from.
    pub location: Location,
}

/// A warning raised by a backend.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagnostic {
    /// Short machine-readable code.
    pub code: String,
    /// Human-readable description.
    pub message: String,
}

/// A record of one external program run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Invocation {
    /// Program name.
    pub program: String,
    /// How long it ran, in milliseconds.
    pub elapsed_ms: u64,
    /// Size of its standard output.
    pub stdout_bytes: usize,
    /// Size of its standard error.
    pub stderr_bytes: usize,
    /// Successful-process diagnostic output, bounded to a tail by BackendContext.
    pub stderr_tail: String,
}

/// The full result of one backend run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BackendManifest {
    /// Version of the manifest format.
    pub schema_version: String,
    /// Name of the backend.
    pub backend: String,
    /// Facts about the input file.
    pub source: Source,
    /// The text returned.
    pub text: Vec<TextUnit>,
    /// The files returned.
    pub assets: Vec<Asset>,
    /// Warnings raised.
    pub diagnostics: Vec<Diagnostic>,
    /// External programs run.
    pub invocations: Vec<Invocation>,
    /// Extra backend-specific details.
    pub metadata: serde_json::Value,
}

impl BackendManifest {
    /// An empty manifest for `backend` and `source`.
    pub fn new(backend: &str, source: Source) -> Self {
        Self {
            schema_version: "omniattach-backends/0.1".into(),
            backend: backend.into(),
            source,
            text: vec![],
            assets: vec![],
            diagnostics: vec![],
            invocations: vec![],
            metadata: serde_json::json!({}),
        }
    }

    /// Adds a warning diagnostic.
    pub fn warn(&mut self, code: &str, message: &str) {
        self.diagnostics.push(Diagnostic {
            code: code.into(),
            message: message.into(),
        });
    }

    /// The manifest as indented JSON.
    pub fn to_json(&self) -> crate::Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}
