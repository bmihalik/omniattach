// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Every table of a page range, with tables continued over page breaks
//! joined into one.
//!
//! Each page is discovered and every candidate converted, as with
//! `pdf-tables` and `pdf-table`. The last table of a page and the first
//! table of the next page are one table when they have the same rotation
//! and columns (boundaries within [`PdfTableJoin::column_tolerance`] of the
//! table width) and nothing lies between them but page furniture (running
//! headers and footers, page numbers) and continuation markers
//! (`(continued)`, `Table 3.1 Continued`). A header row repeated on the
//! next page is dropped, and a row broken by the page break is merged back
//! (see [`SplitRows`]). Chains run over any number of pages.
use super::discovery::{PdfTableDetector, discover};
use super::{
    PdfTableConversion, PdfTableGrid, convert_inspection, frame, invalid, limit, markdown,
};
use crate::{JoinBetween, Options, PdfElementKind, PdfInspection, PdfTableJoin, Result, SplitRows};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Output schema of [`PdfTableSet`].
pub const TABLE_SET_SCHEMA: &str = "omniattach/pdf-table-set/0.2";

/// All tables of the scanned pages.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PdfTableSet {
    /// Version of the result format.
    pub schema_version: String,
    /// Name of the PDF file.
    pub source: String,
    /// SHA-256 hash of the PDF.
    pub source_sha256: String,
    /// Scanned pages, one-based.
    pub pages: Vec<u32>,
    /// The tables found, joined across pages.
    pub tables: Vec<PdfTable>,
    /// The join settings used.
    pub join: PdfTableJoin,
    /// Pages that could not be read, and other notes.
    pub warnings: Vec<String>,
}

/// One table, possibly continued over several pages.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PdfTable {
    /// First and last page.
    pub page: u32,
    /// Last page of the table.
    pub end_page: u32,
    /// The per-page grids this table was built from, in order.
    pub parts: Vec<PdfTablePart>,
    /// Number of columns.
    pub columns: usize,
    /// Number of rows.
    pub rows: usize,
    /// True when the first row is a header.
    pub first_row_is_header: bool,
    /// Header rows dropped because a continuation repeated them.
    pub repeated_headers_removed: usize,
    /// Rows broken by a page break and merged back into one.
    pub split_rows_merged: usize,
    /// The table as Markdown.
    pub markdown: String,
    /// The inspection elements whose text is in the table.
    pub source_sequences: Vec<usize>,
    /// Notes about the table.
    pub warnings: Vec<String>,
    /// Cell texts by row, used while joining.
    #[serde(skip)]
    cells: Vec<Vec<String>>,
}

impl PdfTable {
    /// Cell text without Markdown escaping, lines joined by `\n`; the first
    /// row is the header when [`Self::first_row_is_header`].
    pub fn plain_cells(&self) -> Vec<Vec<String>> {
        self.cells
            .iter()
            .map(|row| row.iter().map(|c| unrender(c)).collect())
            .collect()
    }
}

/// Undo the cell rendering of `convert`: `<br>` back to a line break and
/// the escaping entities back to characters (`&` is always escaped, so this
/// is exact).
impl super::PdfTableConversion {
    /// Cell text without Markdown escaping, as [`PdfTable::plain_cells`].
    pub fn plain_cells(&self) -> Vec<Vec<String>> {
        self.cells
            .iter()
            .map(|row| row.iter().map(|c| unrender(c)).collect())
            .collect()
    }
}

/// Undoes the Markdown and HTML escaping of a rendered cell, for comparing header rows.
fn unrender(cell: &str) -> String {
    const ENTITIES: [(&str, char); 11] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&#124;", '|'),
        ("&#92;", '\\'),
        ("&#42;", '*'),
        ("&#95;", '_'),
        ("&#96;", '`'),
        ("&#91;", '['),
        ("&#93;", ']'),
        ("<br>", '\n'),
    ];
    let mut out = String::with_capacity(cell.len());
    let mut rest = cell;
    'outer: while !rest.is_empty() {
        for (entity, c) in ENTITIES {
            if let Some(tail) = rest.strip_prefix(entity) {
                out.push(c);
                rest = tail;
                continue 'outer;
            }
        }
        let c = rest.chars().next().expect("non-empty");
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// One page's piece of a [`PdfTable`]; `candidate` is as in `pdf-tables`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PdfTablePart {
    /// Page of this part.
    pub page: u32,
    /// Candidate index on that page.
    pub candidate: usize,
    /// The detector that found it.
    pub detector: PdfTableDetector,
    /// Its row and column grid.
    pub grid: PdfTableGrid,
    /// Rows this part adds (a repeated header and a merged split row do
    /// not count).
    pub rows: usize,
}

