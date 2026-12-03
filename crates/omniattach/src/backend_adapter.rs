// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Integration targets the omniattach-backends 0.1 API from the preceding delivery.
//! Sibling sources are required to compile/test this optional module.
use crate::*;
use omniattach_backends::{Backend, BackendContext, Runner};
use std::{path::PathBuf, sync::Arc};

/// Runs an external backend as a facade converter.
pub struct ExternalAdapter<B> {
    /// The backend.
    backend: B,
    /// Runs its processes.
    runner: Arc<dyn Runner>,
}

impl<B> ExternalAdapter<B> {
    /// Wraps a backend whose tools run through `runner`, usually
    /// [`omniattach_backends::ProcessRunner`].
    pub fn new(backend: B, runner: Arc<dyn Runner>) -> Self {
        Self { backend, runner }
    }
}

impl<B: Backend + 'static> Converter for ExternalAdapter<B> {
    /// Runs the backend on the staged input with the job's timeout, cancellation and limits,
    /// and turns its bundle into facade data. Needs external execution to be allowed; options
    /// are not accepted.
    fn convert(
        &self,
        input: &StagedInput,
        request: &ConversionRequest,
        job: &JobContext,
    ) -> Result<ConversionData> {
        job.check()?;
        if !job.policy().allow_external {
            return Err(Error::ExternalDisabled);
        }
        if request.options != serde_json::json!({}) && request.options != serde_json::Value::Null {
            return Err(Error::Configuration("external adapter options belong in its configured backend instance, not request.options".into()));
        }
        let mut context = BackendContext::new(self.runner.as_ref());
        context.run_options.cancellation = job.cancellation().clone();
        if let Some(remaining) = job.remaining() {
            context.run_options.timeout = context.run_options.timeout.min(remaining);
        }
        context.limits.input_bytes = job.policy().max_input_bytes;
        context.limits.artifact_bytes = job.policy().max_export_bytes;
        context.limits.artifact_count = job.policy().max_export_files;
        context.scratch_parent = job.policy().scratch_parent.clone();
        let converted = self.backend.convert(&input.path, &context)?;
        job.check()?;
        if converted.manifest.assets.len() > job.policy().max_export_files {
            return Err(Error::Limit("backend artifact count".into()));
        }
        let mut data = ConversionData::default();
        for text in &converted.manifest.text {
            data.text.push(TextFragment {
                text: text.text.clone(),
                location: serde_json::to_value(&text.location)?,
            });
        }
        for warning in &converted.manifest.diagnostics {
            data.warn(&warning.code, &warning.message);
        }
        let mut remaining = job.policy().max_export_bytes;
        for (index, artifact) in converted.manifest.assets.iter().enumerate() {
            job.check()?;
            let source = converted.asset_path(index)?;
            let safe_extension = source
                .extension()
                .and_then(|s| s.to_str())
                .filter(|s| s.len() <= 16 && s.bytes().all(|c| c.is_ascii_alphanumeric()));
            let name = safe_extension
                .map(|e| format!("backend-{index:06}.{e}"))
                .unwrap_or_else(|| format!("backend-{index:06}"));
            let bytes = crate::bundle::copy_checked(
                &source,
                &input.output_dir.join(&name),
                remaining,
                job,
            )?;
            remaining -= bytes;
            data.artifacts.push(
                PendingArtifact::new(&name, &artifact.media_type)
                    .located(serde_json::to_value(&artifact.location)?),
            );
        }
        data = data.payload("omniattach-backends/0.1", &converted.manifest)?;
        data.warn("BACKEND_SOURCE_IS_STAGED","Facade source identity refers to the original request; nested backend source.name identifies the staged copy");
        data.warn("BACKEND_ASSET_PATHS_REMAPPED","Nested backend manifest paths describe the original backend bundle and are not export paths; use facade artifacts in matching index order");
        // The backend bundle may now drop; copies in input.output_dir remain owned by facade result.
        Ok(data)
    }
}

