// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The result of a facade conversion: source identity, manifest, payloads, warnings and the
//! artifact files, with safe export to a new directory.

use crate::{Error, Format, Goal, JobContext, Result, Route};
use serde::{Deserialize, Serialize};
#[cfg(feature = "backends")]
use std::io::{Read, Write};
use std::{
    fs::{self, File},
    path::{Component, Path, PathBuf},
};
use tempfile::TempDir;

/// Facts about an input file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceIdentity {
    /// File name.
    pub name: String,
    /// File size in bytes.
    pub bytes: u64,
    /// SHA-256 hash of the content.
    pub sha256: String,
}

/// Structured data returned by a converter, with its schema name.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Payload {
    /// Schema name.
    pub schema: String,
    /// The data.
    pub value: serde_json::Value,
}

/// A warning raised during conversion.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Warning {
    /// Short machine-readable code.
    pub code: String,
    /// Human-readable description.
    pub message: String,
}

/// A piece of extracted text with its location.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TextFragment {
    /// The text.
    pub text: String,
    /// Where it comes from, in a converter-specific form.
    pub location: serde_json::Value,
}

/// An output file in the bundle.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Artifact {
    /// Path relative to the bundle directory.
    pub path: String,
    /// Media type of the file.
    pub media_type: String,
    /// File size in bytes.
    pub bytes: u64,
    /// Where its content comes from, in a converter-specific form.
    pub location: serde_json::Value,
}

/// The description of a finished conversion.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    /// Version of the manifest format.
    pub schema_version: String,
    /// The route that ran.
    pub route: Route,
    /// Facts about the input file.
    pub source: SourceIdentity,
    /// The input format.
    pub format: Format,
    /// The requested goal.
    pub goal: Goal,
    /// How long it took, in milliseconds.
    pub elapsed_ms: u64,
    /// Extracted text.
    pub text: Vec<TextFragment>,
    /// Structured data.
    pub payloads: Vec<Payload>,
    /// Output files.
    pub artifacts: Vec<Artifact>,
    /// Warnings raised.
    pub warnings: Vec<Warning>,
}

impl Manifest {
    /// The manifest as indented JSON.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}

/// An output file a converter wrote, before it is checked and added to the bundle.
#[derive(Debug, Clone)]
pub struct PendingArtifact {
    /// Path relative to the output directory.
    pub path: String,
    /// Media type of the file.
    pub media_type: String,
    /// Where its content comes from.
    pub location: serde_json::Value,
}

impl PendingArtifact {
    /// An artifact to write at `path` with `media_type`, with no location.
    pub fn new(path: impl Into<String>, media_type: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            media_type: media_type.into(),
            location: serde_json::Value::Null,
        }
    }

    /// Attaches a source location (page, sheet, time) to the artifact.
    pub fn located(mut self, location: serde_json::Value) -> Self {
        self.location = location;
        self
    }
}

/// What a converter returns.
#[derive(Debug, Clone, Default)]
pub struct ConversionData {
    /// Extracted text.
    pub text: Vec<TextFragment>,
    /// Structured data.
    pub payloads: Vec<Payload>,
    /// Output files written.
    pub artifacts: Vec<PendingArtifact>,
    /// Warnings raised.
    pub warnings: Vec<Warning>,
}

impl ConversionData {
    /// Adds a JSON payload with its schema name.
    pub fn payload(mut self, schema: impl Into<String>, value: impl Serialize) -> Result<Self> {
        self.payloads.push(Payload {
            schema: schema.into(),
            value: serde_json::to_value(value)?,
        });
        Ok(self)
    }

    /// Adds a warning with a stable code.
    pub fn warn(&mut self, code: impl Into<String>, message: impl Into<String>) {
        self.warnings.push(Warning {
            code: code.into(),
            message: message.into(),
        });
    }
}

/// Resolves an artifact path inside `root`, rejecting absolute paths, `..`, backslashes and
/// symlinks.
pub(crate) fn relative_file(root: &Path, path: &str) -> Result<PathBuf> {
    if path.is_empty()
        || path.contains('\\')
        || !Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(Error::InvalidOutput(
            "artifact path must be relative without traversal".into(),
        ));
    }
    let mut file = root.to_path_buf();
    for component in Path::new(path).components() {
        file.push(component);
        if fs::symlink_metadata(&file)?.file_type().is_symlink() {
            return Err(Error::InvalidOutput("symlink artifact".into()));
        }
    }
    if !file.is_file() || !file.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(Error::InvalidOutput(
            "artifact must be a contained regular file".into(),
        ));
    }
    Ok(file)
}

