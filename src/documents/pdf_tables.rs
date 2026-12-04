// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Opt-in native-text table extraction, separate from ordinary extraction, in two
//! model-free steps:
//! 1. [`discovery`] finds candidate grids on one page: strict detectors for ruled grids
//!    first, then a layout detector (rules plus text alignment, also for rotated tables).
//!    [`ocr`] runs the layout detector on OCR words and raster rulings of scanned pages.
//! 2. [`convert_inspection`] assigns inspected text runs to the grid cells and renders
//!    Markdown.
//!
//! Coordinates are the inspection's unnormalized PDF user space (origin bottom left). Text
//! bounds are estimates, so assignment is strict horizontally and has a small, bounded
//! vertical tolerance.
use crate::documents::{Error, Result};
use serde::{Deserialize, Serialize};

mod cell_lines;

mod convert;

pub mod discovery;

mod filled;

mod frame;

mod layout;

mod multipage;

pub mod ocr;

mod open_rows;

mod paths;

pub(crate) mod rules;

mod stroked;

/// Join settings live in [`crate::documents::Options`]; re-exported here for callers of
/// [`crate::documents::Pdf::tables`].
pub use crate::documents::{JoinBetween, PdfTableJoin, SplitRows};
pub use convert::convert_inspection;
pub(crate) use discovery::page_rules;
pub use discovery::{PdfTableCandidate, PdfTableDetector, PdfTableDiscovery};
pub(crate) use discovery::{convert_pdf_table_bytes, discover_pdf_tables_bytes};
pub(crate) use multipage::extract_pdf_tables_bytes;
pub(crate) use multipage::tables_from_report;
pub use multipage::{PdfTable, PdfTablePart, PdfTableSet, TABLE_SET_SCHEMA};

/// Output schema of [`PdfTableConversion`].
pub const TABLE_SCHEMA: &str = "omniattach/pdf-table/0.1";

/// Output schema of [`PdfTableDiscovery`].
pub const DISCOVERY_SCHEMA: &str = "omniattach/pdf-table-discovery/0.2";

/// Hard engine caps, applied in addition to the configurable [`crate::Limits`].
const MAX_BOUNDARIES: usize = 257;

/// Most cells of one table.
const MAX_CELLS: usize = 16_384;
/// Most table candidates on one page.
const MAX_CANDIDATES: usize = 128;
/// Most text bytes assigned to the cells of one table.
const MAX_TEXT_BYTES: u64 = 8 * 1024 * 1024;

/// Adjacent grid boundaries must be further apart than this (PDF units).
const MIN_BOUNDARY_GAP: f64 = 0.5;

/// A table grid on one page. Boundaries are ascending; `y` runs bottom-up.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PdfTableGrid {
    /// One-based page number.
    pub page: u32,
    /// Column boundaries, left to right.
    pub x_boundaries: Vec<f64>,
    /// Row boundaries.
    pub y_boundaries: Vec<f64>,
    /// Merged cells. Empty means every cell is 1x1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cell_spans: Vec<PdfTableSpan>,
    /// Reading frame: 0, or 90/270 for tables whose text runs up/down the
    /// page. Boundaries are then in the page rotated so that text is upright:
    /// 90 maps `(x, y)` to `(y, -x)`, 270 maps it to `(-y, x)`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotation: u16,
    /// How text that crosses cell edges is assigned.
    #[serde(default, skip_serializing_if = "PdfTextAssignment::is_contained")]
    pub text_assignment: PdfTextAssignment,
}

/// How [`convert_inspection`] places text runs into cells.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PdfTextAssignment {
    /// A run must fit its column; crossing a boundary is an error. Used for
    /// ruled grids, whose boundaries are drawn.
    #[default]
    Contained,
    /// A run goes to the cell containing its centre; runs centred outside the
    /// grid are skipped. Used when boundaries are inferred from layout.
    Centre,
}

impl PdfTextAssignment {
    /// True for the default strict text assignment (text must lie inside a cell).
    fn is_contained(&self) -> bool {
        *self == Self::Contained
    }
}

