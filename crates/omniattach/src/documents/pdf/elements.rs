// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tables and display equations inside ordinary PDF extraction.
//!
//! The document is inspected once; [`crate::documents::pdf_tables`] and
//! [`crate::documents::pdf_equations`] report which text runs (inspection sequences)
//! each table and equation was built from. The line builder records the
//! runs of every text line, so a line made (mostly) of such runs is
//! replaced: the first one by the table or equation block, the others are
//! dropped. Everything else is extracted as before.
use crate::documents::pdf_equations::PdfEquation;
use crate::documents::pdf_tables::PdfTable;
use crate::documents::{Cell, Document, Options, PdfElementKind, SourceSpan, Table};
use std::collections::BTreeMap;
use std::ops::Range;

/// A table or equation placed into the page text.
pub(super) enum Element {
    /// A table.
    Table(PdfTable),
    /// An equation.
    Equation(PdfEquation),
}

/// Tables and equations of a PDF with the runs they cover.
pub(super) struct Elements {
    /// The tables and equations.
    pub items: Vec<Element>,
    /// Per page: inspection sequence of each text run, in content order.
    page_runs: BTreeMap<u32, Vec<usize>>,
    /// Inspection sequence -> index into `items`.
    owner: BTreeMap<usize, usize>,
    /// Per page: inline math as (inspection sequences, text, LaTeX).
    inline: BTreeMap<u32, Vec<(Vec<usize>, String, String)>>,
    /// Per page: recognized image equations as (image sequence, item).
    images: BTreeMap<u32, Vec<(usize, usize)>>,
    /// Image XObjects replaced by recognized equations.
    pub replaced_images: std::collections::BTreeSet<lopdf::ObjectId>,
}

/// Inline math placed in one line: byte range in the line and LaTeX.
pub(super) type LineMath = Vec<(Range<usize>, String)>;

impl Elements {
    /// Find tables and equations as `options` asks. Failures leave the
    /// ordinary text untouched and are reported as diagnostics.
    pub fn find(
        doc: &mut Document,
        bytes: &[u8],
        pdf: &lopdf::Document,
        options: &Options,
    ) -> Option<Self> {
        if !options.pdf_tables && !options.pdf_equations {
            return None;
        }
        let report =
            match crate::documents::pdf::inspect_pdf_bytes(&doc.source.name, bytes, options) {
                Ok(r) => r,
                Err(e) => {
                    doc.warn(
                        "PDF_ELEMENTS_SKIPPED",
                        format!("Tables and equations not extracted: {e}"),
                    );
                    return None;
                }
            };
        let mut page_runs: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for e in &report.elements {
            if e.kind == PdfElementKind::Text && e.text.as_deref().is_some_and(|t| !t.is_empty()) {
                page_runs.entry(e.anchor.page).or_default().push(e.sequence);
            }
        }
        let mut found = Self {
            items: Vec::new(),
            page_runs,
            owner: BTreeMap::new(),
            inline: BTreeMap::new(),
            images: BTreeMap::new(),
            replaced_images: Default::default(),
        };
        if options.pdf_tables {
            match crate::documents::pdf_tables::tables_from_report(
                &doc.source.name,
                bytes,
                &report,
                None,
                &options.pdf_table_join,
                options,
            ) {
                // One-column or one-row candidates are mostly boxes and
                // frames around prose; they stay text.
                Ok(set) => {
                    for table in set.tables {
                        if table.columns >= 2 && table.rows >= 2 {
                            let sequences = table.source_sequences.clone();
                            found.claim(Element::Table(table), &sequences, false);
                        }
                    }
                }
                Err(e) => doc.warn("PDF_TABLES_SKIPPED", format!("Tables not extracted: {e}")),
            }
        }
        if options.pdf_equations {
            match crate::documents::pdf_equations::equations_from_report(
                bytes, &report, None, options,
            ) {
                Ok(scan) => {
                    let mut inline = Vec::new();
                    let mut pictures = Vec::new();
                    for eq in scan.equations {
                        if eq.image_sequence.is_some() {
                            if eq.display && options.pdf_formula.is_some() {
                                pictures.push(eq);
                            }
                            continue;
                        }
                        if eq.latex.trim().is_empty() {
                            continue;
                        }
                        if eq.display {
                            let sequences = eq.source_sequences.clone();
                            found.claim(Element::Equation(eq), &sequences, true);
                        } else if options.pdf_inline_math && plausible_inline(&eq) {
                            inline.push(eq);
                        }
                    }
                    // Runs already in a table or display stay there.
                    for eq in inline {
                        if !eq
                            .source_sequences
                            .iter()
                            .any(|s| found.owner.contains_key(s))
                        {
                            found.inline.entry(eq.page).or_default().push((
                                eq.source_sequences,
                                eq.text,
                                eq.latex.trim().to_owned(),
                            ));
                        }
                    }
                    if let Some(formula) = &options.pdf_formula {
                        found.recognize(doc, pdf, &report, pictures, formula, options);
                    }
                }
                Err(e) => doc.warn(
                    "PDF_EQUATIONS_SKIPPED",
                    format!("Equations not extracted: {e}"),
                ),
            }
        }
        let (tables, equations) = found.items.iter().fold((0, 0), |(t, q), item| match item {
            Element::Table(_) => (t + 1, q),
            Element::Equation(_) => (t, q + 1),
        });
        if tables + equations > 0 {
            doc.warn(
                "PDF_ELEMENTS",
                format!(
                    "{tables} table(s) and {equations} display equation(s) replace the text \
                     lines they were built from (see pdf-tables-all and pdf-equations)"
                ),
            );
        }
        Some(found)
    }

