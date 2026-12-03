// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Page-local table discovery and candidate conversion.
//!
//! Strict detectors, selected by the page's painting style, run first:
//! - [`PdfTableDetector::StrokedGrid`]: one stroked path of full-span rulings.
//! - [`PdfTableDetector::FilledGrid`]: thin filled rectangles forming closed bands.
//! - [`PdfTableDetector::OpenRows`]: filled rules without outer borders, with row spans.
//!
//! They reject XObjects (`Do`), clips they cannot prove harmless, mixed
//! painting and non-default page Rotate/UserUnit. When they decline or find
//! nothing, [`PdfTableDetector::Layout`] infers tables from any visible rules
//! plus text alignment, in upright and rotated reading frames.
use super::paths::number;
use super::{
    DISCOVERY_SCHEMA, MAX_CANDIDATES, PdfTableConversion, PdfTableGrid, PdfTableSpan,
    PdfTextAssignment, convert_inspection, filled, frame, invalid, layout, limit, rules, stroked,
};
use crate::{Error, Options, PdfElementKind, PdfInspection, Result};
use lopdf::content::Content;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};

/// Which detector produced a candidate.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PdfTableDetector {
    /// A grid drawn with stroked lines.
    StrokedGrid,
    /// A grid drawn with thin filled rectangles.
    FilledGrid,
    /// Horizontal rules without vertical ones.
    OpenRows,
    /// Rules plus text alignment; boundaries are inferred.
    Layout,
    /// [`Self::Layout`] on OCR words and raster rulings of a scanned page.
    OcrLayout,
}

impl PdfTableDetector {
    /// A short note on how a detector found its tables.
    pub(crate) fn note(self) -> &'static str {
        match self {
            Self::StrokedGrid => "Detected from one stroked grid path",
            Self::FilledGrid => {
                "Detected from thin filled rulings; full-width section rows become separate candidates"
            }
            Self::OpenRows => {
                "Open-sided table: outer edges inferred from horizontal rules; merged cells are row spans only"
            }
            Self::Layout => {
                "Layout table: bounded by horizontal rules; columns from vertical rules or text alignment, \
                 rows from rules and text lines; merged cells are not detected"
            }
            Self::OcrLayout => {
                "OCR layout table: words and rulings recognized from a page image; text may contain OCR errors"
            }
        }
    }

    /// Inferred grids place text by centre; drawn grids require containment.
    pub fn text_assignment(self) -> PdfTextAssignment {
        match self {
            Self::Layout | Self::OcrLayout => PdfTextAssignment::Centre,
            _ => PdfTextAssignment::Contained,
        }
    }
}

/// A discovered grid. `candidate` is one-based and page-local; it is only
/// valid for the same input bytes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PdfTableCandidate {
    /// Index of the candidate on the page.
    pub candidate: usize,
    /// The detector that found it.
    pub detector: PdfTableDetector,
    /// Page number.
    pub page: u32,
    /// Column boundaries, left to right.
    pub x_boundaries: Vec<f64>,
    /// Row boundaries.
    pub y_boundaries: Vec<f64>,
    /// Merged cells, if any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cell_spans: Vec<PdfTableSpan>,
    /// Reading frame of the boundaries; see [`PdfTableGrid::rotation`].
    #[serde(default, skip_serializing_if = "super::is_zero")]
    pub rotation: u16,
}

impl PdfTableCandidate {
    /// The candidate as a grid for conversion.
    pub fn grid(&self) -> PdfTableGrid {
        PdfTableGrid {
            page: self.page,
            x_boundaries: self.x_boundaries.clone(),
            y_boundaries: self.y_boundaries.clone(),
            cell_spans: self.cell_spans.clone(),
            rotation: self.rotation,
            text_assignment: self.detector.text_assignment(),
        }
    }
}