/// Path variant of [`extract_pdf_tables_bytes`].
pub fn extract_pdf_tables(
    path: impl AsRef<Path>,
    pages: Option<(u32, u32)>,
    join: &PdfTableJoin,
    options: &Options,
) -> Result<PdfTableSet> {
    let path = path.as_ref();
    let bytes = super::discovery::read(path, options)?;
    extract_pdf_tables_bytes(&path.to_string_lossy(), &bytes, pages, join, options)
}

/// Discover and convert every table on `pages` (inclusive; all pages when
/// `None`); tables continued on the next page become one as `join` allows.
/// A page whose discovery or conversion fails is reported in `warnings`.
pub fn extract_pdf_tables_bytes(
    name: &str,
    bytes: &[u8],
    pages: Option<(u32, u32)>,
    join: &PdfTableJoin,
    options: &Options,
) -> Result<PdfTableSet> {
    if bytes.len() > options.limits.input_bytes {
        return Err(limit("input bytes"));
    }
    join.validate()?;
    let report = crate::inspect_pdf_bytes(name, bytes, options)?;
    tables_from_report(name, bytes, &report, pages, join, options)
}

/// [`extract_pdf_tables_bytes`] on an existing inspection of `bytes`.
pub(crate) fn tables_from_report(
    name: &str,
    bytes: &[u8],
    report: &PdfInspection,
    pages: Option<(u32, u32)>,
    join: &PdfTableJoin,
    options: &Options,
) -> Result<PdfTableSet> {
    let loaded = super::discovery::load(bytes, options)?;
    let count = report.page_count as u32;
    let (first, last) = pages.unwrap_or((1, count));
    if first == 0 || first > last || last > count {
        return Err(invalid("page range not found; pages are one-based"));
    }
    let mut set = PdfTableSet {
        schema_version: TABLE_SET_SCHEMA.into(),
        source: report.source.name.clone(),
        source_sha256: report.source.sha256.clone(),
        pages: (first..=last).collect(),
        tables: Vec::new(),
        join: join.clone(),
        warnings: Vec::new(),
    };
    // Per page: its converted candidates, top of the page first.
    let mut found: Vec<(u32, Vec<Piece>)> = Vec::new();
    for page in first..=last {
        let discovery = match discover(name, bytes, page, options, Some(report), Some(&loaded)) {
            Ok(d) => d,
            Err(e) => {
                set.warnings.push(format!("page {page}: {e}"));
                continue;
            }
        };
        let mut pieces = Vec::new();
        for candidate in &discovery.candidates {
            match convert_inspection(report, &candidate.grid(), options) {
                Ok(mut conversion) => {
                    conversion.warnings.push(candidate.detector.note().into());
                    pieces.push(Piece {
                        candidate: candidate.candidate,
                        detector: candidate.detector,
                        conversion,
                    });
                }
                Err(e) => set.warnings.push(format!(
                    "page {page} candidate {}: {e}",
                    candidate.candidate
                )),
            }
        }
        pieces.sort_by(|a, b| b.top().total_cmp(&a.top()));
        found.push((page, pieces));
    }
    // The table whose last part is the lowest table of the previous page.
    let mut open: Option<usize> = None;
    for (page, pieces) in found {
        let mut lowest = None;
        for (k, piece) in pieces.into_iter().enumerate() {
            let target = open.filter(|&t| {
                k == 0 && join.enabled && {
                    let tail = set.tables[t].parts.last().expect("table has parts");
                    tail.page + 1 == page
                        && same_columns(&tail.grid, &piece.conversion.grid, join.column_tolerance)
                        && clear(report, &tail.grid, Side::Below, join)
                        && clear(report, &piece.conversion.grid, Side::Above, join)
                }
            });
            match target {
                Some(t) => {
                    append(&mut set.tables[t], piece, join.split_rows);
                    lowest = Some(t);
                }
                None => {
                    set.tables.push(start(piece));
                    lowest = Some(set.tables.len() - 1);
                }
            }
        }
        open = lowest;
    }
    for table in &mut set.tables {
        table.markdown = markdown(&table.cells);
        if table.markdown.len() as u64 > options.limits.archive_bytes {
            return Err(limit("table Markdown bytes"));
        }
        if table.parts.len() > 1 {
            table.warnings.push(format!(
                "Joined from pages {}-{}: same columns, nothing but page furniture or \
                 continuation markers between the parts; {} repeated header row(s) dropped, \
                 {} split row(s) merged",
                table.page, table.end_page, table.repeated_headers_removed, table.split_rows_merged
            ));
        }
    }
    Ok(set)
}

