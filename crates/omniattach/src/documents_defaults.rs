// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Document routes backed by omniattach-documents.
use crate::*;
use omniattach_documents::{Format as DocFormat, Limits, Options, PdfTableJoin};

/// The built-in document converter for all document routes.
pub(crate) struct DocumentConverter {
    /// Runs the OCR and equation worker processes.
    #[cfg(feature = "backends")]
    runner: std::sync::Arc<dyn omniattach_backends::Runner>,
    /// Formula worker for the `pdf_image_equations` option.
    #[cfg(feature = "backends")]
    formula: Option<omniattach_backends::FormulaWorkerConfig>,
}

impl DocumentConverter {
    /// A document converter running OCR tools as local processes.
    pub(crate) fn new() -> Self {
        Self {
            #[cfg(feature = "backends")]
            runner: std::sync::Arc::new(omniattach_backends::ProcessRunner),
            #[cfg(feature = "backends")]
            formula: None,
        }
    }

    /// A document converter running OCR tools through `runner`.
    #[cfg(feature = "backends")]
    pub(crate) fn with_runner(runner: std::sync::Arc<dyn omniattach_backends::Runner>) -> Self {
        Self {
            runner,
            formula: None,
        }
    }
}

/// Wraps a documents crate error.
fn document_error(error: omniattach_documents::Error) -> Error {
    Error::Document(error)
}

/// The documents crate format for a facade format, if it has one.
fn document_format(format: Format) -> Option<DocFormat> {
    Some(match format {
        Format::Docx => DocFormat::Docx,
        Format::Pptx => DocFormat::Pptx,
        Format::Odt => DocFormat::Odt,
        Format::Odp => DocFormat::Odp,
        Format::Xlsx | Format::Xls | Format::Ods => DocFormat::Workbook,
        Format::Xml => DocFormat::Xml,
        Format::Epub => DocFormat::Epub,
        Format::Mobi => DocFormat::Mobi,
        Format::Azw3 => DocFormat::Azw3,
        Format::Pdf => DocFormat::Pdf,
        Format::Html => DocFormat::Html,
        Format::Csv => DocFormat::Csv,
        Format::Tsv => DocFormat::Tsv,
        Format::Json => DocFormat::Json,
        Format::JsonLines => DocFormat::JsonLines,
        _ => return None,
    })
}

/// The document options of one request, after checking.
struct DocumentConfig {
    /// `ocr`: run OCR on pages without text.
    enabled: bool,
    /// `ocr_language`: Tesseract language code.
    language: String,
    /// `ocr_dpi`: resolution of the pages rendered for OCR.
    dpi: u32,
    /// `dehyphenate_max_tokens`: how far to look when joining hyphenated words.
    dehyphenate_max_tokens: usize,
    /// `limits`: size and count limits.
    limits: Limits,
    /// `pdf_tables`: extract PDF tables.
    pdf_tables: bool,
    /// `pdf_equations`: extract PDF equations.
    pdf_equations: bool,
    /// `pdf_inline_math`: include inline math.
    pdf_inline_math: bool,
    /// `pdf_image_equations`: recognize equation images with the worker.
    pdf_image_equations: bool,
    /// `pdf_table_join`: rules for joining tables across pages.
    pdf_table_join: PdfTableJoin,
    /// A `pdf_*` option was given (they apply only to PDF documents).
    pdf_set: bool,
    /// `xml_table`: the record/column mapping XML documents need.
    xml_table: Option<omniattach_documents::XmlTableSpec>,
}

/// `limits` request option: any subset of [`Limits`] except `input_bytes`
/// (set by the job policy, `--max-input-bytes`). Values must be positive.
pub(crate) fn parse_limits(value: &serde_json::Value) -> Result<Limits> {
    let map = value
        .as_object()
        .ok_or_else(|| Error::Configuration("limits option must be an object".into()))?;
    if map.contains_key("input_bytes") {
        return Err(Error::Configuration(
            "limits.input_bytes is set by the job policy (max_input_bytes)".into(),
        ));
    }
    if map.values().any(|v| v.as_u64().is_none_or(|n| n == 0)) {
        return Err(Error::Configuration(
            "limits values must be positive integers".into(),
        ));
    }
    serde_json::from_value(value.clone())
        .map_err(|e| Error::Configuration(format!("limits option: {e}")))
}