/// True for zero, so a zero rotation is left out of JSON.
fn is_zero(n: &u16) -> bool {
    *n == 0
}

/// A merged cell: zero-based, top-down anchor plus its extent in grid slots.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PdfTableSpan {
    /// First row, from the top, from zero.
    pub row: usize,
    /// First column, from zero.
    pub column: usize,
    /// Number of rows covered.
    pub row_span: usize,
    /// Number of columns covered.
    pub column_span: usize,
}

/// Result of converting one grid.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PdfTableConversion {
    /// Version of the result format.
    pub schema_version: String,
    /// Name of the PDF file.
    pub source_name: String,
    /// SHA-256 hash of the PDF.
    pub source_sha256: String,
    /// The grid the table was read with.
    pub grid: PdfTableGrid,
    /// Inspection sequences of the text runs placed in the table.
    pub source_sequences: Vec<usize>,
    /// True when the first row is a header.
    pub first_row_is_header: bool,
    /// The table as Markdown.
    pub markdown: String,
    /// Notes about the table.
    pub warnings: Vec<String>,
    /// Rendered cells, top-down (what `markdown` shows), for joining.
    #[serde(skip)]
    pub(crate) cells: Vec<Vec<String>>,
}

impl PdfTableGrid {
    /// Validate boundaries and return `(columns, rows)`.
    pub(crate) fn dimensions(&self) -> Result<(usize, usize)> {
        dimensions(&self.x_boundaries, &self.y_boundaries)
    }
}

/// The column and row counts of a grid; boundaries must be finite, increasing and within the
/// limit.
fn dimensions(xs: &[f64], ys: &[f64]) -> Result<(usize, usize)> {
    for axis in [xs, ys] {
        if axis.len() < 2
            || axis.len() > MAX_BOUNDARIES
            || axis.iter().any(|n| !n.is_finite())
            || axis.windows(2).any(|w| w[1] - w[0] <= MIN_BOUNDARY_GAP)
        {
            return Err(invalid(format!(
                "grid needs 2..={MAX_BOUNDARIES} finite, ascending boundaries \
                 separated by more than {MIN_BOUNDARY_GAP} PDF units"
            )));
        }
    }
    let (columns, rows) = (xs.len() - 1, ys.len() - 1);
    if columns * rows > MAX_CELLS {
        return Err(invalid("table cell limit exceeded"));
    }
    Ok((columns, rows))
}

/// An invalid-input error.
fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidInput(message.into())
}

/// A limit error.
fn limit(message: &str) -> Error {
    Error::Limit(message.into())
}

/// Render top-down rows as a pipe table; the first row becomes the header.
fn markdown(rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for (index, row) in rows.iter().enumerate() {
        out.push('|');
        for cell in row {
            out.push(' ');
            out.push_str(cell);
            out.push_str(" |");
        }
        out.push('\n');
        if index == 0 {
            out.push('|');
            out.push_str(&" --- |".repeat(row.len()));
            out.push('\n');
        }
    }
    out
}

/// An inspection report holding `elements`, for tests.
#[cfg(test)]
fn test_report(elements: serde_json::Value) -> crate::documents::PdfInspection {
    serde_json::from_value(serde_json::json!({
        "schema_version": "omniattach/pdf-inspection/0.1",
        "source": {"name": "test.pdf", "sha256": "test-hash", "byte_length": 1, "encoding": null},
        "page_count": 1,
        "coordinate_space": "PDF user space",
        "diagnostics": [],
        "elements": elements,
    }))
    .unwrap()
}

/// A text element for test reports.
#[cfg(test)]
fn test_text(sequence: usize, text: &str, bounds: [f64; 4]) -> serde_json::Value {
    serde_json::json!({
        "sequence": sequence,
        "kind": "text",
        "anchor": {"page": 1, "operation_visit": sequence, "form_path": [], "object_id": null, "resource_name": null},
        "bounds": {"left": bounds[0], "bottom": bounds[1], "right": bounds[2], "top": bounds[3], "estimated": true},
        "text": text,
        "word_gap_before": false,
        "pixel_size": null,
        "derived_from": [],
        "evidence": [],
    })
}