/// Checks the produced artifacts against the export limits (count, total bytes, unique names)
/// and describes each with its size and SHA-256.
pub(crate) fn validate_artifacts(
    output: &Path,
    pending: &[PendingArtifact],
    ctx: &JobContext,
) -> Result<Vec<Artifact>> {
    if pending.len() > ctx.policy().limits.artifact_count {
        return Err(Error::Limit("artifact count".into()));
    }
    let mut names = std::collections::HashSet::new();
    let mut total = 0u64;
    let mut artifacts = Vec::new();
    for item in pending {
        ctx.check()?;
        if Path::new(&item.path).components().next()
            == Some(Component::Normal(std::ffi::OsStr::new("manifest.json")))
            || !names.insert(item.path.clone())
        {
            return Err(Error::InvalidOutput(
                "reserved or duplicate artifact path".into(),
            ));
        }
        let file = relative_file(output, &item.path)?;
        let bytes = fs::metadata(file)?.len();
        total = total
            .checked_add(bytes)
            .ok_or_else(|| Error::Limit("artifact byte overflow".into()))?;
        if total > ctx.policy().limits.artifact_bytes {
            return Err(Error::Limit("artifact bytes".into()));
        }
        artifacts.push(Artifact {
            path: item.path.clone(),
            media_type: item.media_type.clone(),
            bytes,
            location: item.location.clone(),
        });
    }
    Ok(artifacts)
}

/// The result of a conversion: the manifest and the temporary directory holding the declared
/// artifacts, which stay until the bundle is dropped or exported.
#[derive(Debug)]
pub struct Bundle {
    /// The description of the conversion.
    manifest: Manifest,
    /// Temporary directory holding the output files.
    directory: TempDir,
}

impl Bundle {
    /// A bundle owning its temporary directory.
    pub(crate) fn new(manifest: Manifest, directory: TempDir) -> Self {
        Self {
            manifest,
            directory,
        }
    }

    /// The manifest, for the engine to complete.
    pub(crate) fn manifest_mut(&mut self) -> &mut Manifest {
        &mut self.manifest
    }

    /// Deletes the bundle directory now.
    pub(crate) fn discard(self) -> Result<()> {
        self.directory.close()?;
        Ok(())
    }

    /// The conversion manifest.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The directory holding the artifact files.
    pub fn root(&self) -> PathBuf {
        self.directory.path().join("out")
    }

    /// The file of the artifact at `index`.
    pub fn artifact_path(&self, index: usize) -> Result<PathBuf> {
        let artifact = self
            .manifest
            .artifacts
            .get(index)
            .ok_or_else(|| Error::InvalidOutput("artifact index".into()))?;
        relative_file(&self.root(), &artifact.path)
    }

    /// The payload with schema name `schema`, if present.
    pub fn payload(&self, schema: &str) -> Option<&serde_json::Value> {
        self.manifest
            .payloads
            .iter()
            .find(|p| p.schema == schema)
            .map(|p| &p.value)
    }

    /// All text units joined, separated by blank lines.
    pub fn plain_text(&self) -> String {
        self.manifest
            .text
            .iter()
            .map(|v| v.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Export declared assets and manifest to a NEW directory; synchronous, not atomic.
    pub fn export(&self, destination: impl AsRef<Path>) -> Result<()> {
        let destination = destination.as_ref();
        fs::create_dir(destination)?;
        let result = (|| {
            for (index, artifact) in self.manifest.artifacts.iter().enumerate() {
                let source = self.artifact_path(index)?;
                let output = destination.join(&artifact.path);
                if let Some(parent) = output.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut writer = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(output)?;
                let mut file = File::open(source)?;
                if std::io::copy(&mut file, &mut writer)? != artifact.bytes {
                    return Err(Error::InvalidOutput(
                        "artifact changed after conversion".into(),
                    ));
                }
            }
            fs::write(destination.join("manifest.json"), self.manifest.to_json()?)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(destination);
        }
        result
    }
}

/// Copies a regular file within `limit` bytes, checking cancellation and the deadline while
/// copying.
#[cfg(feature = "backends")]
pub(crate) fn copy_checked(
    source: &Path,
    destination: &Path,
    limit: u64,
    context: &JobContext,
) -> Result<u64> {
    let mut reader = File::open(source)?;
    if !reader.metadata()?.is_file() {
        return Err(Error::InvalidInput("not a regular file".into()));
    }
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    let mut buffer = [0; 65536];
    let mut total = 0u64;
    loop {
        context.check()?;
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        if total > limit {
            return Err(Error::Limit("copy bytes".into()));
        }
        writer.write_all(&buffer[..count])?;
    }
    Ok(total)
}