/// Reads the document route options (OCR, de-hyphenation, limits, PDF element switches, table
/// joining, XML mapping) and checks their types and ranges.
fn parse_document_options(options: &serde_json::Value) -> Result<DocumentConfig> {
    let mut cfg = DocumentConfig {
        enabled: false,
        language: "eng".into(),
        dpi: 300,
        dehyphenate_max_tokens: Options::default().dehyphenate_max_tokens,
        limits: Limits::default(),
        pdf_tables: true,
        pdf_equations: true,
        pdf_inline_math: true,
        pdf_image_equations: false,
        pdf_table_join: PdfTableJoin::default(),
        pdf_set: false,
        xml_table: None,
    };
    let mut language_or_dpi_set = false;
    match options {
        serde_json::Value::Null => Ok(cfg),
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                match key.as_str() {
                    "ocr" => cfg.enabled = value.as_bool().ok_or_else(|| Error::Configuration("ocr option must be a boolean".into()))?,
                    "ocr_language" => {
                        let lang = value.as_str().ok_or_else(|| Error::Configuration("ocr_language option must be a string".into()))?;
                        if lang.trim().is_empty() || !lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'+') { return Err(Error::Configuration("ocr_language must be a nonempty ASCII Tesseract language code".into())); }
                        cfg.language = lang.into(); language_or_dpi_set = true;
                    }
                    "ocr_dpi" => {
                        cfg.dpi = value.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|d| (72..=1200).contains(d)).ok_or_else(|| Error::Configuration("ocr_dpi option must be an integer in 72..=1200".into()))?; language_or_dpi_set = true;
                    }
                    "dehyphenate_max_tokens" => cfg.dehyphenate_max_tokens = value.as_u64().filter(|n| *n <= 64).and_then(|n| usize::try_from(n).ok()).ok_or_else(|| Error::Configuration("dehyphenate_max_tokens option must be an integer in 0..=64".into()))?,
                    "limits" => cfg.limits = parse_limits(value)?,
                    "pdf_tables" | "pdf_equations" | "pdf_inline_math" | "pdf_image_equations" => {
                        let on = value.as_bool().ok_or_else(|| Error::Configuration(format!("{key} option must be a boolean")))?;
                        match key.as_str() { "pdf_tables" => cfg.pdf_tables = on, "pdf_equations" => cfg.pdf_equations = on, "pdf_inline_math" => cfg.pdf_inline_math = on, _ => cfg.pdf_image_equations = on }
                        cfg.pdf_set = true;
                    }
                    "pdf_table_join" => {
                        if !value.is_object() {
                            return Err(Error::Configuration("pdf_table_join option must be an object".into()));
                        }
                        let join: PdfTableJoin = serde_json::from_value(value.clone()).map_err(|e| Error::Configuration(format!("pdf_table_join option: {e}")))?;
                        join.validate().map_err(|e| Error::Configuration(format!("pdf_table_join option: {e}")))?;
                        cfg.pdf_table_join = join;
                        cfg.pdf_set = true;
                    }
                    "xml_table" => {
                        if !value.is_object() {
                            return Err(Error::Configuration("xml_table option must be an object".into()));
                        }
                        let spec: omniattach_documents::XmlTableSpec = serde_json::from_value(value.clone()).map_err(|e| Error::Configuration(format!("xml_table option: {e}")))?;
                        if spec.record_path.trim().is_empty() || spec.columns.is_empty() {
                            return Err(Error::Configuration("xml_table option needs a record_path and at least one column".into()));
                        }
                        cfg.xml_table = Some(spec);
                    }
                    _ => return Err(Error::Configuration("document routes accept only ocr, ocr_language, ocr_dpi, dehyphenate_max_tokens, limits, pdf_tables, pdf_equations, pdf_inline_math, pdf_image_equations, pdf_table_join and xml_table".into())),
                }
            }
            if language_or_dpi_set && !cfg.enabled {
                return Err(Error::Configuration(
                    "ocr_language and ocr_dpi require ocr: true".into(),
                ));
            }
            Ok(cfg)
        }
        _ => Err(Error::Configuration(
            "document routes accept an options object or null".into(),
        )),
    }
}

