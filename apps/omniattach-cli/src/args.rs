// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Command-line arguments of `omniattach`: global flags, subcommands and their options,
//! parsed with clap. The `///` text on each field is also its `--help` text, so plain
//! `//` comments describe the types themselves. Limit flags map to `omniattach::Limits`.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

// Command line arguments; the doc text of each field is its `--help` text.
#[derive(Debug, Parser)]
#[command(
    name = "omniattach",
    version,
    about = "File conversion with explicit routes, durable exports and JSON subprocess output"
)]
pub struct Cli {
    /// Pretty-print successful JSON.
    #[arg(long, global = true)]
    pub pretty: bool,
    /// Register external routes; does not permit execution.
    #[arg(long, global = true)]
    pub external_backends: bool,
    /// Register whisper-cpp using this model (requires --external-backends).
    #[arg(long, global = true, conflicts_with = "whisper_hub")]
    pub whisper_model: Option<PathBuf>,
    /// Register whisper-cpp using a pinned model from the Hugging Face cache, such as `base` or
    /// `large-v3-turbo` (requires --external-backends and the models feature; never downloads).
    #[arg(long, global = true, value_name = "NAME")]
    pub whisper_hub: Option<String>,
    /// Hugging Face cache for --whisper-hub; default `HF_HUB_CACHE` or the standard cache.
    #[arg(long, global = true, value_name = "DIR", requires = "whisper_hub")]
    pub hub_cache: Option<PathBuf>,
    /// Spoken language for transcription, or `auto`.
    #[arg(long, global = true, default_value = "auto")]
    pub language: String,
    /// The subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

// The subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Describe compiled support and registered routes, not tool health.
    Capabilities,
    /// Inspect signatures/extensions without conversion.
    Probe(ProbeArgs),
    /// Inspect XML structure without text or attribute values.
    XmlProbe(XmlArgs),
    /// List the table candidates of one PDF page: ruled, layout or OCR (documents feature).
    PdfTables(PdfTablesArgs),
    /// Convert one selected table candidate; does not export a directory.
    PdfTable(PdfTableArgs),
    /// Rebuild native-text equations as LaTeX; find and optionally recognize equation images (documents feature).
    PdfEquations(PdfEquationsArgs),
    /// Convert every table of a page range, joining tables continued over page breaks (documents feature).
    PdfTablesAll(PdfTablesAllArgs),
    /// Resolve an advisory conversion route.
    Plan(PlanArgs),
    /// Convert and export a new durable directory.
    Convert(ConvertArgs),
}

/// Extraction work limits (`omniattach::Limits`); unset flags keep
/// the library defaults. A document that hits a limit fails with
/// LIMIT_EXCEEDED naming the limit to raise.
#[derive(Debug, Clone, Default, Args)]
pub struct LimitArgs {
    /// Form XObject calls per PDF [library default 10000].
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub max_pdf_forms: Option<u64>,
    /// Path segments and drawn rules per PDF page [default 10000].
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub max_pdf_path_segments: Option<u64>,
    /// Archive members and exported assets [default 10000].
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub max_archive_entries: Option<u64>,
    /// Decompressed bytes (archives, PDF streams and images) [default 268435456].
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub max_archive_bytes: Option<u64>,
    /// XML nodes, and PDF content operations per page [default 1000000].
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..=u64::from(u32::MAX)))]
    pub max_xml_nodes: Option<u64>,
    /// Output blocks [default 100000].
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub max_blocks: Option<u64>,
    /// Table cells [default 1000000].
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    pub max_cells: Option<u64>,
}

impl LimitArgs {
    /// The set flags as `Limits` field names and values.
    pub fn entries(&self) -> Vec<(&'static str, u64)> {
        [
            ("pdf_form_invocations", self.max_pdf_forms),
            ("pdf_path_segments", self.max_pdf_path_segments),
            ("archive_entries", self.max_archive_entries),
            ("archive_bytes", self.max_archive_bytes),
            ("xml_nodes", self.max_xml_nodes),
            ("blocks", self.max_blocks),
            ("cells", self.max_cells),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|v| (name, v)))
        .collect()
    }
}

// Arguments of `pdf-tables`.
#[derive(Debug, Args)]
pub struct PdfTablesArgs {
    /// The PDF file.
    pub input: PathBuf,
    /// Page number, from 1.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub page: u32,
    /// Largest accepted input file.
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
    /// Largest accepted output.
    #[arg(long, default_value_t = 16777216)]
    pub max_output_bytes: u64,
    /// Scanned page: render it and run OCR (executes pdftoppm and tesseract
    /// from PATH; requires the table-ocr feature).
    #[arg(long)]
    pub ocr: bool,
    /// Tesseract language(s) for --ocr, e.g. eng or deu+eng.
    #[arg(long, default_value = "eng")]
    pub ocr_language: String,
    /// Raster resolution for --ocr.
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u32).range(72..=1200))]
    pub ocr_dpi: u32,
    /// Size and count limits.
    #[command(flatten)]
    pub limits: LimitArgs,
}