/// The table candidates found on one PDF page.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PdfTableDiscovery {
    /// Version of the result format.
    pub schema_version: String,
    /// Name of the PDF file.
    pub source: String,
    /// SHA-256 hash of the PDF.
    pub source_sha256: String,
    /// Page number.
    pub page: u32,
    /// The candidates found.
    pub candidates: Vec<PdfTableCandidate>,
    /// Notes, such as why the strict detectors declined.
    pub warnings: Vec<String>,
}

/// Discover candidates on one page of a PDF held in memory. No OCR or model.
pub fn discover_pdf_tables_bytes(
    name: &str,
    bytes: &[u8],
    page: u32,
    options: &Options,
) -> Result<PdfTableDiscovery> {
    discover(name, bytes, page, options, None, None)
}

/// The table candidates of one page: the strict detectors first, then the layout detector when
/// they find nothing or decline.
pub(super) fn discover(
    name: &str,
    bytes: &[u8],
    page: u32,
    options: &Options,
    report: Option<&PdfInspection>,
    loaded: Option<&lopdf::Document>,
) -> Result<PdfTableDiscovery> {
    if bytes.len() > options.limits.input_bytes {
        return Err(limit("input bytes"));
    }
    let owned;
    let pdf = match loaded {
        Some(pdf) => pdf,
        None => {
            owned = load(bytes, options)?;
            &owned
        }
    };
    let PageContent {
        mut content,
        default_page,
        media_box,
    } = page_of(pdf, page, options)?;
    // Tables drawn inside Form XObjects (Word, InDesign and many
    // converters wrap page content in forms) are read like page content.
    if let Some(&id) = pdf.get_pages().get(&page) {
        expand_forms(pdf, id, &mut content, false, options)?;
    }
    let strict = if default_page {
        strict(&content, page, options)
    } else {
        Err(invalid("non-default page rotation or UserUnit unsupported"))
    };
    let mut warnings = Vec::new();
    let candidates = match strict {
        Ok((grids, detector)) if !grids.is_empty() => {
            warnings.push(
                "Vector rulings in page content and table-like Form XObjects; no images, scanned \
                 tables or cross-page joins"
                    .to_string(),
            );
            warnings.push(detector.note().into());
            grids
                .into_iter()
                .map(|g| (detector, 0, g.x_boundaries, g.y_boundaries, g.cell_spans))
                .collect::<Vec<_>>()
        }
        Err(Error::LimitExceeded(m)) => return Err(Error::LimitExceeded(m)),
        declined => {
            if let Err(e) = declined {
                warnings.push(format!("Strict ruled-grid detectors declined: {e}"));
            }
            let owned;
            let report = match report {
                Some(r) => r,
                None => {
                    owned = crate::inspect_pdf_bytes(name, bytes, options)?;
                    &owned
                }
            };
            let found = layout_tables(&content, media_box, report, page, options)?;
            warnings.push(
                "Layout detection: rules from any painting style (Form XObjects included) plus \
                 text alignment; images are ignored and cross-page joins are not made"
                    .into(),
            );
            if found.is_empty() && !has_text(report, page) {
                warnings.push(
                    "Page has no native text; scanned tables need the OCR path (pdf_tables::ocr)"
                        .into(),
                );
            } else if !found.is_empty() {
                warnings.push(PdfTableDetector::Layout.note().into());
            }
            found
                .into_iter()
                .map(|(rotation, t)| (PdfTableDetector::Layout, rotation, t.xs, t.ys, Vec::new()))
                .collect()
        }
    };
    if candidates.len() > MAX_CANDIDATES {
        return Err(limit("table candidates"));
    }
    let candidates = candidates
        .into_iter()
        .enumerate()
        .map(
            |(index, (detector, rotation, xs, ys, spans))| PdfTableCandidate {
                candidate: index + 1,
                detector,
                page,
                x_boundaries: xs,
                y_boundaries: ys,
                cell_spans: spans,
                rotation,
            },
        )
        .collect::<Vec<_>>();
    Ok(PdfTableDiscovery {
        schema_version: DISCOVERY_SCHEMA.into(),
        source: name.into(),
        source_sha256: format!("{:x}", Sha256::digest(bytes)),
        page,
        candidates,
        warnings,
    })
}