impl Converter for DocumentConverter {
    /// Converts the staged input with omniattach-documents: sets up OCR and the formula worker
    /// when asked, runs the extractor and returns the document, Markdown and table artifacts.
    fn convert(
        &self,
        input: &StagedInput,
        request: &ConversionRequest,
        context: &JobContext,
    ) -> Result<ConversionData> {
        context.check()?;
        let ocr = parse_document_options(&request.options)?;
        if input.format == Format::Xml && ocr.xml_table.is_none() {
            return Err(Error::Configuration("XML needs an explicit column mapping; records are not guessed. Pass the xml_table option (CLI: --xml-mapping FILE)".into()));
        }
        if input.format != Format::Xml && ocr.xml_table.is_some() {
            return Err(Error::Configuration(
                "xml_table option applies only to XML documents".into(),
            ));
        }
        let format = document_format(input.format).ok_or_else(|| {
            Error::Configuration(format!("no document adapter for {:?}", input.format))
        })?;
        if ocr.enabled && format != DocFormat::Pdf {
            return Err(Error::Configuration(
                "ocr option applies only to PDF documents".into(),
            ));
        }
        if ocr.pdf_set && format != DocFormat::Pdf {
            return Err(Error::Configuration(
                "pdf_tables, pdf_equations, pdf_inline_math, pdf_image_equations and pdf_table_join apply only to PDF documents".into(),
            ));
        }
        #[cfg(feature = "backends")]
        let ocr_words: std::sync::Arc<
            std::sync::Mutex<Vec<omniattach_backends::TextUnit>>,
        > = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        #[cfg(feature = "backends")]
        let pdf_ocr_page = if ocr.enabled {
            let path = input.path.clone();
            let language = ocr.language.clone();
            let dpi = ocr.dpi;
            let words_out = ocr_words.clone();
            let runner = self.runner.clone();
            let job = context.clone();
            Some(omniattach_documents::PdfOcrPage(std::sync::Arc::new(
                move |page: u32| -> omniattach_documents::Result<
                    omniattach_documents::pdf_tables::ocr::PdfTableOcrPage,
                > {
                    use omniattach_documents::pdf_tables::ocr::{
                        GrayRaster, OcrWord, PdfTableOcrPage,
                    };
                    let fail = |e: String| omniattach_documents::Error::Parse(format!("OCR: {e}"));
                    job.check().map_err(|e| fail(e.to_string()))?;
                    let mut ctx = omniattach_backends::BackendContext::new(runner.as_ref());
                    ctx.run_options.cancellation = job.cancellation().clone();
                    if let Some(remaining) = job.remaining() {
                        ctx.run_options.timeout = ctx.run_options.timeout.min(remaining);
                    }
                    let ocr = omniattach_backends::PdfPageOcr::default()
                        .with_language(language.clone())
                        .with_dpi(dpi);
                    let pgm = ocr
                        .render_page_gray(&path, page, &ctx)
                        .map_err(|e| fail(e.to_string()))?;
                    let raster = GrayRaster::from_pnm(&pgm)?;
                    // Shading flattened and rules erased: OCR layout analysis
                    // then keeps table rows; the rules are found in `raster`.
                    let units = ocr
                        .recognize_image_words(&raster.for_ocr(f64::from(dpi)).to_pgm(), &ctx)
                        .map_err(|e| fail(e.to_string()))?;
                    job.check().map_err(|e| fail(e.to_string()))?;
                    let words = units
                        .iter()
                        .filter_map(|w| {
                            let b = w.location.bbox.as_ref()?;
                            Some(OcrWord {
                                text: w.text.clone(),
                                left: b.left,
                                top: b.top,
                                width: b.width,
                                height: b.height,
                                confidence: w.confidence,
                            })
                        })
                        .collect();
                    words_out.lock().expect("ocr words lock").extend(units);
                    Ok(PdfTableOcrPage {
                        page,
                        dpi: f64::from(dpi),
                        raster,
                        words,
                    })
                },
            )))
        } else {
            None
        };
        #[cfg(not(feature = "backends"))]
        let pdf_ocr_page = if ocr.enabled {
            return Err(Error::Configuration(
                "ocr option requires the backends feature".into(),
            ));
        } else {
            None
        };
        let pdf_formula = self.pdf_formula(&ocr, input, context)?;
        let options = Options {
            pdf_formula,
            limits: Limits {
                input_bytes: usize::try_from(context.policy().max_input_bytes)
                    .unwrap_or(usize::MAX),
                ..ocr.limits.clone()
            },
            pdf_ocr_page,
            dehyphenate_max_tokens: ocr.dehyphenate_max_tokens,
            pdf_tables: ocr.pdf_tables,
            pdf_equations: ocr.pdf_equations,
            pdf_inline_math: ocr.pdf_inline_math,
            pdf_table_join: ocr.pdf_table_join.clone(),
            xml_table: ocr.xml_table.clone(),
            ..Default::default()
        };
        let bytes = std::fs::read(&input.path)?;
        context.check()?;
        let document =
            omniattach_documents::extract_as(&input.source.name, &bytes, format, &options)
                .map_err(document_error)?;
        context.check()?;
        let ocr_pages: Vec<u32> = document
            .blocks
            .iter()
            .filter(|b| b.source.path.as_deref() == Some("ocr"))
            .filter_map(|b| b.source.page)
            .collect();
        let mut data = ConversionData::default().payload("omniattach-documents/0.1", &document)?;
        #[cfg(feature = "backends")]
        if !ocr_pages.is_empty() {
            let collected = ocr_words.lock().expect("ocr words lock").clone();
            data = data.payload("omniattach-backends/pdf-ocr/0.1",serde_json::json!({"language":ocr.language,"dpi":ocr.dpi,"confidence_scale":"tesseract_native_0_100","coordinates":"rasterized_page_pixels","words":collected}))?;
        }
        data.text.push(TextFragment {
            text: document.to_text(),
            location: serde_json::json!({"kind":"document_text","ocr_pages":ocr_pages}),
        });
        if !ocr_pages.is_empty() {
            data.warn("OCR_TEXT",format!("Text on pages {ocr_pages:?} was recognized by local Tesseract OCR and may contain recognition errors"));
        }
        std::fs::write(
            input.output_dir.join("document.json"),
            document.to_json().map_err(document_error)?,
        )?;
        data.artifacts
            .push(PendingArtifact::new("document.json", "application/json"));
        match request.goal {
            Goal::Markdown => {
                std::fs::write(input.output_dir.join("document.md"), document.to_markdown())?;
                data.artifacts
                    .push(PendingArtifact::new("document.md", "text/markdown"));
            }
            Goal::Tables => {
                for (index, table) in document.tables.iter().enumerate() {
                    let file = format!("table-{:04}.csv", index + 1);
                    let csv = table.to_csv().map_err(document_error)?;
                    std::fs::write(input.output_dir.join(&file), csv)?;
                    data.artifacts.push(
                        PendingArtifact::new(&file, "text/csv")
                            .located(serde_json::json!({"table_id":table.id,"name":table.name})),
                    );
                }
            }
            _ => {}
        }
        for diagnostic in &document.diagnostics {
            data.warn(diagnostic.code.clone(), diagnostic.message.clone());
        }
        context.check()?;
        Ok(data)
    }
}