/// A table found on one page, before joining.
struct Piece {
    /// Candidate index on the page.
    candidate: usize,
    /// The detector that found it.
    detector: PdfTableDetector,
    /// The table read from the page.
    conversion: PdfTableConversion,
}

impl Piece {
    /// The top edge of the table part on its page.
    fn top(&self) -> f64 {
        *self.conversion.grid.y_boundaries.last().unwrap_or(&0.0)
    }
}

/// A new joined table from its first part.
fn start(piece: Piece) -> PdfTable {
    let c = piece.conversion;
    PdfTable {
        page: c.grid.page,
        end_page: c.grid.page,
        columns: c.grid.x_boundaries.len() - 1,
        rows: c.cells.len(),
        parts: vec![PdfTablePart {
            page: c.grid.page,
            candidate: piece.candidate,
            detector: piece.detector,
            grid: c.grid,
            rows: c.cells.len(),
        }],
        first_row_is_header: c.first_row_is_header,
        repeated_headers_removed: 0,
        split_rows_merged: 0,
        markdown: c.markdown,
        source_sequences: c.source_sequences,
        warnings: c.warnings,
        cells: c.cells,
    }
}

/// Append a continuation; a first row equal to the table's header (letters
/// and digits compared) is a repeated header and is dropped, and a row
/// broken by the page break is merged as `split` allows.
fn append(table: &mut PdfTable, piece: Piece, split: SplitRows) {
    let c = piece.conversion;
    let mut rows = c.cells;
    let key = |row: &[String]| -> String {
        row.iter()
            .flat_map(|cell| cell.replace("<br>", " ").chars().collect::<Vec<_>>())
            .filter(|ch| ch.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    if table.first_row_is_header
        && !rows.is_empty()
        && table
            .cells
            .first()
            .is_some_and(|h| key(h) == key(&rows[0]) && !key(h).is_empty())
    {
        rows.remove(0);
        table.repeated_headers_removed += 1;
    }
    let body = usize::from(table.first_row_is_header);
    if !rows.is_empty() && table.cells.len() > body && is_split(table, &rows, split) {
        let first = rows.remove(0);
        let last = table.cells.last_mut().expect("checked non-empty");
        for (cell, more) in last.iter_mut().zip(first) {
            if cell.is_empty() {
                *cell = more;
            } else if !more.is_empty() {
                cell.push_str("<br>");
                cell.push_str(&more);
            }
        }
        table.split_rows_merged += 1;
    }
    table.parts.push(PdfTablePart {
        page: c.grid.page,
        candidate: piece.candidate,
        detector: piece.detector,
        grid: c.grid.clone(),
        rows: rows.len(),
    });
    table.end_page = c.grid.page;
    table.cells.extend(rows);
    table.rows = table.cells.len();
    table.source_sequences.extend(c.source_sequences);
    for warning in c.warnings {
        if !table.warnings.contains(&warning) {
            table.warnings.push(warning);
        }
    }
}

/// Is `rows[0]` the rest of the table's last row?
fn is_split(table: &PdfTable, rows: &[Vec<String>], split: SplitRows) -> bool {
    let (last, first) = (table.cells.last().expect("non-empty"), &rows[0]);
    let filled = |row: &[String]| -> Vec<bool> { row.iter().map(|c| !c.is_empty()).collect() };
    let (a, b) = (filled(last), filled(first));
    if !b.iter().any(|&f| f) || !a.iter().any(|&f| f) {
        return false;
    }
    match split {
        SplitRows::Never => false,
        SplitRows::Always => true,
        SplitRows::Auto => {
            // The halves fill different columns, and the first is not full.
            let disjoint = a.iter().zip(&b).all(|(x, y)| !(x & y)) && a.iter().any(|f| !f);
            // Columns every other body row fills (needs three such rows).
            let start = usize::from(table.first_row_is_header);
            let others: Vec<&Vec<String>> = table.cells[start..table.cells.len() - 1]
                .iter()
                .chain(&rows[1..])
                .collect();
            // The identity column: the leftmost one every other body row
            // fills (at least three of them); a continuation leaves it empty.
            let key = (0..b.len()).find(|&c| {
                others
                    .iter()
                    .all(|row| row.get(c).is_some_and(|x| !x.is_empty()))
            });
            let key_missing = others.len() >= 3 && key.is_some_and(|c| a[c] && !b[c]);
            disjoint || key_missing
        }
    }
}

/// Same reading frame and columns: boundaries within `tolerance` of the
/// width.
fn same_columns(a: &PdfTableGrid, b: &PdfTableGrid, tolerance: f64) -> bool {
    let (xa, xb) = (&a.x_boundaries, &b.x_boundaries);
    let width = xa[xa.len() - 1] - xa[0];
    a.rotation == b.rotation
        && xa.len() == xb.len()
        && xa
            .iter()
            .zip(xb)
            .all(|(p, q)| (p - q).abs() <= tolerance * width)
}

/// Above or below a table.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    /// Above the table.
    Above,
    /// Below the table.
    Below,
}

/// One text line in a table's reading frame.
struct Line {
    /// Left edge.
    l: f64,
    /// Bottom edge.
    b: f64,
    /// Right edge.
    r: f64,
    /// Top edge.
    t: f64,
    /// The line text.
    text: String,
}

/// Lines of upright text (in the grid's frame) on the grid's page.
fn lines(report: &PdfInspection, grid: &PdfTableGrid) -> Vec<Line> {
    let mut runs: Vec<Line> = report
        .elements
        .iter()
        .filter(|e| e.anchor.page == grid.page && e.kind == PdfElementKind::Text)
        .filter(|e| frame::of_angle(e.text_rotation) == Some(grid.rotation))
        .filter_map(|e| {
            let (b, text) = (e.bounds?, e.text.as_deref()?);
            if text.trim().is_empty() {
                return None;
            }
            let [l, bottom, r, t] =
                frame::to_frame([b.left, b.bottom, b.right, b.top], grid.rotation);
            Some(Line {
                l,
                b: bottom,
                r,
                t,
                text: text.to_owned(),
            })
        })
        .collect();
    runs.sort_by(|x, y| y.t.total_cmp(&x.t).then(x.l.total_cmp(&y.l)));
    let mut out: Vec<Line> = Vec::new();
    for run in runs {
        let joined = out.iter_mut().rev().take(4).find(|line| {
            let overlap = line.t.min(run.t) - line.b.max(run.b);
            overlap >= 0.5 * (line.t - line.b).min(run.t - run.b)
        });
        match joined {
            Some(line) => {
                line.text.push(' ');
                line.text.push_str(&run.text);
                line.l = line.l.min(run.l);
                line.r = line.r.max(run.r);
                line.b = line.b.min(run.b);
                line.t = line.t.max(run.t);
            }
            None => out.push(run),
        }
    }
    out
}

/// Nothing on `side` of the grid (towards the page edge, within its
/// columns) but continuation markers, page numbers and up to
/// `furniture_lines` outermost lines of the page set apart by more than
/// `furniture_gap` line heights.
fn clear(report: &PdfInspection, grid: &PdfTableGrid, side: Side, join: &PdfTableJoin) -> bool {
    if join.between == JoinBetween::Any {
        return true;
    }
    let mut all = lines(report, grid);
    if all.is_empty() {
        return true;
    }
    let mut heights: Vec<f64> = all.iter().map(|l| l.t - l.b).collect();
    heights.sort_by(f64::total_cmp);
    let h = heights[heights.len() / 2];
    // Outermost lines on this side, top-down for Above, bottom-up for Below.
    if side == Side::Above {
        all.sort_by(|x, y| y.t.total_cmp(&x.t));
    } else {
        all.sort_by(|x, y| x.b.total_cmp(&y.b));
    }
    let gap = |a: &Line, b: &Line| match side {
        Side::Above => a.b - b.t,
        Side::Below => b.b - a.t,
    };
    let mut furniture = 0;
    while furniture < join.furniture_lines
        && furniture + 1 < all.len()
        && gap(&all[furniture], &all[furniture + 1]) > join.furniture_gap * h
    {
        furniture += 1;
    }
    let (x0, x1) = (
        grid.x_boundaries[0],
        grid.x_boundaries[grid.x_boundaries.len() - 1],
    );
    let (y0, y1) = (
        grid.y_boundaries[0],
        grid.y_boundaries[grid.y_boundaries.len() - 1],
    );
    all.iter().enumerate().all(|(k, line)| {
        let outside = match side {
            Side::Above => line.b >= y1 - 0.3 * h,
            Side::Below => line.t <= y0 + 0.3 * h,
        };
        let within = line.r > x0 && line.l < x1;
        !outside
            || !within
            || k < furniture
            || marker(&line.text, &join.markers)
            || page_number(&line.text)
    })
}

/// A short line holding a marker: `(continued)`, `Table 3.1 Continued`.
fn marker(text: &str, markers: &[String]) -> bool {
    let lower = text.to_lowercase();
    text.chars().count() <= 80 && markers.iter().any(|m| lower.contains(&m.to_lowercase()))
}

/// True for a short line without letters, such as a page number.
fn page_number(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() <= 10 && !text.chars().any(char::is_alphabetic)
}
