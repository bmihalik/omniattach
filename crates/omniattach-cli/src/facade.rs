// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Targets the omniattach facade public API.
//! This module is compiled by the real workspace, not by the no-sibling verification harness.
use crate::{CliError, Result, Runtime, args::ProgressMode, service::*};
use omniattach::{ConversionRequest, FacadeContext, Format, Goal, NdjsonProgress, OmniAttach};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

/// Route IDs that require a working LibreOffice install.
const LEGACY_ROUTES: [&str; 2] = ["legacy-doc-rtf", "legacy-ppt"];

/// The CLI engine built on the conversion facade.
pub struct FacadeEngine {
    /// The conversion engine with its routes.
    engine: OmniAttach,
    /// Policy and progress settings shared by all requests.
    base_context: FacadeContext,
    /// True when the legacy Office routes are registered, so LibreOffice is checked before
    /// staging.
    legacy_routes: bool,
}

impl FacadeEngine {
    /// Builds the facade engine for the CLI: document defaults, and with `--external-backends`
    /// the external routes, whisper.cpp and the equation worker from the environment.
    pub fn new(config: &EngineConfig) -> Result<Self> {
        let equation_config = std::env::var_os("OMNIATTACH_PDF_EQUATION_WORKER_CONFIG");
        if equation_config.is_some() && !config.external_backends {
            return Err(CliError::usage(
                "equation worker registration requires --external-backends",
            ));
        }
        #[cfg(not(feature = "documents"))]
        if equation_config.is_some() {
            return Err(CliError::unsupported(
                "equation worker requires documents and backends features",
            ));
        }
        #[allow(unused_mut)]
        let mut builder = OmniAttach::builder()
            .with_portable_defaults()
            .map_err(map_error)?;
        // With a worker config, PDF conversion can also recognize equation
        // images (the `pdf_image_equations` option).
        #[cfg(all(feature = "documents", feature = "backends"))]
        let worker = match &equation_config {
            Some(path) if config.external_backends => Some(
                omniattach::pdf_equations_adapter::EquationWorkerConfig::from_file(
                    std::path::PathBuf::from(path),
                )
                .map_err(|e| map_error(e.into()))?,
            ),
            _ => None,
        };
        #[cfg(feature = "documents")]
        {
            #[cfg(feature = "backends")]
            {
                builder = match &worker {
                    Some(w) => builder.with_document_defaults_and_formula_worker(w.clone()),
                    None => builder.with_document_defaults(),
                }
                .map_err(map_error)?;
            }
            #[cfg(not(feature = "backends"))]
            {
                builder = builder.with_document_defaults().map_err(map_error)?;
            }
            builder = builder.with_pdf_image_projection().map_err(map_error)?;
        }
        #[allow(unused_mut)]
        let mut legacy_routes = false;
        if config.external_backends {
            #[cfg(feature = "backends")]
            {
                builder = builder.with_external_defaults().map_err(map_error)?;
                #[cfg(feature = "documents")]
                {
                    builder = builder.with_legacy_office_pipelines().map_err(map_error)?;
                    legacy_routes = true;
                    if let Some(worker) = worker {
                        builder = builder
                            .with_pdf_equation_worker(worker)
                            .map_err(map_error)?;
                    }
                }
                if let Some(model) = &config.whisper_model {
                    builder = builder
                        .with_whisper_cpp(model, &config.language)
                        .map_err(map_error)?;
                }
            }
            #[cfg(not(feature = "backends"))]
            {
                return Err(CliError::unsupported(
                    "--external-backends requires the backends Cargo feature",
                ));
            }
        }
        Ok(Self {
            engine: builder.build(),
            base_context: FacadeContext::default(),
            legacy_routes,
        })
    }

    /// Embed a real preconfigured engine, e.g. register the actual document extractor.
    pub fn from_engine(engine: OmniAttach) -> Self {
        Self {
            engine,
            base_context: FacadeContext::default(),
            legacy_routes: false,
        }
    }

