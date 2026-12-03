//! Command-line arguments of `omniattach`: global flags, subcommands and their options.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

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
    #[arg(long, global = true)]
    pub whisper_model: Option<PathBuf>,
    #[arg(long, global = true, default_value = "auto")]
    pub language: String,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Describe compiled support and registered routes, not tool health.
    Capabilities,
    /// Inspect signatures/extensions without conversion.
    Probe(ProbeArgs),
    /// Inspect XML structure without text or attribute values.
    XmlProbe(XmlArgs),
    /// List conservative ruled-table candidates on one PDF page (documents feature).
    PdfTables(PdfTablesArgs),
    /// Convert one selected ruled-table candidate; does not export a directory.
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

/// Extraction work limits (omniattach-documents `Limits`); unset flags keep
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

#[derive(Debug, Args)]
pub struct PdfTablesArgs {
    pub input: PathBuf,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub page: u32,
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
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
    #[command(flatten)]
    pub limits: LimitArgs,
}

#[derive(Debug, Args)]
pub struct PdfTableArgs {
    #[command(flatten)]
    pub selection: PdfTablesArgs,
    /// One-based candidate number local to the selected page, not an inspection ID.
    #[arg(long)]
    pub candidate: usize,
    #[arg(long, value_enum, default_value = "json")]
    pub output_format: TableOutputFormat,
}

#[derive(Debug, Args)]
pub struct PdfEquationsArgs {
    pub input: PathBuf,
    /// One-based page; all pages when omitted.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub page: Option<u32>,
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
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
    #[arg(long, default_value_t = 16777216)]
    pub max_output_bytes: u64,
    #[command(flatten)]
    pub limits: LimitArgs,
}

#[derive(Debug, Args)]
pub struct PdfTablesAllArgs {
    pub input: PathBuf,
    /// One-based page or inclusive range, e.g. `4` or `6-18`; all pages when omitted.
    #[arg(long, value_parser = parse_pages)]
    pub pages: Option<(u32, u32)>,
    #[command(flatten)]
    pub join: JoinArgs,
    #[arg(long, value_enum, default_value = "json")]
    pub output_format: TableOutputFormat,
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
    #[arg(long, default_value_t = 16777216)]
    pub max_output_bytes: u64,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum JoinBetweenArg {
    Furniture,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SplitRowsArg {
    Auto,
    Always,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TableOutputFormat {
    Json,
    Markdown,
}

#[derive(Debug, Args)]
pub struct ProbeArgs {
    pub input: PathBuf,
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
}

#[derive(Debug, Args)]
pub struct XmlArgs {
    pub input: PathBuf,
    #[arg(long, default_value_t = 16777216)]
    pub max_input_bytes: u64,
    #[arg(long, default_value_t = 128)]
    pub max_depth: usize,
    #[arg(long, default_value_t = 10000)]
    pub max_paths: usize,
    #[arg(long, default_value_t = 100000)]
    pub max_attributes: usize,
    #[arg(long, default_value_t = 30000)]
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Args)]
pub struct RequestArgs {
    pub input: PathBuf,
    #[arg(long, default_value = "extract")]
    pub goal: String,
    /// Explicit format override.
    #[arg(long)]
    pub format: Option<String>,
    #[arg(long)]
    pub route: Option<String>,
    #[arg(long, conflicts_with = "options_file")]
    pub options_json: Option<String>,
    #[arg(long, conflicts_with = "options_json")]
    pub options_file: Option<PathBuf>,
    /// Document-route joined-word token estimate, 0..=64; 0 disables (default 6).
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=64))]
    pub dehyphenate_max_tokens: Option<u8>,
    /// Permit execution of registered external routes.
    #[arg(long)]
    pub allow_external: bool,
    #[arg(long, default_value_t = 536870912)]
    pub max_input_bytes: u64,
    #[arg(long, default_value_t = 536870912)]
    pub max_export_bytes: u64,
    #[arg(long, default_value_t = 10000)]
    pub max_export_files: usize,
    /// Cooperative deadline; zero means immediate.
    #[arg(long)]
    pub timeout_ms: Option<u64>,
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

#[derive(Debug, Args)]
pub struct PlanArgs {
    #[command(flatten)]
    pub request: RequestArgs,
}

#[derive(Debug, Args)]
pub struct ConvertArgs {
    #[command(flatten)]
    pub request: RequestArgs,
    /// NEW output directory; parent must exist.
    #[arg(short, long)]
    pub output: PathBuf,
    #[arg(long,value_enum,default_value_t=StdoutMode::Manifest)]
    pub stdout: StdoutMode,
    #[arg(long,value_enum,default_value_t=ProgressMode::None)]
    pub progress: ProgressMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StdoutMode {
    Manifest,
    Text,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProgressMode {
    None,
    Ndjson,
}
