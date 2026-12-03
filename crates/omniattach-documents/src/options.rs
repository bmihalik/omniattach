// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Extraction options: work limits, encoding and CSV settings, de-hyphenation, the PDF element
//! switches, table joining, OCR and formula callbacks and the XML mapping.

use crate::xml::XmlTableSpec;
use std::sync::Arc;

/// Work bounds for one extraction. Every field has a default; JSON input
/// (`{"pdf_form_invocations": 50000}`) may set any subset.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Largest accepted input file.
    pub input_bytes: usize,
    /// Decompressed/archive bytes, PDF image bytes, table text bytes.
    pub archive_bytes: u64,
    /// Archive members, exported assets (images), EPUB spine items.
    pub archive_entries: usize,
    /// XML nodes; also PDF content operations per page.
    pub xml_nodes: u32,
    /// Most document blocks.
    pub blocks: usize,
    /// Most table cells.
    pub cells: usize,
    /// Form XObject calls per PDF (plots are often thousands of Forms).
    pub pdf_form_invocations: usize,
    /// Path segments and rules per PDF page (tables, equation rules).
    pub pdf_path_segments: usize,
}

impl Default for Limits {
    /// Limits sized for ordinary documents (64 MiB input, 256 MiB unpacked, 10,000 archive
    /// entries, and so on).
    fn default() -> Self {
        Self {
            input_bytes: 64 * 1024 * 1024,
            archive_bytes: 256 * 1024 * 1024,
            archive_entries: 10_000,
            xml_nodes: 1_000_000,
            blocks: 100_000,
            cells: 1_000_000,
            pdf_form_invocations: 10_000,
            pdf_path_segments: 10_000,
        }
    }
}

/// When PDF tables on consecutive pages are joined (`pdf_tables`,
/// `pdf-tables-all` and PDF conversion). The defaults are tuned on
/// book and journal layouts; every rule can be loosened or tightened.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct PdfTableJoin {
    /// Join at all; `false` keeps one table per page candidate.
    pub enabled: bool,
    /// Largest column-boundary difference, as a fraction of the table
    /// width (0.05 = 5%). Column count and rotation must always match.
    pub column_tolerance: f64,
    /// What may stand between the two parts.
    pub between: JoinBetween,
    /// Outermost page lines (running header or footer) allowed between the
    /// parts, when set apart from the body by more than `furniture_gap`.
    pub furniture_lines: usize,
    /// Gap that sets furniture apart, in median text line heights.
    pub furniture_gap: f64,
    /// Lines containing any of these (case-insensitive) mark a continuation.
    pub markers: Vec<String>,
    /// Merging a row broken by the page break.
    pub split_rows: SplitRows,
}

impl Default for PdfTableJoin {
    /// Joining on, 5% column tolerance, only page furniture allowed between the parts.
    fn default() -> Self {
        Self {
            enabled: true,
            column_tolerance: 0.05,
            between: JoinBetween::Furniture,
            furniture_lines: 2,
            furniture_gap: 2.0,
            markers: ["continued", "cont.", "contd"].map(String::from).to_vec(),
            split_rows: SplitRows::Auto,
        }
    }
}

impl PdfTableJoin {
    /// No joining: every page candidate is its own table.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            ..Self::default()
        }
    }

    /// Reject negative or non-finite numbers and empty markers.
    pub fn validate(&self) -> crate::Result<()> {
        let ok = |v: f64| v.is_finite() && v >= 0.0;
        if !ok(self.column_tolerance) || !ok(self.furniture_gap) {
            return Err(crate::Error::InvalidInput(
                "join column_tolerance and furniture_gap must be finite and non-negative".into(),
            ));
        }
        if self.markers.iter().any(|m| m.trim().is_empty()) {
            return Err(crate::Error::InvalidInput(
                "join markers must not be empty".into(),
            ));
        }
        Ok(())
    }
}

/// Text allowed between two parts of a table.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JoinBetween {
    /// Furniture lines, page numbers and continuation markers only.
    Furniture,
    /// Anything: join whenever the columns match.
    Any,
}

/// Merging the first row of a continuation into the last row before it.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SplitRows {
    /// Merge when the two rows fill different columns, or the continuation
    /// leaves the identity column empty: the leftmost column every other
    /// body row (at least three) fills.
    Auto,
    /// Always merge them (documents that break rows at every page).
    Always,
    /// Keep them as two rows.
    Never,
}

/// Recognizes one image-only PDF page, receiving its one-based number.
pub type PdfOcrFn = dyn Fn(u32) -> crate::Result<String> + Send + Sync;

