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
    /// Resolve an advisory conversion route.
    Plan(PlanArgs),
    /// Convert and export a new durable directory.
    Convert(ConvertArgs),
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