    /// A runtime whose cancellation also cancels running conversions.
    pub fn runtime(&self) -> Runtime {
        let cancellation = self.base_context.cancellation.clone();
        Runtime::with_cancel_callback(move || cancellation.cancel())
    }

    /// The facade context of one request: permissions, size limits, timeout and progress
    /// output.
    fn context(&self, request: &EngineRequest, progress: ProgressMode) -> FacadeContext {
        let mut context = self.base_context.clone();
        context.policy.allow_external = request.allow_external;
        context.policy.max_input_bytes = request.max_input_bytes;
        context.policy.max_export_bytes = request.max_export_bytes;
        context.policy.max_export_files = request.max_export_files;
        context.policy.timeout = request.timeout_ms.map(Duration::from_millis);
        context.policy.scratch_parent = request.scratch_parent.clone();
        if progress == ProgressMode::Ndjson {
            context = context.with_progress(NdjsonProgress);
        }
        context
    }

    /// Probes LibreOffice only for permitted legacy Office requests before staging.
    fn ensure_legacy_tooling(&self, input: &EngineRequest) -> Result<()> {
        if !self.legacy_routes || !input.allow_external || !legacy_selected(input)? {
            return Ok(());
        }
        probe_libreoffice()
    }
}

/// True when the request uses a legacy Office route (DOC, RTF, PPT through LibreOffice).
fn legacy_selected(input: &EngineRequest) -> Result<bool> {
    if let Some(route) = &input.route {
        return Ok(LEGACY_ROUTES.contains(&route.as_str()));
    }
    let format = match input.format.as_deref() {
        Some("doc" | "rtf" | "ppt") => return Ok(true),
        Some(_) => return Ok(false),
        None => omniattach::detect(&input.input).map_err(map_error)?.format,
    };
    Ok(matches!(format, Format::Doc | Format::Rtf | Format::Ppt))
}

/// Checks that LibreOffice runs, so a missing install gives TOOL_UNAVAILABLE instead of a later
/// failure.
#[cfg(feature = "backends")]
fn probe_libreoffice() -> Result<()> {
    let runner = omniattach::backends::ProcessRunner;
    let context = omniattach::backends::BackendContext::new(&runner);
    omniattach::backends::Tool::new("libreoffice").probe(&["--version"], &context).map(|_| ()).map_err(|e| {
        CliError::new("TOOL_UNAVAILABLE", format!("LibreOffice is required for .doc, .rtf and .ppt conversion but did not run: {e}"), 8)
    })
}

/// Without the backends feature there is nothing to check.
#[cfg(not(feature = "backends"))]
fn probe_libreoffice() -> Result<()> {
    Ok(())
}

/// Turns CLI request arguments into a facade conversion request (goal, format, route, options).
fn request(input: &EngineRequest) -> Result<ConversionRequest> {
    let goal = match input.goal.as_str() {
        "extract" => Goal::Extract,
        "markdown" => Goal::Markdown,
        "tables" => Goal::Tables,
        "pdf-layout" => Goal::PdfLayout,
        "pdf-scientific" => Goal::PdfScientific,
        "ocr" => Goal::Ocr,
        "transcribe" => Goal::Transcribe,
        "video-frames" => Goal::VideoFrames,
        "media-probe" => Goal::MediaProbe,
        "normalize" => Goal::Normalize,
        custom if custom.starts_with("custom:") => Goal::Custom(custom[7..].into()),
        other => return Err(CliError::usage(format!("unknown goal {other}"))),
    };
    let mut converted =
        ConversionRequest::new(&input.input, goal).with_options(input.options.clone());
    if let Some(format) = &input.format {
        let format = match format.as_str() {
            "text" => Format::Text,
            "markdown" => Format::Markdown,
            "html" => Format::Html,
            "xml" => Format::Xml,
            "csv" => Format::Csv,
            "tsv" => Format::Tsv,
            "json" => Format::Json,
            "json-lines" | "json_lines" => Format::JsonLines,
            "pdf" => Format::Pdf,
            "docx" => Format::Docx,
            "pptx" => Format::Pptx,
            "xlsx" => Format::Xlsx,
            "odt" => Format::Odt,
            "odp" => Format::Odp,
            "ods" => Format::Ods,
            "epub" => Format::Epub,
            "mobi" => Format::Mobi,
            "azw3" => Format::Azw3,
            "doc" => Format::Doc,
            "ppt" => Format::Ppt,
            "xls" => Format::Xls,
            "rtf" => Format::Rtf,
            "audio" => Format::Audio,
            "video" => Format::Video,
            "image" => Format::Image,
            "zip" => Format::Zip,
            other => return Err(CliError::usage(format!("unknown format {other}"))),
        };
        converted = converted.with_format(format);
    }
    if let Some(route) = &input.route {
        converted = converted.with_route(route);
    }
    Ok(converted)
}