impl OmniAttachBuilder {
    /// Adds routes for installed local tools: Poppler, Tesseract, FFmpeg, ffprobe and
    /// LibreOffice. No tool is probed or started. Transcription is separate
    /// ([`Self::whisper_cpp`]) because it needs a model.
    pub fn external_tools(self) -> Self {
        use omniattach_backends::{
            FfmpegAudio, FfmpegFrames, Ffprobe, LibreOffice, OfficeFormat, Poppler, Tesseract,
        };
        self.add(|setup| {
            let route = |id: &str, formats: Vec<Format>, goal: Goal| {
                Route::new(id, formats, vec![goal], ExecutionKind::External)
            };
            /// The backend as a converter running through the builder's runner.
            fn adapter<B: Backend + 'static>(
                backend: B,
                runner: &Arc<dyn Runner>,
            ) -> Arc<dyn Converter> {
                Arc::new(ExternalAdapter::new(backend, runner.clone()))
            }
            let r = &setup.runner;
            Ok(vec![
                (
                    route("poppler", vec![Format::Pdf], Goal::Extract),
                    adapter(Poppler::default(), r),
                ),
                (
                    route("tesseract", vec![Format::Image], Goal::Ocr),
                    adapter(Tesseract::default(), r),
                ),
                (
                    route(
                        "ffmpeg-audio",
                        vec![Format::Audio, Format::Video],
                        Goal::Normalize,
                    ),
                    adapter(FfmpegAudio::default(), r),
                ),
                (
                    route("ffmpeg-frames", vec![Format::Video], Goal::VideoFrames),
                    adapter(FfmpegFrames::default(), r),
                ),
                (
                    route(
                        "ffprobe",
                        vec![Format::Audio, Format::Video],
                        Goal::MediaProbe,
                    ),
                    adapter(Ffprobe::default(), r),
                ),
                (
                    route(
                        "office-to-docx",
                        vec![Format::Doc, Format::Rtf],
                        Goal::Normalize,
                    ),
                    adapter(LibreOffice::new(OfficeFormat::Docx), r),
                ),
                (
                    route("office-to-pptx", vec![Format::Ppt], Goal::Normalize),
                    adapter(LibreOffice::new(OfficeFormat::Pptx), r),
                ),
                (
                    route("office-to-xlsx", vec![Format::Xls], Goal::Normalize),
                    adapter(LibreOffice::new(OfficeFormat::Xlsx), r),
                ),
            ])
        })
    }

    /// Adds a transcription route for audio and video using whisper.cpp with `model` and
    /// `language`.
    pub fn whisper_cpp(self, model: impl Into<PathBuf>, language: impl Into<String>) -> Self {
        let mut backend = omniattach_backends::WhisperCpp::new(model);
        backend.language = language.into();
        self.add(move |setup| {
            Ok(vec![(
                Route::new(
                    "whisper-cpp",
                    vec![Format::Audio, Format::Video],
                    vec![Goal::Transcribe],
                    ExecutionKind::External,
                ),
                Arc::new(ExternalAdapter::new(backend, setup.runner.clone())),
            )])
        })
    }
}

#[cfg(feature = "documents")]
impl OmniAttachBuilder {
    /// Adds legacy Office extraction: LibreOffice converts `.doc`, `.rtf` and `.ppt` to OOXML,
    /// then the document readers extract it. Registration does not probe LibreOffice.
    pub fn legacy_office(self) -> Self {
        use crate::documents_defaults::DocumentConverter;
        use omniattach_backends::{LibreOffice, OfficeFormat};
        self.add(|setup| {
            let goals = vec![Goal::Extract, Goal::Markdown, Goal::Tables];
            let pipeline = |target: OfficeFormat, format: Format| -> Arc<dyn Converter> {
                Arc::new(ArtifactPipeline::new(
                    ExternalAdapter::new(LibreOffice::new(target), setup.runner.clone()),
                    DocumentConverter::new(setup),
                    Goal::Normalize,
                    format,
                ))
            };
            Ok(vec![
                (
                    Route::new(
                        "legacy-doc-rtf",
                        vec![Format::Doc, Format::Rtf],
                        goals.clone(),
                        ExecutionKind::External,
                    )
                    .with_description("LibreOffice .doc/.rtf to DOCX, then omniattach-documents"),
                    pipeline(OfficeFormat::Docx, Format::Docx),
                ),
                (
                    Route::new(
                        "legacy-ppt",
                        vec![Format::Ppt],
                        goals,
                        ExecutionKind::External,
                    )
                    .with_description("LibreOffice .ppt to PPTX, then omniattach-documents"),
                    pipeline(OfficeFormat::Pptx, Format::Pptx),
                ),
            ])
        })
    }
}