impl DocumentConverter {
    /// The `pdf_image_equations` callback: the configured formula worker,
    /// run once per document on every equation image.
    #[cfg(feature = "backends")]
    fn pdf_formula(
        &self,
        cfg: &DocumentConfig,
        input: &StagedInput,
        context: &JobContext,
    ) -> Result<Option<omniattach_documents::PdfFormula>> {
        if !cfg.pdf_image_equations {
            return Ok(None);
        }
        let Some(config) = self.formula.clone() else {
            return Err(Error::Configuration(
                "pdf_image_equations needs a formula worker (OMNIATTACH_PDF_EQUATION_WORKER_CONFIG with --external-backends)".into(),
            ));
        };
        if !context.policy().allow_external {
            return Err(Error::ExternalDisabled);
        }
        let work_dir = input
            .path
            .parent()
            .ok_or_else(|| Error::InvalidInput("missing job directory".into()))?
            .to_path_buf();
        let runner = self.runner.clone();
        let job = context.clone();
        let staged = input.path.clone();
        let sha256 = input.source.sha256.clone();
        Ok(Some(omniattach_documents::PdfFormula(std::sync::Arc::new(
            move |images: &[omniattach_documents::PdfFormulaImage]| {
                let fail =
                    |m: String| omniattach_documents::Error::Parse(format!("formula worker: {m}"));
                job.check().map_err(|e| fail(e.to_string()))?;
                let dir = work_dir.join("formula-images");
                std::fs::create_dir_all(&dir).map_err(|e| fail(e.to_string()))?;
                let mut batch = Vec::new();
                for (k, image) in images.iter().enumerate() {
                    let ext = if image.media_type == "image/jpeg" {
                        "jpg"
                    } else {
                        "png"
                    };
                    let path = dir.join(format!("equation-{:04}.{ext}", k + 1));
                    std::fs::write(&path, &image.bytes).map_err(|e| fail(e.to_string()))?;
                    batch.push(omniattach_backends::FormulaImage {
                        id: format!("equation-{:04}", k + 1),
                        path,
                    });
                }
                let mut run = omniattach_backends::RunOptions {
                    cancellation: job.cancellation().clone(),
                    ..Default::default()
                };
                if let Some(left) = job.remaining() {
                    run.timeout = run.timeout.min(left);
                }
                let mut check = || {
                    job.check()
                        .map_err(|_| omniattach_backends::Error::Cancelled)
                };
                let output = omniattach_backends::run_formula_worker(
                    &config,
                    runner.as_ref(),
                    &work_dir,
                    &batch,
                    run,
                    &mut check,
                );
                let _ = std::fs::remove_dir_all(&dir);
                let output = output.map_err(|e| fail(e.to_string()))?;
                let mut check = || {
                    job.check()
                        .map_err(|_| omniattach_backends::Error::Cancelled)
                };
                if omniattach_backends::formula_worker::hash_file(&staged, &mut check)
                    .map_err(|e| fail(e.to_string()))?
                    != sha256
                {
                    return Err(fail("worker changed the staged input".into()));
                }
                Ok(batch
                    .iter()
                    .map(|b| {
                        output
                            .predictions
                            .get(&b.id)
                            .cloned()
                            .unwrap_or_else(|| Err("no result".into()))
                    })
                    .collect())
            },
        ))))
    }