/// A callback that recognizes the text of one image-only PDF page.
#[derive(Clone)]
pub struct PdfOcr(pub Arc<PdfOcrFn>);

impl std::fmt::Debug for PdfOcr {
    /// Shows only the type; the callback cannot be printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PdfOcr(..)")
    }
}

/// Renders and recognizes one image-only PDF page (one-based number): the
/// grey raster and its OCR words. Lets PDF conversion find tables on it.
#[cfg(feature = "pdf")]
pub type PdfOcrPageFn =
    dyn Fn(u32) -> crate::Result<crate::pdf_tables::ocr::PdfTableOcrPage> + Send + Sync;

/// A callback that renders and recognizes one PDF page with word positions, for scanned tables.
#[cfg(feature = "pdf")]
#[derive(Clone)]
pub struct PdfOcrPage(pub Arc<PdfOcrPageFn>);

#[cfg(feature = "pdf")]
impl std::fmt::Debug for PdfOcrPage {
    /// Shows only the type; the callback cannot be printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PdfOcrPage(..)")
    }
}

/// One equation image for [`PdfFormula`]: PNG or JPEG bytes.
#[derive(Debug, Clone)]
pub struct PdfFormulaImage {
    /// One-based page.
    pub page: u32,
    /// Media type of the image.
    pub media_type: String,
    /// The image file.
    pub bytes: Vec<u8>,
}

/// Recognizes equation images in one batch; per image, LaTeX or an error
/// message, in input order.
pub type PdfFormulaFn = dyn Fn(&[PdfFormulaImage]) -> crate::Result<Vec<std::result::Result<String, String>>>
    + Send
    + Sync;

/// A callback that turns an equation image into LaTeX.
#[derive(Clone)]
pub struct PdfFormula(pub Arc<PdfFormulaFn>);

impl std::fmt::Debug for PdfFormula {
    /// Shows only the type; the callback cannot be printed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PdfFormula(..)")
    }
}

/// Settings for reading documents.
#[derive(Debug, Clone)]
pub struct Options {
    /// Size and count limits.
    pub limits: Limits,
    /// Explicit fallback encoding label; default is strict UTF-8/BOM.
    pub encoding: Option<String>,
    /// The first CSV row holds column names.
    pub csv_has_headers: bool,
    /// CSV field separator; detected when not set.
    pub csv_delimiter: Option<u8>,
    /// Table mapping for XML input.
    pub xml_table: Option<XmlTableSpec>,
    /// OCR for otherwise empty PDF pages.
    pub pdf_ocr: Option<PdfOcr>,
    /// OCR with word boxes for otherwise empty PDF pages; takes precedence
    /// over `pdf_ocr`. Lines follow the word boxes and, with `pdf_tables`,
    /// ruled or aligned tables become table blocks.
    #[cfg(feature = "pdf")]
    pub pdf_ocr_page: Option<PdfOcrPage>,
    /// Estimated maximum tokens in a joined line-end word. Default 6; 0 disables.
    pub dehyphenate_max_tokens: usize,
    /// PDF conversion: tables (two or more columns and rows) replace their
    /// text, joined over page breaks as `pdf_table_join` allows. Default on.
    pub pdf_tables: bool,
    /// Rules for joining PDF tables across pages.
    pub pdf_table_join: PdfTableJoin,
    /// PDF conversion: display equations typeset as text become LaTeX
    /// equation blocks. Default on.
    pub pdf_equations: bool,
    /// PDF conversion: math inside paragraphs is recorded in `Block.math`
    /// and rendered as `$latex$` in Markdown. Needs `pdf_equations`.
    /// Default on.
    pub pdf_inline_math: bool,
    /// PDF conversion: recognizes display equations drawn as images (a
    /// formula worker); recognized ones replace the image. Needs
    /// `pdf_equations`. Default none: they stay images.
    pub pdf_formula: Option<PdfFormula>,
}

impl Default for Options {
    /// Default limits, automatic encoding, CSV with a header row, tables, equations and inline
    /// math on, no callbacks.
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            encoding: None,
            csv_has_headers: true,
            csv_delimiter: None,
            xml_table: None,
            pdf_ocr: None,
            #[cfg(feature = "pdf")]
            pdf_ocr_page: None,
            dehyphenate_max_tokens: 6,
            pdf_tables: true,
            pdf_table_join: PdfTableJoin::default(),
            pdf_equations: true,
            pdf_inline_math: true,
            pdf_formula: None,
        }
    }
}
