// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The backend trait, the context passed to backend runs, the backend registry and the `Tool`
//! description of an external program.

use crate::backends::{
    ArtifactBundle, CommandSpec, Error, Invocation, Limits, Manifest, ProcessOutput, Result,
    RunOptions, Runner,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// What a backend needs for one run: the process runner, limits and scratch location.
pub struct BackendContext<'a> {
    /// Runs external processes.
    pub runner: &'a dyn Runner,
    /// Time and output limits for processes.
    pub run_options: RunOptions,
    /// Size limits for input and output files.
    pub limits: Limits,
    /// Directory for temporary workspaces, or the system default.
    pub scratch_parent: Option<PathBuf>,
    /// How many bytes of standard error to keep in diagnostics.
    pub diagnostic_tail_bytes: usize,
}

impl<'a> BackendContext<'a> {
    /// A context with default run options and limits that runs commands through `runner`.
    pub fn new(runner: &'a dyn Runner) -> Self {
        Self {
            runner,
            run_options: RunOptions::default(),
            limits: Limits::default(),
            scratch_parent: None,
            diagnostic_tail_bytes: 4096,
        }
    }

    /// Runs a command and records the invocation (program, duration, exit status) in the
    /// manifest.
    pub(crate) fn run(&self, spec: &CommandSpec, manifest: &mut Manifest) -> Result<ProcessOutput> {
        let output = self.runner.run(spec, &self.run_options)?;
        manifest.invocations.push(Invocation {
            program: spec.program.to_string_lossy().into_owned(),
            elapsed_ms: output.elapsed.as_millis().min(u64::MAX as u128) as u64,
            stdout_bytes: output.stdout.len(),
            stderr_bytes: output.stderr.len(),
            stderr_tail: crate::backends::process::tail(&output.stderr, self.diagnostic_tail_bytes),
        });
        Ok(output)
    }
}

/// What a backend can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Extract text from PDF files.
    PdfText,
    /// Recognize text in images.
    Ocr,
    /// Convert office files.
    OfficeConversion,
    /// Extract audio.
    Audio,
    /// Transcribe speech.
    Transcription,
    /// Extract video frames.
    VideoFrames,
    /// Read media file details.
    MediaProbe,
    /// Convert files to Markdown.
    MarkdownConversion,
    /// Convert files to another format.
    FileConversion,
}

/// Backend-specific configuration is held by the concrete backend instance.
pub trait Backend: Send + Sync {
    /// Unique backend id.
    fn id(&self) -> &str;

    /// What the backend produces.
    fn capability(&self) -> Capability;

    /// Converts the source file and returns the result bundle.
    fn convert(&self, source: &Path, context: &BackendContext<'_>) -> Result<ArtifactBundle>;
}

/// The registered backends, by name.
#[derive(Default)]
pub struct Registry {
    /// Backends by name.
    backends: BTreeMap<String, Box<dyn Backend>>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a backend; ids must be unique.
    pub fn register(&mut self, backend: impl Backend + 'static) -> Result<()> {
        if self.backends.contains_key(backend.id()) {
            return Err(Error::Configuration(format!(
                "duplicate backend {}",
                backend.id()
            )));
        }
        self.backends.insert(backend.id().into(), Box::new(backend));
        Ok(())
    }

    /// Every registered backend id with its capability.
    pub fn capabilities(&self) -> Vec<(&str, Capability)> {
        self.backends
            .values()
            .map(|b| (b.id(), b.capability()))
            .collect()
    }

    /// Explicit selection only. Failures never silently invoke another backend.
    pub fn convert(
        &self,
        id: &str,
        source: impl AsRef<Path>,
        context: &BackendContext<'_>,
    ) -> Result<ArtifactBundle> {
        self.backends
            .get(id)
            .ok_or_else(|| Error::UnknownBackend(id.into()))?
            .convert(source.as_ref(), context)
    }
}

/// An external program and the environment it runs with.
#[derive(Debug, Clone)]
pub struct Tool {
    /// Path of the program.
    pub program: PathBuf,
    /// Extra environment variables.
    pub env: BTreeMap<std::ffi::OsString, std::ffi::OsString>,
}

impl Tool {
    /// A tool started by program name or path, with no extra environment.
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            env: BTreeMap::new(),
        }
    }

    /// A command spec for this tool running in `cwd`, with the tool's environment.
    pub fn command(&self, cwd: &Path) -> CommandSpec {
        let mut spec = CommandSpec::new(&self.program, cwd);
        spec.env = self.env.clone();
        spec
    }

    /// Probe explicitly: tool availability is never checked by loading/registering a backend.
    pub fn probe(&self, args: &[&str], context: &BackendContext<'_>) -> Result<ProcessOutput> {
        let temp = tempfile::tempdir()?;
        context.runner.run(
            &self.command(temp.path()).args(args.iter().copied()),
            &context.run_options,
        )
    }
}