    /// Image equations need the backends feature; without it the option is an error.
    #[cfg(not(feature = "backends"))]
    fn pdf_formula(
        &self,
        cfg: &DocumentConfig,
        _input: &StagedInput,
        _context: &JobContext,
    ) -> Result<Option<omniattach_documents::PdfFormula>> {
        if cfg.pdf_image_equations {
            return Err(Error::Configuration(
                "pdf_image_equations requires the backends feature".into(),
            ));
        }
        Ok(None)
    }
}

impl OmniAttachBuilder {
    /// Document routes whose PDF conversion can recognize equation images
    /// with `config` when a request sets `pdf_image_equations` (and the job
    /// allows external execution). Use instead of [`Self::with_document_defaults`].
    #[cfg(feature = "backends")]
    pub fn with_document_defaults_and_formula_worker(
        self,
        config: omniattach_backends::FormulaWorkerConfig,
    ) -> Result<Self> {
        config.validate()?;
        let mut converter = DocumentConverter::new();
        converter.formula = Some(config);
        self.with_document_converter(converter)
    }

    /// [`Self::with_document_defaults_and_formula_worker`] with an injected runner.
    #[cfg(feature = "backends")]
    pub fn with_document_defaults_and_formula_worker_runner(
        self,
        config: omniattach_backends::FormulaWorkerConfig,
        runner: std::sync::Arc<dyn omniattach_backends::Runner>,
    ) -> Result<Self> {
        config.validate()?;
        let mut converter = DocumentConverter::with_runner(runner);
        converter.formula = Some(config);
        self.with_document_converter(converter)
    }

    /// Adds the `documents` route with local OCR tools.
    pub fn with_document_defaults(self) -> Result<Self> {
        self.with_document_converter(DocumentConverter::new())
    }

    /// Adds the `documents` route, running OCR tools through `runner`.
    #[cfg(feature = "backends")]
    pub fn with_document_defaults_runner(
        self,
        runner: std::sync::Arc<dyn omniattach_backends::Runner>,
    ) -> Result<Self> {
        self.with_document_converter(DocumentConverter::with_runner(runner))
    }

    /// Registers `converter` as the `documents` route.
    fn with_document_converter(self, converter: DocumentConverter) -> Result<Self> {
        self.register(Route::new("documents",vec![Format::Docx,Format::Pptx,Format::Odt,Format::Odp,Format::Xlsx,Format::Xls,Format::Ods,Format::Epub,Format::Mobi,Format::Azw3,Format::Pdf,Format::Html,Format::Csv,Format::Tsv,Format::Json,Format::JsonLines,Format::Xml],vec![Goal::Extract,Goal::Markdown,Goal::Tables],ExecutionKind::InProcess).described("omniattach-documents: Office (DOCX, PPTX, XLSX, XLS), ODF, EPUB, MOBI, experimental AZW3, PDF, HTML, CSV, JSON; XML with the xml_table mapping option"),converter)
    }
}

#[cfg(test)]
mod option_tests {
    use super::*;
    use serde_json::json;