/// Runs the strict detectors (filled rulings, open rows, stroked grid) on a page's content.
fn strict(
    content: &Content,
    page: u32,
    options: &Options,
) -> Result<(Vec<PdfTableGrid>, PdfTableDetector)> {
    if filled::applies(content) {
        let (grids, open) = filled::discover(content, page, options)?;
        let detector = if open {
            PdfTableDetector::OpenRows
        } else {
            PdfTableDetector::FilledGrid
        };
        Ok((grids, detector))
    } else {
        Ok((
            stroked::discover(content, page, options)?,
            PdfTableDetector::StrokedGrid,
        ))
    }
}

/// True when the page has non-empty text in the inspection report.
fn has_text(report: &PdfInspection, page: u32) -> bool {
    report.elements.iter().any(|e| {
        e.anchor.page == page
            && e.kind == PdfElementKind::Text
            && e.text.as_deref().is_some_and(|t| !t.trim().is_empty())
    })
}

/// Layout tables in every reading frame worth trying, top-down per frame.
fn layout_tables(
    content: &Content,
    media_box: Option<[f64; 4]>,
    report: &PdfInspection,
    page: u32,
    options: &Options,
) -> Result<Vec<(u16, layout::Table)>> {
    let page_rules = rules::collect(content, options, media_box)?;
    let mut out = Vec::new();
    for rotation in frame::frames(&report.elements, page) {
        let boxes: Vec<layout::Box4> = report
            .elements
            .iter()
            .filter(|e| {
                e.anchor.page == page
                    && e.kind == PdfElementKind::Text
                    && e.text.as_deref().is_some_and(|t| !t.trim().is_empty())
                    && frame::of_angle(e.text_rotation) == Some(rotation)
            })
            .filter_map(|e| e.bounds)
            .map(|b| frame::to_frame([b.left, b.bottom, b.right, b.top], rotation))
            .collect();
        let frame_rules: Vec<_> = page_rules.iter().map(|r| r.rotated(rotation)).collect();
        for t in layout::tables(&frame_rules, &boxes, layout::NATIVE) {
            if (t.xs.len() - 1) * (t.ys.len() - 1) <= options.limits.cells.min(super::MAX_CELLS) {
                out.push((rotation, t));
            }
        }
    }
    Ok(out)
}

/// Path variant; reads the input once within the configured size limit.
pub fn discover_pdf_tables(
    path: impl AsRef<Path>,
    page: u32,
    options: &Options,
) -> Result<PdfTableDiscovery> {
    let path = path.as_ref();
    discover_pdf_tables_bytes(
        &path.to_string_lossy(),
        &read(path, options)?,
        page,
        options,
    )
}

/// Re-discover candidate `candidate` (one-based) and convert it from the
/// same bytes.
pub fn convert_pdf_table_bytes(
    name: &str,
    bytes: &[u8],
    page: u32,
    candidate: usize,
    options: &Options,
) -> Result<PdfTableConversion> {
    let index = candidate
        .checked_sub(1)
        .ok_or_else(|| invalid("candidate numbers are one-based"))?;
    if bytes.len() > options.limits.input_bytes {
        return Err(limit("input bytes"));
    }
    let report = crate::inspect_pdf_bytes(name, bytes, options)?;
    let discovery = discover(name, bytes, page, options, Some(&report), None)?;
    let selected = discovery
        .candidates
        .get(index)
        .ok_or_else(|| invalid("candidate not found"))?;
    let mut result = convert_inspection(&report, &selected.grid(), options)?;
    result.warnings.push(selected.detector.note().into());
    Ok(result)
}