impl Engine for FacadeEngine {
    /// The registered routes and conversion facts.
    fn capabilities(&self) -> Result<Value> {
        Ok(
            json!({"routes":self.engine.capabilities(),"conversion_enabled":true,"installed_tools_probed":false,"documents_auto_registered":cfg!(feature = "documents")}),
        )
    }

    /// The route and detection the conversion would use, without running it.
    fn plan(&self, input: &EngineRequest) -> Result<Value> {
        self.ensure_legacy_tooling(input)?;
        let plan = self
            .engine
            .plan(&request(input)?, &self.context(input, ProgressMode::None))
            .map_err(map_error)?;
        Ok(serde_json::to_value(plan)?)
    }

    /// Converts the input, exports the bundle into the new output directory and returns the
    /// manifest.
    fn convert(
        &self,
        input: &EngineRequest,
        output: &Path,
        progress: ProgressMode,
    ) -> Result<ConversionOutcome> {
        self.ensure_legacy_tooling(input)?;
        let context = self.context(input, progress);
        let bundle = self
            .engine
            .convert(&request(input)?, &context)
            .map_err(map_error)?;
        bundle.export(output).map_err(map_error)?;
        let manifest = serde_json::to_value(bundle.manifest())?;
        let text = bundle.plain_text();
        Ok(ConversionOutcome { manifest, text })
    }
}

/// The CLI error code and exit code for a facade error.
pub fn map_error(error: omniattach::Error) -> CliError {
    use omniattach::Error as E;
    let (code, exit) = match &error {
        E::Configuration(_) => ("INVALID_ARGUMENT", 2),
        E::UnknownFormat | E::NoRoute { .. } | E::UnknownRoute(_) => ("NO_ROUTE", 4),
        E::AmbiguousRoute(_) => ("AMBIGUOUS_ROUTE", 4),
        E::RouteMismatch { .. } => ("ROUTE_MISMATCH", 4),
        E::ExternalDisabled => ("EXTERNAL_DISABLED", 5),
        E::Cancelled => ("CANCELLED", 130),
        E::Deadline => ("TIMEOUT", 124),
        E::Limit(_) => ("LIMIT_EXCEEDED", 6),
        #[cfg(feature = "documents")]
        E::Document(omniattach::documents::Error::LimitExceeded(message)) => {
            return CliError::limit(format!("resource limit exceeded: {message}"));
        }
        E::Io(_) => ("IO_ERROR", 3),
        E::InvalidInput(_) => ("INVALID_INPUT", 3),
        E::Json(_) | E::InvalidOutput(_) | E::Converter { .. } => ("CONVERSION_FAILED", 1),
        #[allow(unreachable_patterns)]
        _ => ("CONVERSION_FAILED", 1),
    };
    CliError::new(code, error.to_string(), exit)
}