    /// The PDF element switches and table joining are read and checked.
    #[test]
    fn pdf_element_options() {
        let cfg = parse_document_options(&json!({})).unwrap();
        assert!(cfg.pdf_tables && cfg.pdf_equations && !cfg.pdf_set);
        let cfg = parse_document_options(&json!({
            "pdf_tables": false,
            "pdf_equations": false,
            "pdf_inline_math": false,
            "pdf_table_join": {"column_tolerance": 0.1, "split_rows": "never"}
        }))
        .unwrap();
        assert!(!cfg.pdf_tables && !cfg.pdf_equations && !cfg.pdf_inline_math && cfg.pdf_set);
        assert_eq!(cfg.pdf_table_join.column_tolerance, 0.1);
        assert_eq!(
            cfg.pdf_table_join.split_rows,
            omniattach_documents::SplitRows::Never
        );
        for bad in [
            json!({"pdf_tables": "no"}),
            json!({"pdf_equations": 1}),
            json!({"pdf_table_join": {"tolerance": 0.1}}),
            json!({"pdf_table_join": {"column_tolerance": -1.0}}),
            json!({"pdf_table_join": []}),
        ] {
            assert!(parse_document_options(&bad).is_err(), "{bad}");
        }
    }

    /// Defaults apply, valid values are accepted and zero disables de-hyphenation.
    #[test]
    fn document_option_defaults_valid_values_and_zero_disable() {
        assert_eq!(
            parse_document_options(&json!({}))
                .unwrap()
                .dehyphenate_max_tokens,
            6
        );
        assert_eq!(
            parse_document_options(&serde_json::Value::Null)
                .unwrap()
                .dehyphenate_max_tokens,
            6
        );
        for n in [0, 1, 6, 64] {
            let cfg = parse_document_options(&json!({"dehyphenate_max_tokens":n})).unwrap();
            assert_eq!(cfg.dehyphenate_max_tokens, n as usize);
            assert!(!cfg.enabled);
        }
        let cfg = parse_document_options(
            &json!({"ocr":true,"ocr_language":"eng+hun","ocr_dpi":300,"dehyphenate_max_tokens":0}),
        )
        .unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.dehyphenate_max_tokens, 0);
    }

    /// `limits` may set any subset, but not the input size and not zero or non-integers.
    #[test]
    fn limits_option_sets_a_subset_and_rejects_policy_and_bad_values() {
        let cfg =
            parse_document_options(&json!({"limits": {"pdf_form_invocations": 50000}})).unwrap();
        assert_eq!(cfg.limits.pdf_form_invocations, 50_000);
        assert_eq!(cfg.limits.cells, Limits::default().cells);
        for bad in [
            json!({"input_bytes": 5}),
            json!({"pdf_form_invocations": 0}),
            json!({"pdf_form_invocations": "5"}),
            json!({"pdf_forms": 5}),
            json!(5),
        ] {
            assert!(
                parse_document_options(&json!({ "limits": bad })).is_err(),
                "{bad}"
            );
        }
    }

    /// Wrong types, out-of-range values, unknown keys and OCR settings without `ocr` are
    /// errors.
    #[test]
    fn document_option_types_ranges_unknown_keys_and_ocr_rules() {
        for value in [
            json!(-1),
            json!(65),
            json!("6"),
            json!(true),
            json!(null),
            json!(1.5),
            json!(6.0),
        ] {
            assert!(parse_document_options(&json!({"dehyphenate_max_tokens":value})).is_err());
        }
        for value in [
            json!([]),
            json!(false),
            json!({"unknown":1}),
            json!({"ocr_language":"eng"}),
            json!({"ocr_dpi":300}),
        ] {
            assert!(parse_document_options(&value).is_err());
        }
    }

    /// Errors from the documents crate keep their kind.
    #[test]
    fn native_errors_are_not_flattened() {
        assert!(matches!(
            document_error(omniattach_documents::Error::LimitExceeded("fixture".into())),
            Error::Document(omniattach_documents::Error::LimitExceeded(_))
        ));
        assert!(matches!(
            document_error(omniattach_documents::Error::InvalidInput("fixture".into())),
            Error::Document(omniattach_documents::Error::InvalidInput(_))
        ));
        assert!(matches!(
            document_error(omniattach_documents::Error::Parse("fixture".into())),
            Error::Document(omniattach_documents::Error::Parse(_))
        ));
    }
}
