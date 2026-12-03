// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The `pdf-tables`, `pdf-table`, `pdf-tables-all` and `pdf-equations` commands, run through
//! the facade's documents re-export.
#[cfg(feature = "documents")]
use crate::args::TableOutputFormat;
use crate::{
    CliError, Result, Runtime,
    args::{PdfEquationsArgs, PdfTableArgs, PdfTablesAllArgs, PdfTablesArgs},
};
use std::io::Write;

/// Library options for the PDF table commands from their flags (page, limits).
#[cfg(feature = "documents")]
fn options(args: &PdfTablesArgs) -> Result<omniattach::documents::Options> {
    if args.page == 0 {
        return Err(CliError::usage("page is one-based"));
    }
    let mut options = omniattach::documents::Options::default();
    let cap = usize::try_from(args.max_input_bytes)
        .map_err(|_| CliError::usage("max-input-bytes is too large on this platform"))?;
    options.limits.input_bytes = options.limits.input_bytes.min(cap);
    apply_limits(&mut options.limits, &args.limits)?;
    Ok(options)
}

/// Set the `--max-*` flags on library limits.
#[cfg(feature = "documents")]
pub(crate) fn apply_limits(
    limits: &mut omniattach::documents::Limits,
    flags: &crate::args::LimitArgs,
) -> Result<()> {
    let mut value = serde_json::to_value(&*limits)?;
    for (name, n) in flags.entries() {
        value[name] = serde_json::json!(n);
    }
    *limits = serde_json::from_value(value)
        .map_err(|e| CliError::usage(format!("limit out of range: {e}")))?;
    Ok(())
}

/// LIMIT_EXCEEDED for limit errors, INVALID_INPUT for the rest.
#[cfg(feature = "documents")]
fn map_error(error: omniattach::documents::Error) -> CliError {
    match error {
        omniattach::documents::Error::Limit(message) => CliError::limit(message),
        other => CliError::input(other.to_string()),
    }
}

/// Writes the JSON result to stdout within the output size limit.
#[cfg(feature = "documents")]
fn emit<T: serde::Serialize>(
    value: &T,
    pretty: bool,
    limit: u64,
    runtime: &Runtime,
    out: &mut dyn Write,
) -> Result<()> {
    let mut buffer = if pretty {
        serde_json::to_vec_pretty(value)?
    } else {
        serde_json::to_vec(value)?
    };
    buffer.push(b'\n');
    if buffer.len() as u64 > limit {
        return Err(CliError::limit("table command output bytes"));
    }
    runtime.check()?;
    out.write_all(&buffer)?;
    Ok(())
}