    /// Recognize image equations with `formula` in one batch; recognized
    /// ones become equation items placed where their image was drawn.
    fn recognize(
        &mut self,
        doc: &mut Document,
        pdf: &lopdf::Document,
        report: &crate::documents::PdfInspection,
        equations: Vec<PdfEquation>,
        formula: &crate::documents::PdfFormula,
        options: &Options,
    ) {
        let limits = crate::documents::pdf_equations::EquationLimits::default();
        let objects: BTreeMap<usize, lopdf::ObjectId> = report
            .elements
            .iter()
            .filter(|e| e.kind == PdfElementKind::Image)
            .filter_map(|e| Some((e.sequence, e.anchor.object_id?)))
            .collect();
        let mut decoded_left = options.limits.archive_bytes;
        let mut batch = Vec::new();
        let mut pending = Vec::new();
        let mut skipped = 0usize;
        for eq in equations.into_iter().take(limits.max_equations) {
            let image = eq
                .image_sequence
                .and_then(|s| objects.get(&s))
                .and_then(|id| match pdf.get_object(*id) {
                    Ok(lopdf::Object::Stream(stream)) => Some((*id, stream)),
                    _ => None,
                })
                .and_then(|(id, stream)| {
                    match crate::documents::pdf_images::raster::extract(
                        stream,
                        &mut decoded_left,
                        limits.max_image_bytes as u64,
                    ) {
                        Ok(crate::documents::pdf_images::raster::ImageData::Encoded(e))
                            if matches!(e.media_type, "image/png" | "image/jpeg") =>
                        {
                            Some((id, e))
                        }
                        _ => None,
                    }
                });
            match image {
                Some((id, encoded)) => {
                    batch.push(crate::documents::PdfFormulaImage {
                        page: eq.page,
                        media_type: encoded.media_type.into(),
                        bytes: encoded.bytes,
                    });
                    pending.push((id, eq));
                }
                None => skipped += 1,
            }
        }
        if skipped > 0 {
            doc.warn(
                "PDF_IMAGE_EQUATIONS_UNREADABLE",
                format!(
                    "{skipped} equation image(s) could not be decoded to PNG/JPEG; they stay images"
                ),
            );
        }
        if batch.is_empty() {
            return;
        }
        let results = match (formula.0)(&batch) {
            Ok(r) if r.len() == batch.len() => r,
            Ok(_) => {
                doc.warn(
                    "PDF_IMAGE_EQUATIONS_SKIPPED",
                    "formula recognizer returned a different number of results; images kept",
                );
                return;
            }
            Err(e) => {
                doc.warn(
                    "PDF_IMAGE_EQUATIONS_SKIPPED",
                    format!("Image equations not recognized: {e}"),
                );
                return;
            }
        };
        let (mut recognized, mut failed) = (0usize, 0usize);
        for ((id, mut eq), result) in pending.into_iter().zip(results) {
            let latex = match &result {
                Ok(latex) => crate::documents::pdf_equations::math_body(latex),
                Err(_) => "",
            };
            if latex.is_empty() || latex.len() > limits.max_latex_bytes {
                failed += 1;
                continue;
            }
            eq.latex = latex.to_owned();
            eq.warnings
                .push("LaTeX recognized from an image by the formula worker".into());
            let (page, sequence) = (eq.page, eq.image_sequence.unwrap_or_default());
            let index = self.items.len();
            // The number beside the image belongs to the equation.
            for s in &eq.source_sequences {
                self.owner.entry(*s).or_insert(index);
            }
            self.items.push(Element::Equation(eq));
            self.images.entry(page).or_default().push((sequence, index));
            self.replaced_images.insert(id);
            recognized += 1;
        }
        // An image object drawn elsewhere too (a figure) stays an image.
        let recognized_at: Vec<usize> = self.images.values().flatten().map(|(s, _)| *s).collect();
        self.replaced_images.retain(|id| {
            objects
                .iter()
                .filter(|(_, o)| *o == id)
                .all(|(s, _)| recognized_at.contains(s))
        });
        doc.warn(
            "PDF_IMAGE_EQUATIONS",
            format!(
                "{recognized} equation image(s) replaced by recognized LaTeX; {failed} not \
                 recognized (kept as images)"
            ),
        );
    }

