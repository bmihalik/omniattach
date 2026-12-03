// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! User-defined backends: wrap any command-line tool by declaring how it is called and where
//! its Markdown or transcript output appears.

use crate::backends::{
    ArtifactBundle, AssetKind, Backend, BackendContext, Capability, Error, Location, Manifest,
    Result, TextKind, TextUnit, Tool, TranscriptFormat, parse_transcript, workspace::JobWorkspace,
};
use std::{ffi::OsString, path::Path};

/// Where a custom command writes its result and what kind of result it is.
#[derive(Debug, Clone)]
pub enum CustomOutput {
    /// Markdown on standard output.
    MarkdownStdout,
    /// Markdown in a file.
    MarkdownFile {
        /// Path of the file, relative to the work directory.
        path: String,
    },
    /// A transcript on standard output.
    TranscriptStdout {
        /// Format of the transcript.
        format: TranscriptFormat,
    },
    /// A transcript in a file.
    TranscriptFile {
        /// Path of the file, relative to the work directory.
        path: String,
        /// Format of the transcript.
        format: TranscriptFormat,
    },
    /// Any file.
    File {
        /// Path of the file, relative to the work directory.
        path: String,
        /// Media type of the file.
        media_type: String,
    },
}

/// Explicit wrapper contract; no assumptions about changing third-party CLI layouts.
#[derive(Debug, Clone)]
pub struct CustomBackend {
    /// Backend name.
    pub name: String,
    /// The program and its environment.
    pub tool: Tool,
    /// Exact-token substitutions only: {input}, {output_dir}, {work_dir}.
    pub args: Vec<String>,
    /// Where the result is written.
    pub output: CustomOutput,
}

impl Backend for CustomBackend {
    /// The name given to this backend.
    fn id(&self) -> &str {
        &self.name
    }

    /// Transcription for transcript outputs, Markdown conversion otherwise.
    fn capability(&self) -> Capability {
        match self.output {
            CustomOutput::TranscriptStdout { .. } | CustomOutput::TranscriptFile { .. } => {
                Capability::Transcription
            }
            CustomOutput::File { .. } => Capability::FileConversion,
            _ => Capability::MarkdownConversion,
        }
    }

    /// Runs the configured command in a workspace and reads its output (stdout or a file) as
    /// Markdown or a transcript.
    fn convert(&self, source: &Path, ctx: &BackendContext<'_>) -> Result<ArtifactBundle> {
        let ws = JobWorkspace::new(source, ctx.scratch_parent.as_deref(), &ctx.limits)?;
        std::fs::create_dir(ws.root().join("out"))?;
        let mut manifest = Manifest::new(self.id(), ws.source.clone());
        let mut command = self.tool.command(ws.root());
        for arg in &self.args {
            let value = match arg.as_str() {
                "{input}" => ws.input.as_os_str().to_owned(),
                "{output_dir}" => ws.root().join("out").into_os_string(),
                "{work_dir}" => ws.root().as_os_str().to_owned(),
                _ => OsString::from(arg),
            };
            command.args.push(value);
        }
        let output = ctx.run(&command, &mut manifest)?;
        match &self.output {
            CustomOutput::MarkdownStdout => add_markdown(&mut manifest, output.stdout_text()?)?,
            CustomOutput::MarkdownFile { path } => {
                let bytes = ws.read(path, &ctx.limits)?;
                add_markdown(
                    &mut manifest,
                    std::str::from_utf8(&bytes).map_err(|e| Error::InvalidOutput(e.to_string()))?,
                )?;
                manifest.assets.push(ws.asset(
                    path,
                    "text/markdown",
                    AssetKind::Attachment,
                    Location::default(),
                    &ctx.limits,
                )?);
            }
            CustomOutput::TranscriptStdout { format } => {
                manifest.text = parse_transcript(&output.stdout, *format)?
            }
            CustomOutput::TranscriptFile { path, format } => {
                manifest.text = parse_transcript(&ws.read(path, &ctx.limits)?, *format)?;
                manifest.assets.push(ws.asset(
                    path,
                    "application/json",
                    AssetKind::Attachment,
                    Location::default(),
                    &ctx.limits,
                )?);
            }
            CustomOutput::File { path, media_type } => manifest.assets.push(ws.asset(
                path,
                media_type,
                AssetKind::Attachment,
                Location::default(),
                &ctx.limits,
            )?),
        }
        manifest.warn("EXPLICIT_CUSTOM_CONTRACT", "Custom command configuration is trusted code; only declared output is retained, relative Markdown images are not copied automatically");
        ws.finish(manifest, &ctx.limits)
    }
}

/// Adds non-empty Markdown output as the document's text unit.
fn add_markdown(manifest: &mut Manifest, text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(Error::InvalidOutput("empty Markdown output".into()));
    }
    manifest.text.push(TextUnit {
        kind: TextKind::Markdown,
        text: text.into(),
        location: Location::default(),
        confidence: None,
    });
    manifest.warn(
        "NO_SOURCE_LAYOUT",
        "Generated Markdown does not provide authoritative original page or region provenance",
    );
    Ok(())
}