/// Render and OCR the selected page; returns the source SHA-256 and the page.
#[cfg(feature = "table-ocr")]
fn scan(
    args: &PdfTablesArgs,
    options: &omniattach::documents::Options,
) -> Result<(
    Vec<u8>,
    omniattach::documents::pdf_tables::ocr::PdfTableOcrPage,
)> {
    use omniattach::documents::pdf_tables::ocr::{GrayRaster, OcrWord, PdfTableOcrPage};
    use omniattach_backends::{BackendContext, PdfPageOcr, ProcessRunner};
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(&args.input)?
        .take(options.limits.input_bytes.saturating_add(1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > options.limits.input_bytes {
        return Err(CliError::limit("input bytes"));
    }
    let runner = ProcessRunner;
    let context = BackendContext::new(&runner);
    let ocr = PdfPageOcr::default()
        .with_language(args.ocr_language.clone())
        .with_dpi(args.ocr_dpi);
    let tool = |e: omniattach_backends::Error| {
        CliError::new("TOOL_UNAVAILABLE", format!("table OCR failed: {e}"), 8)
    };
    let pgm = ocr
        .render_page_gray(&args.input, args.page, &context)
        .map_err(tool)?;
    let raster = GrayRaster::from_pnm(&pgm).map_err(map_error)?;
    let dpi = f64::from(args.ocr_dpi);
    let units = ocr
        .recognize_image_words(&raster.for_ocr(dpi).to_pgm(), &context)
        .map_err(tool)?;
    let words = units
        .into_iter()
        .filter_map(|w| {
            let b = w.location.bbox?;
            Some(OcrWord {
                text: w.text,
                left: b.left,
                top: b.top,
                width: b.width,
                height: b.height,
                confidence: w.confidence,
            })
        })
        .collect();
    Ok((
        bytes,
        PdfTableOcrPage {
            page: args.page,
            dpi,
            raster,
            words,
        },
    ))
}

/// `--ocr` needs the table-ocr feature.
#[cfg(all(feature = "documents", not(feature = "table-ocr")))]
fn no_ocr(args: &PdfTablesArgs) -> Result<()> {
    if args.ocr {
        return Err(CliError::unsupported(
            "--ocr requires the table-ocr Cargo feature",
        ));
    }
    Ok(())
}

/// `pdf-tables`: lists the table candidates of one page.
pub(super) fn list(
    args: &PdfTablesArgs,
    pretty: bool,
    runtime: &Runtime,
    out: &mut dyn Write,
) -> Result<()> {
    #[cfg(feature = "documents")]
    {
        runtime.check()?;
        let options = options(args)?;
        #[cfg(feature = "table-ocr")]
        if args.ocr {
            let (bytes, page) = scan(args, &options)?;
            runtime.check()?;
            let name = args.input.to_string_lossy();
            let result = omniattach::documents::Pdf::new(&name, &bytes, &options)
                .ocr_table_candidates(&page)
                .map_err(map_error)?;
            return emit(&result, pretty, args.max_output_bytes, runtime, out);
        }
        #[cfg(not(feature = "table-ocr"))]
        no_ocr(args)?;
        let (name, bytes) = read_pdf(&args.input, &options)?;
        let result = omniattach::documents::Pdf::new(&name, &bytes, &options)
            .table_candidates(args.page)
            .map_err(map_error)?;
        emit(&result, pretty, args.max_output_bytes, runtime, out)
    }
    #[cfg(not(feature = "documents"))]
    {
        let _ = (args, pretty, runtime, out);
        Err(CliError::unsupported(
            "pdf-tables requires the documents Cargo feature",
        ))
    }
}

/// `pdf-table`: converts one candidate of a page to JSON, Markdown or CSV.
pub(super) fn convert(
    args: &PdfTableArgs,
    pretty: bool,
    runtime: &Runtime,
    out: &mut dyn Write,
) -> Result<()> {
    if args.candidate == 0 {
        return Err(CliError::usage("candidate numbers are one-based"));
    }
    #[cfg(feature = "documents")]
    {
        runtime.check()?;
        let options = options(&args.selection)?;
        #[cfg(not(feature = "table-ocr"))]
        no_ocr(&args.selection)?;
        #[cfg(feature = "table-ocr")]
        let result = if args.selection.ocr {
            let (bytes, page) = scan(&args.selection, &options)?;
            runtime.check()?;
            let name = args.selection.input.to_string_lossy();
            omniattach::documents::Pdf::new(&name, &bytes, &options)
                .ocr_table(&page, args.candidate)
                .map_err(map_error)?
        } else {
            let (name, bytes) = read_pdf(&args.selection.input, &options)?;
            omniattach::documents::Pdf::new(&name, &bytes, &options)
                .table(args.selection.page, args.candidate)
                .map_err(map_error)?
        };
        #[cfg(not(feature = "table-ocr"))]
        let result = {
            let (name, bytes) = read_pdf(&args.selection.input, &options)?;
            omniattach::documents::Pdf::new(&name, &bytes, &options)
                .table(args.selection.page, args.candidate)
                .map_err(map_error)?
        };
        match args.output_format {
            TableOutputFormat::Json => emit(
                &result,
                pretty,
                args.selection.max_output_bytes,
                runtime,
                out,
            ),
            TableOutputFormat::Markdown => {
                if result.markdown.len() as u64 > args.selection.max_output_bytes {
                    return Err(CliError::limit("table command output bytes"));
                }
                runtime.check()?;
                out.write_all(result.markdown.as_bytes())?;
                Ok(())
            }
        }
    }
    #[cfg(not(feature = "documents"))]
    {
        let _ = (args, pretty, runtime, out);
        Err(CliError::unsupported(
            "pdf-table requires the documents Cargo feature",
        ))
    }
}

/// Markdown: one `$$ … \tag{n} $$` display per equation, grouped by page.
#[cfg(feature = "documents")]
fn equations_markdown(scan: &omniattach::documents::pdf_equations::PdfEquationScan) -> String {
    let mut out = String::new();
    let mut page = 0;
    for e in &scan.equations {
        if e.page != page {
            page = e.page;
            out.push_str(&format!("## Page {page}\n\n"));
        }
        let tag = e
            .number
            .as_ref()
            .map(|n| format!(" \\tag{{{n}}}"))
            .unwrap_or_default();
        if !e.display {
            let context = e.context.as_deref().unwrap_or_default();
            out.push_str(&format!("- ${}$ — {context}\n\n", e.latex));
        } else if e.latex.is_empty() {
            let seq = e.image_sequence.unwrap_or_default();
            out.push_str(&format!(
                "<!-- equation image {seq}{tag}: not recognized -->\n\n"
            ));
        } else {
            out.push_str(&format!("$$\n{}{tag}\n$$\n\n", e.latex));
        }
    }
    out
}

/// Run the formula worker once on every equation image of `scan`.
#[cfg(feature = "equation-worker")]
fn recognize_images(
    args: &PdfEquationsArgs,
    scan: &mut omniattach::documents::pdf_equations::PdfEquationScan,
    options: &omniattach::documents::Options,
    runtime: &Runtime,
) -> Result<()> {
    use omniattach::documents::pdf_equations::image_equation_blocks;
    use omniattach_backends::{
        FormulaImage, FormulaWorkerConfig, ProcessRunner, RunOptions, run_formula_worker,
    };
    let path = args
        .worker_config
        .clone()
        .or_else(|| std::env::var_os("OMNIATTACH_PDF_EQUATION_WORKER_CONFIG").map(Into::into))
        .ok_or_else(|| {
            CliError::usage(
                "--recognize-images needs --worker-config or OMNIATTACH_PDF_EQUATION_WORKER_CONFIG",
            )
        })?;
    let tool = |e: omniattach_backends::Error| {
        CliError::new("TOOL_UNAVAILABLE", format!("formula worker failed: {e}"), 8)
    };
    let config = FormulaWorkerConfig::from_file(&path).map_err(tool)?;
    if !scan.equations.iter().any(|e| e.image_sequence.is_some()) {
        return Ok(());
    }
    let bytes = std::fs::read(&args.input)?;
    let name = args
        .input
        .file_name()
        .map_or_else(|| "input.pdf".into(), |n| n.to_string_lossy().into_owned());
    let document = omniattach::documents::Pdf::new(&name, &bytes, options)
        .document_with_images()
        .map_err(map_error)?;
    runtime.check()?;
    let dir = tempfile::tempdir()?;
    let mut images = Vec::new();
    let found = image_equation_blocks(&document, scan);
    for (index, equation) in scan.equations.iter_mut().enumerate() {
        if equation.image_sequence.is_some() && !found.iter().any(|(i, _)| *i == index) {
            equation.warnings.push(
                "equation image could not be exported (see the pdf-images diagnostics); not recognized"
                    .into(),
            );
        }
    }
    for (index, block_id) in found {
        let asset = document
            .blocks
            .iter()
            .find(|b| b.id == block_id)
            .and_then(|b| match &b.kind {
                omniattach::documents::BlockKind::Image { asset_id } => {
                    document.assets.iter().find(|a| a.id == *asset_id)
                }
                _ => None,
            });
        let Some(asset) =
            asset.filter(|a| matches!(a.media_type.as_str(), "image/png" | "image/jpeg"))
        else {
            scan.equations[index]
                .warnings
                .push("equation image is not PNG/JPEG; not recognized".into());
            continue;
        };
        let file = dir.path().join(format!(
            "eq{index}.{}",
            if asset.media_type == "image/png" {
                "png"
            } else {
                "jpg"
            }
        ));
        std::fs::write(&file, &asset.bytes)?;
        images.push(FormulaImage {
            id: index.to_string(),
            path: file,
        });
    }
    if images.is_empty() {
        return Ok(());
    }
    let mut check = || {
        if runtime.is_cancelled() {
            Err(omniattach_backends::Error::Cancelled)
        } else {
            Ok(())
        }
    };
    let output = run_formula_worker(
        &config,
        &ProcessRunner,
        dir.path(),
        &images,
        RunOptions::default(),
        &mut check,
    )
    .map_err(tool)?;
    runtime.check()?;
    for (id, prediction) in output.predictions {
        let Some(equation) = id
            .parse::<usize>()
            .ok()
            .and_then(|i| scan.equations.get_mut(i))
        else {
            continue;
        };
        equation.warnings.clear();
        match prediction {
            Ok(latex) => {
                let body = math_body(&latex);
                if body.is_empty() {
                    equation
                        .warnings
                        .push("formula worker returned no LaTeX".into());
                } else {
                    equation.latex = body.to_owned();
                    equation
                        .warnings
                        .push("recognized from the image by the formula worker".into());
                }
            }
            Err(message) => equation
                .warnings
                .push(format!("formula worker failed: {message}")),
        }
    }
    Ok(())
}

/// LaTeX without `\[ \]`, `\( \)` or `$$` delimiters.
#[cfg(feature = "equation-worker")]
fn math_body(latex: &str) -> &str {
    let text = latex.trim();
    for (left, right) in [("\\[", "\\]"), ("\\(", "\\)"), ("$$", "$$")] {
        if let Some(body) = text.strip_prefix(left).and_then(|s| s.strip_suffix(right)) {
            return body.trim();
        }
    }
    text
}

/// `pdf-equations`: rebuilds the equations of a PDF as LaTeX, optionally recognizing equation
/// images with the formula worker.
pub(super) fn equations(
    args: &PdfEquationsArgs,
    pretty: bool,
    runtime: &Runtime,
    out: &mut dyn Write,
) -> Result<()> {
    #[cfg(feature = "documents")]
    {
        runtime.check()?;
        let mut options = omniattach::documents::Options::default();
        let cap = usize::try_from(args.max_input_bytes)
            .map_err(|_| CliError::usage("max-input-bytes is too large on this platform"))?;
        options.limits.input_bytes = options.limits.input_bytes.min(cap);
        apply_limits(&mut options.limits, &args.limits)?;
        let (name, bytes) = read_pdf(&args.input, &options)?;
        let mut scan = omniattach::documents::Pdf::new(&name, &bytes, &options)
            .equations(args.page)
            .map_err(map_error)?;
        if !args.inline {
            scan.equations.retain(|e| e.display);
        }
        if args.recognize_images {
            #[cfg(feature = "equation-worker")]
            recognize_images(args, &mut scan, &options, runtime)?;
            #[cfg(not(feature = "equation-worker"))]
            return Err(CliError::unsupported(
                "--recognize-images requires the equation-worker Cargo feature",
            ));
        }
        match args.output_format {
            TableOutputFormat::Json => emit(&scan, pretty, args.max_output_bytes, runtime, out),
            TableOutputFormat::Markdown => {
                let text = equations_markdown(&scan);
                if text.len() as u64 > args.max_output_bytes {
                    return Err(CliError::limit("equation command output bytes"));
                }
                runtime.check()?;
                out.write_all(text.as_bytes())?;
                Ok(())
            }
        }
    }
    #[cfg(not(feature = "documents"))]
    {
        let _ = (args, pretty, runtime, out);
        Err(CliError::unsupported(
            "pdf-equations requires the documents Cargo feature",
        ))
    }
}

/// Join settings: `--join-config` (or the defaults), then the flags.
#[cfg(feature = "documents")]
fn join_settings(
    args: &crate::args::JoinArgs,
) -> Result<omniattach::documents::pdf_tables::PdfTableJoin> {
    use crate::args::{JoinBetweenArg, SplitRowsArg};
    use omniattach::documents::pdf_tables::{JoinBetween, PdfTableJoin, SplitRows};
    let mut join = match &args.join_config {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|e| CliError::usage(format!("cannot read --join-config: {e}")))?;
            serde_json::from_str::<PdfTableJoin>(&text)
                .map_err(|e| CliError::usage(format!("invalid --join-config: {e}")))?
        }
        None => PdfTableJoin::default(),
    };
    if args.no_join {
        join.enabled = false;
    }
    if let Some(v) = args.join_column_tolerance {
        join.column_tolerance = v;
    }
    if let Some(v) = args.join_between {
        join.between = match v {
            JoinBetweenArg::Furniture => JoinBetween::Furniture,
            JoinBetweenArg::Any => JoinBetween::Any,
        };
    }
    if let Some(v) = args.join_furniture_lines {
        join.furniture_lines = v;
    }
    if let Some(v) = args.join_furniture_gap {
        join.furniture_gap = v;
    }
    if !args.join_markers.is_empty() {
        join.markers = args.join_markers.clone();
    }
    if let Some(v) = args.split_rows {
        join.split_rows = match v {
            SplitRowsArg::Auto => SplitRows::Auto,
            SplitRowsArg::Always => SplitRows::Always,
            SplitRowsArg::Never => SplitRows::Never,
        };
    }
    join.validate()
        .map_err(|e| CliError::usage(e.to_string()))?;
    Ok(join)
}