// Arguments of `pdf-table`.
#[derive(Debug, Args)]
pub struct PdfTableArgs {
    /// The file, page and limits.
    #[command(flatten)]
    pub selection: PdfTablesArgs,
    /// One-based candidate number local to the selected page, not an inspection ID.
    #[arg(long)]
    pub candidate: usize,
    /// Output format.
    #[arg(long, value_enum, default_value = "json")]
    pub output_format: TableOutputFormat,
}

// Arguments of `pdf-equations`.
#[derive(Debug, Args)]
pub struct PdfEquationsArgs {
    /// The PDF file.
    pub input: PathBuf,
    /// One-based page; all pages when omitted.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub page: Option<u32>,
    /// Output format.
    #[arg(long, value_enum, default_value = "json")]
    pub output_format: TableOutputFormat,
    /// Also report inline math found inside prose lines.
    #[arg(long)]
    pub inline: bool,
    /// Recognize equation images with the formula worker (executes the
    /// configured worker; requires the equation-worker feature).
    #[arg(long)]
    pub recognize_images: bool,
    /// Formula worker config JSON for --recognize-images; defaults to
    /// $OMNIATTACH_PDF_EQUATION_WORKER_CONFIG.
    #[arg(long)]
    pub worker_config: Option<PathBuf>,
    /// Largest accepted input file.
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
    /// Largest accepted output.
    #[arg(long, default_value_t = 16777216)]
    pub max_output_bytes: u64,
    /// Size and count limits.
    #[command(flatten)]
    pub limits: LimitArgs,
}

// Arguments of `pdf-tables-all`.
#[derive(Debug, Args)]
pub struct PdfTablesAllArgs {
    /// The PDF file.
    pub input: PathBuf,
    /// One-based page or inclusive range, e.g. `4` or `6-18`; all pages when omitted.
    #[arg(long, value_parser = parse_pages)]
    pub pages: Option<(u32, u32)>,
    /// Rules for joining tables across pages.
    #[command(flatten)]
    pub join: JoinArgs,
    /// Output format.
    #[arg(long, value_enum, default_value = "json")]
    pub output_format: TableOutputFormat,
    /// Largest accepted input file.
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
    /// Largest accepted output.
    #[arg(long, default_value_t = 16777216)]
    pub max_output_bytes: u64,
    /// Size and count limits.
    #[command(flatten)]
    pub limits: LimitArgs,
}

/// Page-break joining rules of `pdf-tables-all`; unset flags keep the
/// `--join-config` file's value or the library default.
#[derive(Debug, Clone, Default, Args)]
pub struct JoinArgs {
    /// Keep each page's table separate.
    #[arg(long)]
    pub no_join: bool,
    /// JSON file with join settings (the `join` object of the output).
    #[arg(long, value_name = "PATH")]
    pub join_config: Option<PathBuf>,
    /// Largest column-boundary difference as a fraction of the table width (default 0.05).
    #[arg(long, value_name = "FRACTION")]
    pub join_column_tolerance: Option<f64>,
    /// What may stand between two parts: `furniture` (default) or `any`.
    #[arg(long, value_enum)]
    pub join_between: Option<JoinBetweenArg>,
    /// Running header/footer lines allowed between the parts (default 2).
    #[arg(long, value_name = "N")]
    pub join_furniture_lines: Option<usize>,
    /// Gap setting furniture apart from the body, in line heights (default 2).
    #[arg(long, value_name = "LINES")]
    pub join_furniture_gap: Option<f64>,
    /// Continuation marker text; repeat for several. Replaces the defaults
    /// (`continued`, `cont.`, `contd`).
    #[arg(long = "join-marker", value_name = "TEXT")]
    pub join_markers: Vec<String>,
    /// Merging a row broken by the page break (default auto).
    #[arg(long, value_enum)]
    pub split_rows: Option<SplitRowsArg>,
}

// What may stand between two parts of a table on consecutive pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum JoinBetweenArg {
    /// Only running headers, footers, page numbers and continuation markers.
    Furniture,
    /// Anything; join whenever the columns match.
    Any,
}

// When to merge a row split across a page break.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SplitRowsArg {
    /// When the two rows fill different columns or the continuation leaves the identity column
    /// empty.
    Auto,
    /// Always merge them.
    Always,
    /// Keep them as two rows.
    Never,
}

/// `N` or `A-B`, one-based.
pub fn parse_pages(text: &str) -> std::result::Result<(u32, u32), String> {
    let number = |s: &str| {
        s.trim()
            .parse::<u32>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| format!("invalid page {s:?}; pages are one-based"))
    };
    let (first, last) = match text.split_once('-') {
        Some((a, b)) => (number(a)?, number(b)?),
        None => (number(text)?, number(text)?),
    };
    if first > last {
        return Err("page range must be ascending".into());
    }
    Ok((first, last))
}