/// Path variant of [`convert_pdf_table_bytes`]. Writes nothing.
pub fn convert_pdf_table(
    path: impl AsRef<Path>,
    page: u32,
    candidate: usize,
    options: &Options,
) -> Result<PdfTableConversion> {
    let path = path.as_ref();
    convert_pdf_table_bytes(
        &path.to_string_lossy(),
        &read(path, options)?,
        page,
        candidate,
        options,
    )
}

/// Reads a PDF file within the input limit.
pub(super) fn read(path: &Path, options: &Options) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("PDF input is not a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(options.limits.input_bytes.saturating_add(1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > options.limits.input_bytes {
        return Err(limit("input bytes"));
    }
    Ok(bytes)
}

/// Decoded content of one page.
struct PageContent {
    /// The page's decoded content stream.
    content: Content,
    /// Rotate and UserUnit are defaults.
    default_page: bool,
    /// The page's media box, if valid.
    media_box: Option<[f64; 4]>,
}

/// Loads a PDF within the size limits.
pub(super) fn load(bytes: &[u8], options: &Options) -> Result<lopdf::Document> {
    let max_bytes = options.limits.archive_bytes.min(usize::MAX as u64) as usize;
    let pdf = lopdf::Document::load_mem_with_options(
        bytes,
        lopdf::LoadOptions {
            max_decompressed_size: Some(max_bytes),
            ..Default::default()
        },
    )
    .map_err(|e| Error::Parse(format!("PDF: {e}")))?;
    if pdf.is_encrypted() {
        return Err(invalid("encrypted PDF unsupported"));
    }
    if pdf.get_pages().len() > options.limits.blocks {
        return Err(limit("PDF pages"));
    }
    Ok(pdf)
}