    /// Recognized image equations of `page` as (line index, item): each is
    /// placed before the first line holding text drawn after its image
    /// (content order), or after the last line.
    pub fn image_slots(
        &self,
        page: u32,
        run_count: usize,
        line_runs: &[Vec<usize>],
    ) -> Vec<(usize, usize)> {
        let Some(images) = self.images.get(&page) else {
            return Vec::new();
        };
        let none = Vec::new();
        let sequences = self.page_runs.get(&page).unwrap_or(&none);
        let lines = line_runs.len();
        let mut out: Vec<(usize, usize)> = images
            .iter()
            .map(|(image, item)| {
                let line = if sequences.len() == run_count {
                    sequences
                        .iter()
                        .position(|s| s > image)
                        .and_then(|run| {
                            line_runs
                                .iter()
                                .position(|runs| runs.iter().any(|r| *r >= run))
                        })
                        .unwrap_or(lines)
                } else {
                    lines
                };
                (line, *item)
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// Record `item` as the owner of `sequences`; with `yield_to_others`,
    /// nothing is claimed when any of them already has an owner (a table
    /// wins over an equation inside it).
    fn claim(&mut self, item: Element, sequences: &[usize], yield_to_others: bool) {
        if sequences.is_empty()
            || (yield_to_others && sequences.iter().any(|s| self.owner.contains_key(s)))
        {
            return;
        }
        let index = self.items.len();
        self.items.push(item);
        for s in sequences {
            self.owner.entry(*s).or_insert(index);
        }
    }

    /// Per line of `page`, the element that owns at least half of its runs.
    /// `None` for every line when the page's runs do not match the
    /// inspection (then the page is left as text).
    pub fn line_owners(
        &self,
        page: u32,
        run_count: usize,
        line_runs: &[Vec<usize>],
    ) -> Vec<Option<usize>> {
        let none = vec![None; line_runs.len()];
        let Some(sequences) = self.page_runs.get(&page) else {
            return none;
        };
        if sequences.len() != run_count {
            return none;
        }
        line_runs
            .iter()
            .map(|runs| {
                let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
                for r in runs {
                    if let Some(owner) = sequences.get(*r).and_then(|s| self.owner.get(s)) {
                        *counts.entry(*owner).or_default() += 1;
                    }
                }
                counts
                    .into_iter()
                    .max_by_key(|(_, n)| *n)
                    .filter(|(_, n)| !runs.is_empty() && 2 * n >= runs.len())
                    .map(|(owner, _)| owner)
            })
            .collect()
    }

    /// Per line of `page`, the inline math found in it. An equation is
    /// placed only when all its runs are on one line and its text (spaces
    /// ignored) occurs where those runs are; otherwise it stays text.
    pub fn line_math(
        &self,
        page: u32,
        run_count: usize,
        line_runs: &[Vec<usize>],
        line_ranges: &[Vec<Range<usize>>],
        lines: &[String],
    ) -> Vec<LineMath> {
        let mut out = vec![Vec::new(); lines.len()];
        let (Some(sequences), Some(inline)) = (self.page_runs.get(&page), self.inline.get(&page))
        else {
            return out;
        };
        if sequences.len() != run_count
            || line_runs.len() != lines.len()
            || line_ranges.len() != lines.len()
        {
            return out;
        }
        let run_of: BTreeMap<usize, usize> =
            sequences.iter().enumerate().map(|(i, s)| (*s, i)).collect();
        let mut place: BTreeMap<usize, (usize, Range<usize>)> = BTreeMap::new();
        for (line, (runs, ranges)) in line_runs.iter().zip(line_ranges).enumerate() {
            for (run, range) in runs.iter().zip(ranges) {
                place.insert(*run, (line, range.clone()));
            }
        }
        for (eq_sequences, text, latex) in inline {
            let spots: Option<Vec<&(usize, Range<usize>)>> = eq_sequences
                .iter()
                .map(|s| run_of.get(s).and_then(|r| place.get(r)))
                .collect();
            let Some(spots) = spots.filter(|s| !s.is_empty()) else {
                continue;
            };
            let line = spots[0].0;
            if spots.iter().any(|(l, _)| *l != line) {
                continue;
            }
            let from = spots.iter().map(|(_, r)| r.start).min().unwrap_or(0);
            let to = spots.iter().map(|(_, r)| r.end).max().unwrap_or(0);
            let Some(found) = find_ignoring_spaces(&lines[line], from..to, text) else {
                continue;
            };
            let spans = &mut out[line];
            if spans
                .iter()
                .any(|(r, _): &(Range<usize>, String)| r.start < found.end && found.start < r.end)
            {
                continue;
            }
            spans.push((found, latex.clone()));
        }
        for spans in &mut out {
            spans.sort_by_key(|(r, _)| r.start);
        }
        out
    }

    /// Add element `index` to the document at the current position.
    pub fn emit(&self, doc: &mut Document, index: usize, options: &Options) -> crate::Result<()> {
        if doc.blocks.len() >= options.limits.blocks {
            return Err(crate::Error::Limit("PDF blocks".into()));
        }
        match &self.items[index] {
            Element::Table(table) => table_block(
                doc,
                table.plain_cells(),
                table.first_row_is_header,
                table.columns,
                table.page,
                options,
            )?,
            Element::Equation(eq) => doc.paragraph(
                crate::documents::BlockKind::Equation {
                    number: eq.number.clone(),
                },
                eq.latex.trim().to_owned(),
                SourceSpan {
                    page: Some(eq.page),
                    ..Default::default()
                },
            ),
        }
        Ok(())
    }

    /// Whether `page` holds part of a table that spans several pages (its
    /// "(continued)" captions are dropped).
    pub fn continued_on(&self, page: u32) -> bool {
        self.items.iter().any(|item| {
            matches!(item, Element::Table(t)
                if t.page != t.end_page && t.parts.iter().any(|p| p.page == page))
        })
    }
}

/// Add a table from plain cells (first row the header when `header`).
fn table_block(
    doc: &mut Document,
    mut cells: Vec<Vec<String>>,
    header: bool,
    width: usize,
    page: u32,
    options: &Options,
) -> crate::Result<()> {
    let head = if header && !cells.is_empty() {
        Some(cells.remove(0))
    } else {
        None
    };
    if (cells.len() + 1).saturating_mul(width) > options.limits.cells {
        return Err(crate::Error::Limit("PDF table cells".into()));
    }
    let columns = match head {
        Some(h) => h,
        None => (1..=width).map(|i| format!("column_{i}")).collect(),
    };
    let rows = cells
        .into_iter()
        .map(|row| {
            let mut row: Vec<Cell> = row.into_iter().map(Cell::text).collect();
            row.resize(width, Cell::default());
            row
        })
        .collect();
    doc.add_table(Table {
        id: String::new(),
        name: None,
        columns,
        has_header: header,
        rows,
        source: SourceSpan {
            page: Some(page),
            ..Default::default()
        },
    });
    Ok(())
}

/// Add a table found on an OCR page.
pub(super) fn add_table(
    doc: &mut Document,
    table: &crate::documents::pdf_tables::PdfTableConversion,
    page: u32,
    options: &Options,
) -> crate::Result<()> {
    if doc.blocks.len() >= options.limits.blocks {
        return Err(crate::Error::Limit("PDF blocks".into()));
    }
    let cells = table.plain_cells();
    let width = table.grid.x_boundaries.len().saturating_sub(1);
    table_block(doc, cells, table.first_row_is_header, width, page, options)?;
    if let Some(block) = doc.blocks.last_mut() {
        block.source.path = Some("ocr".into());
    }
    if let Some(t) = doc.tables.last_mut() {
        t.source.path = Some("ocr".into());
    }
    Ok(())
}

/// Inline candidates worth showing as math: not text hidden in figures
/// (`<latexit sha1_base64=...>` from TikZ/LaTeXiT exports) and not long.
fn plausible_inline(eq: &PdfEquation) -> bool {
    eq.text.chars().count() <= 160 && !eq.text.contains("latexit") && !eq.latex.contains("latexit")
}

/// The byte range in `line`, inside `within`, whose characters equal those
/// of `needle` when whitespace is ignored on both sides.
fn find_ignoring_spaces(line: &str, within: Range<usize>, needle: &str) -> Option<Range<usize>> {
    let want: Vec<char> = needle.chars().filter(|c| !c.is_whitespace()).collect();
    let region = line.get(within.clone())?;
    if want.is_empty() {
        return None;
    }
    let chars: Vec<(usize, char)> = region
        .char_indices()
        .filter(|(_, c)| !c.is_whitespace())
        .collect();
    let at = chars
        .windows(want.len())
        .position(|w| w.iter().map(|(_, c)| *c).eq(want.iter().copied()))?;
    let (first, _) = chars[at];
    let (last, c) = chars[at + want.len() - 1];
    Some(within.start + first..within.start + last + c.len_utf8())
}

/// A caption that only says a table continues: `(continued)`, `Table 1.1
/// (continued)`, `Table 3.1 Continued` (a marker, plus at most the word
/// "table", numbers and punctuation).
pub(super) fn continuation_marker(text: &str, options: &Options) -> bool {
    if text.contains('\n') || text.chars().count() > 80 {
        return false;
    }
    let mut rest = text.to_lowercase();
    let mut found = false;
    for marker in &options.pdf_table_join.markers {
        let marker = marker.to_lowercase();
        if rest.contains(&marker) {
            found = true;
            rest = rest.replace(&marker, " ");
        }
    }
    found
        && rest
            .replace("table", " ")
            .chars()
            .all(|c| c.is_whitespace() || c.is_ascii_digit() || c.is_ascii_punctuation())
}