/// Markdown of a table set: one section per table with its pages.
#[cfg(feature = "documents")]
fn tables_markdown(set: &omniattach::documents::pdf_tables::PdfTableSet) -> String {
    let mut out = String::new();
    for (k, table) in set.tables.iter().enumerate() {
        let pages = if table.page == table.end_page {
            format!("page {}", table.page)
        } else {
            format!("pages {}-{}", table.page, table.end_page)
        };
        out.push_str(&format!(
            "## Table {} ({pages})\n\n{}\n",
            k + 1,
            table.markdown
        ));
    }
    out
}

/// `pdf-tables-all`: every table of a page range, joined over page breaks.
pub(super) fn all(
    args: &PdfTablesAllArgs,
    pretty: bool,
    runtime: &Runtime,
    out: &mut dyn Write,
) -> Result<()> {
    #[cfg(feature = "documents")]
    {
        runtime.check()?;
        let mut options = omniattach::documents::Options::default();
        let cap = usize::try_from(args.max_input_bytes)
            .map_err(|_| CliError::usage("max-input-bytes is too large on this platform"))?;
        options.limits.input_bytes = options.limits.input_bytes.min(cap);
        apply_limits(&mut options.limits, &args.limits)?;
        let join = join_settings(&args.join)?;
        let (name, bytes) = read_pdf(&args.input, &options)?;
        let set = omniattach::documents::Pdf::new(&name, &bytes, &options)
            .tables(args.pages, &join)
            .map_err(map_error)?;
        match args.output_format {
            TableOutputFormat::Json => emit(&set, pretty, args.max_output_bytes, runtime, out),
            TableOutputFormat::Markdown => {
                let text = tables_markdown(&set);
                if text.len() as u64 > args.max_output_bytes {
                    return Err(CliError::limit("table command output bytes"));
                }
                runtime.check()?;
                out.write_all(text.as_bytes())?;
                Ok(())
            }
        }
    }
    #[cfg(not(feature = "documents"))]
    {
        let _ = (args, pretty, runtime, out);
        Err(CliError::unsupported(
            "pdf-tables-all requires the documents Cargo feature",
        ))
    }
}

/// Reads a PDF within the input limit; returns the name used in reports and the bytes.
#[cfg(feature = "documents")]
fn read_pdf(
    path: &std::path::Path,
    options: &omniattach::documents::Options,
) -> Result<(String, Vec<u8>)> {
    let bytes = omniattach::documents::read_file(path, options).map_err(map_error)?;
    Ok((path.to_string_lossy().into_owned(), bytes))
}