/// Horizontal and vertical rules of `pages` (all pages when empty), for
/// detectors outside the table code. Rotated or scaled pages are skipped.
pub(crate) fn page_rules(
    bytes: &[u8],
    pages: &[u32],
    options: &Options,
) -> Result<std::collections::BTreeMap<u32, Option<Vec<super::rules::Rule>>>> {
    let pdf = load(bytes, options)?;
    let wanted: Vec<u32> = if pages.is_empty() {
        pdf.get_pages().keys().copied().collect()
    } else {
        pages.to_vec()
    };
    let mut out = std::collections::BTreeMap::new();
    let ids = pdf.get_pages();
    for page in wanted {
        let mut content = page_of(&pdf, page, options)?;
        if !content.default_page {
            continue;
        }
        if let Some(&id) = ids.get(&page) {
            expand_forms(&pdf, id, &mut content.content, true, options)?;
        }
        // A page with more rules than the limit (dense plots) gets none;
        // the caller reports it instead of failing the document.
        match super::rules::collect_raw(&content.content, options, content.media_box) {
            Ok(rules) => {
                out.insert(page, Some(rules));
            }
            Err(Error::LimitExceeded(_)) => {
                out.insert(page, None);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// Replace `Do` of Form XObjects by `q <Matrix> cm <form content> Q`, so
/// paths drawn inside forms (common for arXiv-stamped pages) are seen.
/// Replace Form XObject calls by their content (wrapped in `q`, the form
/// `Matrix`, `Q`); with `masks`, image masks become filled unit squares
/// (dvips/Ghostscript rules). Image XObjects stay `Do` operations.
fn inline_forms(
    pdf: &lopdf::Document,
    operations: Vec<lopdf::content::Operation>,
    resources: Option<&lopdf::Dictionary>,
    masks: bool,
    depth: usize,
    budget: &mut usize,
) -> Result<Vec<lopdf::content::Operation>> {
    use lopdf::{Object, content::Operation};
    let resolve = |o: &Object| -> Option<Object> {
        match o {
            Object::Reference(r) => pdf.get_object(*r).ok().cloned(),
            other => Some(other.clone()),
        }
    };
    let xobjects = resources
        .and_then(|r| r.get(b"XObject").ok())
        .and_then(resolve)
        .and_then(|o| o.as_dict().ok().cloned());
    let mask = |d: &lopdf::Dictionary| {
        [b"ImageMask".as_slice(), b"IM".as_slice()]
            .iter()
            .any(|k| matches!(d.get(k), Ok(Object::Boolean(true))))
    };
    // An image mask paints its unit square: dvips/Ghostscript rules.
    let unit_square = || {
        let n = |v: i64| Object::Integer(v);
        [
            Operation::new("re", vec![n(0), n(0), n(1), n(1)]),
            Operation::new("f", vec![]),
        ]
    };
    let mut out = Vec::with_capacity(operations.len());
    for op in operations {
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| limit("content operations"))?;
        if masks
            && op.operator == "BI"
            && let Some(Object::Stream(image)) = op.operands.first()
        {
            if mask(&image.dict) {
                out.extend(unit_square());
            }
            continue;
        }
        let image_mask = (masks && op.operator == "Do")
            .then(|| op.operands.first().and_then(|n| n.as_name().ok()))
            .flatten()
            .and_then(|name| xobjects.as_ref()?.get(name).ok()?.as_reference().ok())
            .and_then(|id| pdf.get_object(id).ok()?.as_stream().ok())
            .is_some_and(|s| mask(&s.dict));
        if image_mask {
            out.extend(unit_square());
            continue;
        }
        let form = (op.operator == "Do" && depth < 8)
            .then(|| op.operands.first().and_then(|n| n.as_name().ok()))
            .flatten()
            .and_then(|name| xobjects.as_ref()?.get(name).ok()?.as_reference().ok())
            .and_then(|id| pdf.get_object(id).ok()?.as_stream().ok())
            .filter(|s| {
                s.dict.get(b"Subtype").and_then(|t| t.as_name()).ok() == Some(b"Form".as_slice())
            });
        let Some(stream) = form else {
            out.push(op);
            continue;
        };
        let data = match stream.decompressed_content() {
            Ok(d) => d,
            Err(_) => stream.content.clone(),
        };
        let Ok(inner) = Content::decode(&data) else {
            continue;
        };
        // For tables (`!masks`), only forms drawn like tables: straight
        // horizontal/vertical lines and rectangles, no images or nested
        // forms. Figures (plots, image grids, heatmaps) stay out.
        if !masks && !table_like(&inner.operations) {
            out.push(op);
            continue;
        }
        let own = stream
            .dict
            .get(b"Resources")
            .ok()
            .and_then(resolve)
            .and_then(|o| o.as_dict().ok().cloned());
        let inner = inline_forms(
            pdf,
            inner.operations,
            own.as_ref().or(resources),
            masks,
            depth + 1,
            budget,
        )?;
        out.push(Operation::new("q", vec![]));
        if let Ok(Object::Array(m)) = stream.dict.get(b"Matrix")
            && m.len() == 6
        {
            out.push(Operation::new("cm", m.clone()));
        }
        out.extend(inner);
        out.push(Operation::new("Q", vec![]));
    }
    Ok(out)
}

/// Whether every path in `operations` is made of horizontal or vertical
/// segments and rectangles (no curves, no diagonals) and nothing invokes
/// an XObject or inline image.
fn table_like(operations: &[lopdf::content::Operation]) -> bool {
    let number = |o: &lopdf::Object| {
        o.as_float()
            .ok()
            .map(f64::from)
            .or_else(|| o.as_i64().ok().map(|v| v as f64))
    };
    let mut current: Option<(f64, f64)> = None;
    for op in operations {
        let a = &op.operands;
        match op.operator.as_str() {
            "c" | "v" | "y" | "Do" | "BI" => return false,
            "m" => current = a.first().and_then(number).zip(a.get(1).and_then(number)),
            "l" => {
                let next = a.first().and_then(number).zip(a.get(1).and_then(number));
                if let (Some((x0, y0)), Some((x1, y1))) = (current, next)
                    && (x1 - x0).abs() > 0.5
                    && (y1 - y0).abs() > 0.5
                {
                    return false;
                }
                current = next;
            }
            _ => {}
        }
    }
    true
}

/// Inline the Form XObjects of page `id` into `content` (see [`inline_forms`]).
fn expand_forms(
    pdf: &lopdf::Document,
    id: lopdf::ObjectId,
    content: &mut Content,
    masks: bool,
    options: &Options,
) -> Result<()> {
    let (direct, inherited) = pdf
        .get_page_resources(id)
        .map_err(|e| Error::Parse(e.to_string()))?;
    let resources = direct.cloned().or_else(|| {
        inherited
            .first()
            .and_then(|r| pdf.get_dictionary(*r).ok().cloned())
    });
    let mut budget = options.limits.xml_nodes as usize;
    let operations = std::mem::take(&mut content.operations);
    content.operations = inline_forms(pdf, operations, resources.as_ref(), masks, 0, &mut budget)?;
    Ok(())
}

/// The content of one page, with its Form XObjects and frame.
fn page_of(pdf: &lopdf::Document, page: u32, options: &Options) -> Result<PageContent> {
    let parse = |e: lopdf::Error| Error::Parse(e.to_string());
    let max_bytes = options.limits.archive_bytes.min(usize::MAX as u64) as usize;
    let pages = pdf.get_pages();
    let id = *pages
        .get(&page)
        .ok_or_else(|| invalid("page not found; pages are one-based"))?;
    // Rotate and UserUnit are inheritable; walk the page tree upwards.
    let mut dictionary = pdf.get_dictionary(id).map_err(parse)?;
    let mut default_page = true;
    let mut media_box = None;
    for depth in 0..32 {
        if media_box.is_none()
            && let Ok(lopdf::Object::Array(a)) = dictionary.get(b"MediaBox")
            && a.len() == 4
            && let Ok(v) = a.iter().map(number).collect::<Result<Vec<f64>>>()
        {
            media_box = Some([
                v[0].min(v[2]),
                v[1].min(v[3]),
                v[0].max(v[2]),
                v[1].max(v[3]),
            ]);
        }
        for (key, expected) in [(b"Rotate".as_slice(), 0.0), (b"UserUnit".as_slice(), 1.0)] {
            if let Ok(v) = dictionary.get(key)
                && number(v)? != expected
            {
                default_page = false;
            }
        }
        let Ok(parent) = dictionary.get(b"Parent") else {
            break;
        };
        if depth == 31 {
            return Err(invalid("page ancestry limit"));
        }
        dictionary = pdf
            .get_dictionary(parent.as_reference().map_err(parse)?)
            .map_err(parse)?;
    }
    let data = pdf
        .get_page_content_with_limit(id, max_bytes)
        .map_err(parse)?;
    Ok(PageContent {
        content: Content::decode(&data).map_err(parse)?,
        default_page,
        media_box,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The input limit is checked before parsing.
    #[test]
    fn input_limit_checked_before_parse() {
        let mut o = Options::default();
        o.limits.input_bytes = 0;
        assert!(matches!(
            discover_pdf_tables_bytes("x", b"x", 1, &o),
            Err(Error::LimitExceeded(_))
        ));
    }

    /// Candidate number 0 is rejected.
    #[test]
    fn zero_candidate_rejected() {
        assert!(convert_pdf_table_bytes("x", b"", 1, 0, &Options::default()).is_err());
    }

    /// Candidate JSON without spans reads as no spans.
    #[test]
    fn candidate_json_without_spans_defaults_to_none() {
        let c: PdfTableCandidate = serde_json::from_str(
            r#"{"candidate":1,"detector":"stroked_grid","page":1,"x_boundaries":[0,10],"y_boundaries":[0,10]}"#,
        )
        .unwrap();
        assert!(c.cell_spans.is_empty());
        assert!(!serde_json::to_string(&c).unwrap().contains("cell_spans"));
    }
}