// Output format of the table and equation commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TableOutputFormat {
    /// JSON.
    Json,
    /// Markdown.
    Markdown,
}

// Arguments of `probe`.
#[derive(Debug, Args)]
pub struct ProbeArgs {
    /// The file to probe.
    pub input: PathBuf,
    /// Largest accepted input file.
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
}

// Arguments of `xml-probe`.
#[derive(Debug, Args)]
pub struct XmlArgs {
    /// The XML file.
    pub input: PathBuf,
    /// Largest accepted input file.
    #[arg(long, default_value_t = 16777216)]
    pub max_input_bytes: u64,
    /// Deepest nesting read.
    #[arg(long, default_value_t = 128)]
    pub max_depth: usize,
    /// Most element paths reported.
    #[arg(long, default_value_t = 10000)]
    pub max_paths: usize,
    /// Most attribute names counted.
    #[arg(long, default_value_t = 100000)]
    pub max_attributes: usize,
    /// Time limit in milliseconds.
    #[arg(long, default_value_t = 30000)]
    pub timeout_ms: u64,
}

// Arguments shared by `plan` and `convert`.
#[derive(Debug, Clone, Args)]
pub struct RequestArgs {
    /// The input file.
    pub input: PathBuf,
    /// What to make, such as `extract` or `markdown`.
    #[arg(long, default_value = "extract")]
    pub goal: String,
    /// Explicit format override.
    #[arg(long)]
    pub format: Option<String>,
    /// Route to use instead of choosing one automatically.
    #[arg(long)]
    pub route: Option<String>,
    /// Route options as JSON text.
    #[arg(long, conflicts_with = "options_file")]
    pub options_json: Option<String>,
    /// Route options from a JSON file.
    #[arg(long, conflicts_with = "options_json")]
    pub options_file: Option<PathBuf>,
    /// Document-route joined-word token estimate, 0..=64; 0 disables (default 6).
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=64))]
    pub dehyphenate_max_tokens: Option<u8>,
    /// Permit execution of registered external routes.
    #[arg(long)]
    pub allow_external: bool,
    /// Largest accepted input file.
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
    /// Largest total size of output files.
    #[arg(long, default_value_t = 536870912)]
    pub max_export_bytes: u64,
    /// Most output files.
    #[arg(long, default_value_t = 10000)]
    pub max_export_files: usize,
    /// Cooperative deadline; zero means immediate.
    #[arg(long)]
    pub timeout_ms: Option<u64>,
    /// Directory for temporary files.
    #[arg(long)]
    pub scratch_parent: Option<PathBuf>,
    /// Document limits, sent as the `limits` route option.
    #[command(flatten)]
    pub limits: LimitArgs,
    /// PDF: keep table text as paragraphs instead of Markdown tables.
    #[arg(long)]
    pub no_pdf_tables: bool,
    /// PDF: keep display-equation text as paragraphs instead of LaTeX.
    #[arg(long)]
    pub no_pdf_equations: bool,
    /// PDF: keep inline math as plain paragraph text instead of `$...$`.
    #[arg(long)]
    pub no_pdf_inline_math: bool,
    /// PDF: recognize equation images with the formula worker
    /// (OMNIATTACH_PDF_EQUATION_WORKER_CONFIG; needs --external-backends
    /// and --allow-external).
    #[arg(long)]
    pub pdf_image_equations: bool,
    /// PDF table page-break joining, sent as the `pdf_table_join` option.
    #[command(flatten)]
    pub join: JoinArgs,
    /// XML: JSON file with the record/column mapping (`XmlTableSpec`:
    /// record_path, namespaces, columns), sent as the `xml_table` option.
    #[arg(long, value_name = "FILE")]
    pub xml_mapping: Option<PathBuf>,
}

// Arguments of `plan`.
#[derive(Debug, Args)]
pub struct PlanArgs {
    /// The request.
    #[command(flatten)]
    pub request: RequestArgs,
}

// Arguments of `convert`.
#[derive(Debug, Args)]
pub struct ConvertArgs {
    /// The request.
    #[command(flatten)]
    pub request: RequestArgs,
    /// NEW output directory; parent must exist.
    #[arg(short, long)]
    pub output: PathBuf,
    /// What to print on standard output.
    #[arg(long,value_enum,default_value_t=StdoutMode::Manifest)]
    pub stdout: StdoutMode,
    /// How to report progress.
    #[arg(long,value_enum,default_value_t=ProgressMode::None)]
    pub progress: ProgressMode,
}

// What `convert` prints on standard output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StdoutMode {
    /// A JSON result envelope with the export path and the manifest.
    Manifest,
    /// The extracted text.
    Text,
    /// Nothing.
    None,
}

// How `convert` reports progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProgressMode {
    /// No progress.
    None,
    /// One JSON line per event on standard error.
    Ndjson,
    /// One readable line per event on standard error (pages, tool runs, stages).
    Text,
}
