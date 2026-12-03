// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Speech-to-text with whisper.cpp: audio is first extracted with ffmpeg, then transcribed with
//! a local model file.

use crate::backends::{
    ArtifactBundle, AssetKind, Backend, BackendContext, Capability, FfmpegAudio, Location,
    Manifest, Result, Tool, TranscriptFormat, parse_transcript, workspace::JobWorkspace,
};
use std::path::{Path, PathBuf};

/// Audio transcription with whisper.cpp.
#[derive(Debug, Clone)]
pub struct WhisperCpp {
    /// The whisper.cpp program and its environment.
    pub tool: Tool,
    /// Converts the input to the audio format whisper.cpp reads.
    pub audio: FfmpegAudio,
    /// Path of the Whisper model file.
    pub model: PathBuf,
    /// Spoken language code, or `auto`.
    pub language: String,
    /// Keep the converted audio file as an asset.
    pub keep_audio: bool,
}

impl WhisperCpp {
    /// whisper-cli from PATH with the given model file and automatic language detection.
    pub fn new(model: impl Into<PathBuf>) -> Self {
        Self {
            tool: Tool::new("whisper-cli"),
            audio: FfmpegAudio::default(),
            model: model.into(),
            language: "auto".into(),
            keep_audio: false,
        }
    }
}

impl Backend for WhisperCpp {
    /// The backend id, `whisper-cpp`.
    fn id(&self) -> &str {
        "whisper-cpp"
    }

    /// whisper.cpp transcribes audio.
    fn capability(&self) -> Capability {
        Capability::Transcription
    }

    /// Extracts the audio track as 16 kHz WAV, runs whisper-cli with JSON output and parses the
    /// timed segments.
    fn convert(&self, source: &Path, ctx: &BackendContext<'_>) -> Result<ArtifactBundle> {
        let model = self.model.canonicalize()?;
        if !model.is_file() {
            return Err(crate::Error::InvalidInput("model is not a file".into()));
        }
        let ws = JobWorkspace::new(source, ctx.scratch_parent.as_deref(), &ctx.limits)?;
        let mut manifest = Manifest::new(self.id(), ws.source.clone());
        self.audio.prepare(&ws, ctx, &mut manifest)?;
        let command = self
            .tool
            .command(ws.root())
            .args([
                "-f",
                "audio.wav",
                "--output-json",
                "--output-file",
                "transcript",
                "-l",
                &self.language,
                "-m",
            ])
            .arg(model);
        ctx.run(&command, &mut manifest)?;
        manifest.text = parse_transcript(
            &ws.read("transcript.json", &ctx.limits)?,
            TranscriptFormat::WhisperCpp,
        )?;
        manifest.assets.push(ws.asset(
            "transcript.json",
            "application/json",
            AssetKind::Attachment,
            Location::default(),
            &ctx.limits,
        )?);
        if self.keep_audio {
            manifest.assets.push(ws.asset(
                "audio.wav",
                "audio/wav",
                AssetKind::Audio,
                Location::default(),
                &ctx.limits,
            )?);
        }
        if manifest.text.is_empty() {
            manifest.warn(
                "NO_SPEECH",
                "No nonempty timestamped speech segments returned",
            );
        }
        manifest.metadata = serde_json::json!({"language_requested":self.language, "timestamp_origin":"normalized_audio_start", "model_path":self.model.to_string_lossy()});
        ws.finish(manifest, &ctx.limits)
    }
}
