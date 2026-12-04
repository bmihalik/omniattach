// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! PDF reader: text lines per page with page furniture removed, paragraphs, outline headings,
//! images, and in place of their text the tables and equations found by the element detectors;
//! also the raw content inspection report.

use crate::documents::{
    BlockKind, Diagnostic, Document, Error, Options, Result, Source, SourceSpan,
};
use std::collections::{BTreeMap, BTreeSet};

mod elements;

pub(crate) mod lines;

pub use lines::{PdfBounds, PdfElement, PdfElementAnchor, PdfElementKind};
/// Most bookmark entries read from the outline.
const MAX_OUTLINE_ITEMS: usize = 10_000;
/// Deepest bookmark nesting followed.
const MAX_OUTLINE_DEPTH: u32 = 32;

/// Raw content-order inventory, separate from canonical text/Markdown extraction.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct PdfInspection {
    /// Version of the report format.
    pub schema_version: String,
    /// Facts about the PDF file.
    pub source: Source,
    /// Number of pages.
    pub page_count: usize,
    /// The coordinate system of the bounds.
    pub coordinate_space: String,
    /// The elements found, in page order.
    pub elements: Vec<PdfElement>,
    /// Warnings found while reading.
    pub diagnostics: Vec<Diagnostic>,
}

impl PdfInspection {
    /// The inspection report as indented JSON.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }
}

/// Loads a PDF within the input limit; encrypted files are rejected.
fn load_pdf(bytes: &[u8], options: &Options) -> Result<lopdf::Document> {
    if bytes.len() as u64 > options.limits.input_bytes {
        return Err(Error::Limit("input bytes".into()));
    }
    let pdf = lopdf::Document::load_mem_with_options(
        bytes,
        lopdf::LoadOptions {
            max_decompressed_size: Some(
                options.limits.archive_bytes.min(usize::MAX as u64) as usize
            ),
            ..Default::default()
        },
    )
    .map_err(|e| Error::Parse(format!("PDF: {e}")))?;
    if pdf.is_encrypted() {
        return Err(Error::InvalidInput(
            "encrypted PDF is unsupported; decrypt explicitly before extraction".into(),
        ));
    }
    Ok(pdf)
}

/// Collect raw runs/image occurrences and heuristic hints; this does not recognize equations/tables.
pub(crate) fn inspect_pdf_bytes(
    name: &str,
    bytes: &[u8],
    options: &Options,
) -> Result<PdfInspection> {
    use sha2::{Digest, Sha256};
    let pdf = load_pdf(bytes, options)?;
    let pages = pdf.get_pages();
    if pages.len() > options.limits.blocks {
        return Err(Error::Limit("PDF pages".into()));
    }
    let mut report=PdfInspection {schema_version:"omniattach/pdf-inspection/0.1".into(),source:Source {name:name.into(),sha256:format!("{:x}",Sha256::digest(bytes)),byte_length:bytes.len(),encoding:None},page_count:pages.len(),coordinate_space:"PDF user space after content transforms; unclipped; page CropBox/Rotate/UserUnit not normalized".into(),elements:Vec::new(),diagnostics:vec![Diagnostic {code:"LFE_INSPECTION_SCOPE".into(),message:"Raw content-stream traversal order, not reconstructed visual reading order. Text runs include furniture and are not dehyphenated or reflowed. Equation/table entries are overlapping hints, not replacements for source text or recognized structures. Image XObjects remain unclassified; inline-image coverage and full structure-tree resolution are not provided.".into(),source:None}]};
    let mut text_bytes = 0u64;
    for (page, id) in pages {
        let mut page_options = options.clone();
        page_options.limits.blocks = options
            .limits
            .blocks
            .checked_sub(report.elements.len())
            .ok_or_else(|| Error::Limit("PDF inspection elements".into()))?;
        let mut parsed = lines::analyze_page(&pdf, id, &page_options, Some(page))?;
        let offset = report.elements.len();
        for element in &mut parsed.elements {
            element.sequence = element
                .sequence
                .checked_add(offset)
                .ok_or_else(|| Error::Limit("PDF inspection sequence overflow".into()))?;
            for source in &mut element.derived_from {
                *source = source
                    .checked_add(offset)
                    .ok_or_else(|| Error::Limit("PDF inspection reference overflow".into()))?;
            }
            if let Some(text) = &element.text {
                text_bytes = text_bytes
                    .checked_add(text.len() as u64)
                    .ok_or_else(|| Error::Limit("PDF inspection text overflow".into()))?;
            }
        }
        if text_bytes > options.limits.archive_bytes {
            return Err(Error::Limit("PDF inspection text bytes".into()));
        }
        let span = SourceSpan {
            page: Some(page),
            ..Default::default()
        };
        if parsed.undecoded > 0 {
            report.diagnostics.push(Diagnostic {
                code: "PDF_UNDECODED_TEXT".into(),
                message: format!(
                    "{} PDF text strings could not be fully decoded on page {page}",
                    parsed.undecoded
                ),
                source: Some(span.clone()),
            });
        }
        if parsed.unsupported_inline_images > 0 {
            report.diagnostics.push(Diagnostic {code:"LFE_INLINE_IMAGES_UNRESOLVED".into(),message:format!("{} BI operators observed on page {page}; inline-image payload inspection is unsupported",parsed.unsupported_inline_images),source:Some(span)});
        }
        report.elements.append(&mut parsed.elements);
    }
    Ok(report)
}

/// Reads a PDF into the document: per page the text lines become paragraphs (with inline math),
/// detected tables and display equations replace their lines, OCR pages are used when
/// configured, and outline entries become headings.
pub(crate) fn extract(doc: &mut Document, bytes: &[u8], options: &Options) -> Result<()> {
    let pdf = load_pdf(bytes, options)?;
    let pages = pdf.get_pages();
    if pages.len() > options.limits.blocks {
        return Err(Error::Limit("PDF pages".into()));
    }
    outline_headings(doc, &pdf, &pages);
    // First pass: read the text lines of every page, using OCR for pages without text when a
    // callback is set, and bound the total text.
    let mut extracted = Vec::new();
    let mut ocr_pages = Vec::new();
    let mut missing_pages = Vec::new();
    let mut total_text = 0u64;
    let mut real_gaps = 0usize;
    for (page, id) in &pages {
        let span = SourceSpan {
            page: Some(*page),
            ..Default::default()
        };
        let mut text = lines::page(&pdf, *id, options)?;
        real_gaps += text.real_gaps;
        if text.undecoded > 0 {
            doc.diagnostics.push(Diagnostic {
                code: "PDF_UNDECODED_TEXT".into(),
                message: format!(
                    "{} PDF text strings could not be fully decoded on page {page}",
                    text.undecoded
                ),
                source: Some(span.clone()),
            });
        }
        let mut ocr_source = false;
        if text.lines.iter().all(|l| l.trim().is_empty()) {
            if let Some(ocr) = &options.pdf_ocr_page {
                let laid_out = (ocr.0)(*page).and_then(|scan| {
                    crate::documents::pdf_tables::ocr::ocr_page_layout(
                        &doc.source.name,
                        bytes,
                        &scan,
                        options.pdf_tables,
                        options,
                    )
                });
                match laid_out {
                    Ok(layout) if !layout.lines.is_empty() || !layout.tables.is_empty() => {
                        text.line_runs = vec![Vec::new(); layout.lines.len()];
                        text.line_ranges = vec![Vec::new(); layout.lines.len()];
                        text.lines = layout.lines;
                        text.ocr_tables = layout.tables;
                        ocr_source = true;
                    }
                    Ok(_) => doc.diagnostics.push(Diagnostic {
                        code: "PAGE_WITHOUT_TEXT".into(),
                        message: format!("Page {page} has no text after OCR"),
                        source: Some(span.clone()),
                    }),
                    Err(e) => doc.diagnostics.push(Diagnostic {
                        code: "PDF_PAGE_OCR_FAILED".into(),
                        message: format!("Page {page} OCR failed: {e}"),
                        source: Some(span.clone()),
                    }),
                }
            } else if let Some(ocr) = &options.pdf_ocr {
                match (ocr.0)(*page) {
                    Ok(recognized) if !recognized.trim().is_empty() => {
                        text.lines = recognized.lines().map(str::to_owned).collect();
                        ocr_source = true;
                    }
                    Ok(_) => doc.diagnostics.push(Diagnostic {
                        code: "PAGE_WITHOUT_TEXT".into(),
                        message: format!("Page {page} has no text after OCR"),
                        source: Some(span.clone()),
                    }),
                    Err(e) => doc.diagnostics.push(Diagnostic {
                        code: "PDF_PAGE_OCR_FAILED".into(),
                        message: format!("Page {page} OCR failed: {e}"),
                        source: Some(span.clone()),
                    }),
                }
            } else {
                doc.diagnostics.push(Diagnostic {
                    code: "PAGE_WITHOUT_TEXT".into(),
                    message: format!(
                        "Page {page} contains no extractable text; OCR is not included"
                    ),
                    source: Some(span),
                });
            }
        }
        missing_pages
            .push(text.lines.iter().all(|l| l.trim().is_empty()) && text.ocr_tables.is_empty());
        for line in &text.lines {
            total_text = total_text
                .checked_add(line.len() as u64)
                .ok_or_else(|| Error::Limit("PDF text bytes".into()))?;
        }
        if total_text > options.limits.archive_bytes {
            return Err(Error::Limit("PDF text bytes".into()));
        }
        extracted.push(text);
        ocr_pages.push(ocr_source);
        if let Some(progress) = &options.progress {
            progress.part(crate::PartUnit::Page, extracted.len(), Some(pages.len()));
        }
    }
    if real_gaps > 0 {
        doc.warn("PDF_TJ_SPACING_NORMALIZED",format!("Interpreted {real_gaps} real-valued TJ word-gap adjustments directly; no PDF streams or source bytes were rewritten"));
    }
    // Page numbers and running headers and footers are found across pages, so they are
    // removed after all pages are read.
    let removed = lines::remove_furniture(&mut extracted);
    if removed > 0 {
        doc.warn("PDF_PAGE_FURNITURE_REMOVED",format!("Removed {removed} page-number or repeated running-header/footer lines using page-edge heuristics"));
    }
    // Second pass: tables and display equations (when enabled) own some lines; those lines
    // are replaced by the element, emitted once where it starts. The other lines form
    // paragraphs that may continue over page breaks.
    if let Some(progress) = &options.progress
        && (options.pdf_tables || options.pdf_equations)
    {
        progress.step(crate::ProgressStep::Phase {
            name: "pdf_elements".into(),
        });
    }
    let elements = elements::Elements::find(doc, bytes, &pdf, options);
    let mut emitted = vec![false; elements.as_ref().map_or(0, |e| e.items.len())];
    let mut paragraph = Paragraph::default();
    let mut source = SourceSpan::default();
    for (index, ((page, _), text)) in pages.iter().zip(&extracted).enumerate() {
        // Per line: the element that owns it, its inline math and the images placed after it.
        let owners = match &elements {
            Some(found) if !ocr_pages[index] && text.line_runs.len() == text.lines.len() => {
                found.line_owners(*page, text.run_count, &text.line_runs)
            }
            _ => vec![None; text.lines.len()],
        };
        let math = match &elements {
            Some(found) if !ocr_pages[index] => found.line_math(
                *page,
                text.run_count,
                &text.line_runs,
                &text.line_ranges,
                &text.lines,
            ),
            _ => vec![Vec::new(); text.lines.len()],
        };
        let slots = match &elements {
            Some(found) if !ocr_pages[index] => {
                found.image_slots(*page, text.run_count, &text.line_runs)
            }
            _ => Vec::new(),
        };
        if missing_pages[index]
            || (!paragraph.text.is_empty()
                && ((source.path.as_deref() == Some("ocr")) != ocr_pages[index]))
        {
            flush_paragraph(doc, &mut paragraph, &source, options)?;
        }
        let start = text.lines.iter().position(|l| !l.trim().is_empty());
        let end = text.lines.iter().rposition(|l| !l.trim().is_empty());
        // A page without text still emits its OCR tables and images.
        let (Some(start), Some(end)) = (start, end) else {
            for (_, table) in &text.ocr_tables {
                flush_paragraph(doc, &mut paragraph, &source, options)?;
                elements::add_table(doc, table, *page, options)?;
            }
            if let Some(found) = &elements {
                for (_, item) in &slots {
                    emit_once(
                        doc,
                        found,
                        *item,
                        &mut emitted,
                        &mut paragraph,
                        &source,
                        options,
                    )?;
                }
            }
            continue;
        };
        for (i, line) in text.lines.iter().enumerate().take(end + 1).skip(start) {
            for (_, table) in text.ocr_tables.iter().filter(|(l, _)| (*l).max(start) == i) {
                flush_paragraph(doc, &mut paragraph, &source, options)?;
                elements::add_table(doc, table, *page, options)?;
            }
            if let Some(found) = &elements {
                for (_, item) in slots.iter().filter(|(l, _)| (*l).max(start) == i) {
                    emit_once(
                        doc,
                        found,
                        *item,
                        &mut emitted,
                        &mut paragraph,
                        &source,
                        options,
                    )?;
                }
            }
            if let (Some(owner), Some(found)) = (owners[i], &elements) {
                emit_once(
                    doc,
                    found,
                    owner,
                    &mut emitted,
                    &mut paragraph,
                    &source,
                    options,
                )?;
                continue;
            }
            // "(continued)", "Table 1 (continued)" around a page break.
            if let Some(found) = &elements
                && found.continued_on(*page)
                && elements::continuation_marker(line.trim(), options)
            {
                continue;
            }
            // A blank line ends the paragraph; text lines join it with their inline math ranges
            // shifted to the paragraph text.
            if line.trim().is_empty() {
                flush_paragraph(doc, &mut paragraph, &source, options)?;
            } else {
                if paragraph.text.is_empty() {
                    source = SourceSpan {
                        page: Some(*page),
                        path: ocr_pages[index].then(|| "ocr".into()),
                        ..Default::default()
                    };
                } else {
                    paragraph.text.push('\n');
                }
                let at = paragraph.text.len();
                let line = line.trim_end();
                paragraph.text.push_str(line);
                for (range, latex) in &math[i] {
                    if range.end <= line.len() {
                        paragraph.math.push(crate::documents::InlineMath {
                            start: at + range.start,
                            end: at + range.end,
                            latex: latex.clone(),
                        });
                    }
                }
            }
        }
        for (_, table) in text.ocr_tables.iter().filter(|(l, _)| *l > end) {
            flush_paragraph(doc, &mut paragraph, &source, options)?;
            elements::add_table(doc, table, *page, options)?;
        }
        if let Some(found) = &elements {
            for (_, item) in slots.iter().filter(|(l, _)| *l > end) {
                emit_once(
                    doc,
                    found,
                    *item,
                    &mut emitted,
                    &mut paragraph,
                    &source,
                    options,
                )?;
            }
        }
    }
    flush_paragraph(doc, &mut paragraph, &source, options)?;
    // Embedded images, each once, except those a recognized equation replaced.
    let mut seen = BTreeSet::new();
    for (page, page_id) in &pages {
        let images = match pdf.get_page_images(*page_id) {
            Ok(images) => images,
            Err(e) => {
                skip_image(
                    doc,
                    *page,
                    *page_id,
                    format!("page {page}: image listing failed: {e}"),
                );
                continue;
            }
        };
        for image in images {
            let replaced = elements
                .as_ref()
                .is_some_and(|e| e.replaced_images.contains(&image.id));
            if seen.insert(image.id) && !replaced {
                attach_image(doc, &pdf, *page, image.id, options)?;
            }
        }
    }
    doc.warn("PDF_TEXT_ONLY","Line-aware PDF text in content-stream order, with geometric line/paragraph heuristics and page-edge furniture removal. Paragraphs may span pages; source.page is the first page. Line-end de-hyphenation follows dehyphenate_max_tokens (default 6; 0 disables). No column sorting, vertical-writing or general rotated-layout reconstruction; tables, display equations and inline math only as reported by PDF_ELEMENTS (inline math in Block.math; Markdown $...$). Bookmarks become headings; pages without text use only a supplied OCR callback (pdf_ocr_page or pdf_ocr). Embedded JPEG/JP2 assets are retained; other image encodings are reported as skipped.");
    Ok(())
}

/// End the paragraph and add element `item` unless it is already in.
fn emit_once(
    doc: &mut Document,
    found: &elements::Elements,
    item: usize,
    emitted: &mut [bool],
    paragraph: &mut Paragraph,
    source: &SourceSpan,
    options: &Options,
) -> Result<()> {
    flush_paragraph(doc, paragraph, source, options)?;
    if !emitted[item] {
        found.emit(doc, item, options)?;
        emitted[item] = true;
    }
    Ok(())
}

/// Paragraph text being assembled, with its inline math.
#[derive(Default)]
struct Paragraph {
    /// The paragraph text.
    text: String,
    /// Inline math in the text.
    math: Vec<crate::documents::InlineMath>,
}

/// Adds the collected paragraph text and its math spans as a block.
fn flush_paragraph(
    doc: &mut Document,
    paragraph: &mut Paragraph,
    span: &SourceSpan,
    options: &Options,
) -> Result<()> {
    let Paragraph { text, math } = std::mem::take(paragraph);
    if !text.is_empty() {
        if doc.blocks.len() >= options.limits.blocks {
            return Err(Error::Limit("PDF blocks".into()));
        }
        doc.paragraph(BlockKind::Paragraph, text, span.clone());
        if let Some(block) = doc.blocks.last_mut() {
            block.math = math;
        }
    }
    Ok(())
}

/// The dictionary an object is or refers to.
fn dict_of<'a>(
    pdf: &'a lopdf::Document,
    object: &'a lopdf::Object,
) -> Option<&'a lopdf::Dictionary> {
    match object {
        lopdf::Object::Dictionary(d) => Some(d),
        lopdf::Object::Reference(id) => pdf.get_dictionary(*id).ok(),
        _ => None,
    }
}

/// Decodes a PDF text string: UTF-16 with BOM, else UTF-8, else each byte as Latin-1.
fn decode_pdf_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect())
}

/// Adds the document outline (bookmarks) as headings with their pages.
fn outline_headings(
    doc: &mut Document,
    pdf: &lopdf::Document,
    pages: &BTreeMap<u32, lopdf::ObjectId>,
) {
    let Ok(root) = pdf.trailer.get(b"Root") else {
        return;
    };
    let Some(catalog) = dict_of(pdf, root) else {
        return;
    };
    let Some(outlines) = catalog.get(b"Outlines").ok().and_then(|o| dict_of(pdf, o)) else {
        return;
    };
    let Ok(first) = outlines.get(b"First") else {
        return;
    };
    let page_numbers: BTreeMap<lopdf::ObjectId, u32> =
        pages.iter().map(|(number, id)| (*id, *number)).collect();
    let mut visited = BTreeSet::new();
    let mut count = 0usize;
    walk_outline(
        doc,
        pdf,
        &page_numbers,
        Some(first),
        1,
        &mut visited,
        &mut count,
    );
}

/// Walks one level of outline items and their children, guarding against cycles and the depth
/// and item limits.
fn walk_outline<'a>(
    doc: &mut Document,
    pdf: &'a lopdf::Document,
    page_numbers: &BTreeMap<lopdf::ObjectId, u32>,
    mut current: Option<&'a lopdf::Object>,
    depth: u32,
    visited: &mut BTreeSet<lopdf::ObjectId>,
    count: &mut usize,
) {
    while let Some(object) = current {
        if let lopdf::Object::Reference(id) = object
            && !visited.insert(*id)
        {
            return;
        }
        if depth > MAX_OUTLINE_DEPTH || *count >= MAX_OUTLINE_ITEMS {
            doc.warn("PDF_OUTLINE_TRUNCATED","bookmark tree exceeds the depth or item budget; remaining bookmarks are not extracted");
            return;
        }
        let Some(item) = dict_of(pdf, object) else {
            return;
        };
        *count += 1;
        let title = item
            .get(b"Title")
            .ok()
            .and_then(|t| t.as_str().ok())
            .map(decode_pdf_text)
            .unwrap_or_default();
        if !title.trim().is_empty() {
            let span = SourceSpan {
                page: destination_page(pdf, item, page_numbers),
                path: Some("outline".into()),
                ..Default::default()
            };
            let title_before = doc.title.clone();
            doc.heading(depth.clamp(1, 6) as u8, title, span);
            doc.title = title_before;
        }
        if let Ok(child) = item.get(b"First") {
            walk_outline(
                doc,
                pdf,
                page_numbers,
                Some(child),
                depth + 1,
                visited,
                count,
            );
        }
        current = item.get(b"Next").ok();
    }
}

/// The page number an outline item points to.
fn destination_page(
    pdf: &lopdf::Document,
    item: &lopdf::Dictionary,
    page_numbers: &BTreeMap<lopdf::ObjectId, u32>,
) -> Option<u32> {
    let dest = item
        .get(b"Dest")
        .ok()
        .or_else(|| dict_of(pdf, item.get(b"A").ok()?)?.get(b"D").ok())?;
    let lopdf::Object::Array(target) = dest else {
        return None;
    };
    let lopdf::Object::Reference(id) = target.first()? else {
        return None;
    };
    page_numbers.get(id).copied()
}

/// Records an image that was not extracted, with its page and object.
fn skip_image(doc: &mut Document, page: u32, id: lopdf::ObjectId, message: String) {
    doc.diagnostics.push(Diagnostic {
        code: "PDF_IMAGE_SKIPPED".into(),
        message,
        source: Some(SourceSpan {
            page: Some(page),
            path: Some(format!("object {} {}", id.0, id.1)),
            ..Default::default()
        }),
    });
}

/// The stream filter names of an image.
fn filter_names(dict: &lopdf::Dictionary) -> Vec<String> {
    match dict.get(b"Filter") {
        Ok(lopdf::Object::Name(name)) => vec![String::from_utf8_lossy(name).into_owned()],
        Ok(lopdf::Object::Array(items)) => items
            .iter()
            .filter_map(|i| i.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .collect(),
        _ => Vec::new(),
    }
}

/// Extracts one image XObject as an asset when it is JPEG or JPEG 2000; other encodings are
/// skipped with a diagnostic.
fn attach_image(
    doc: &mut Document,
    pdf: &lopdf::Document,
    page: u32,
    id: lopdf::ObjectId,
    options: &Options,
) -> Result<()> {
    let Ok(lopdf::Object::Stream(stream)) = pdf.get_object(id) else {
        skip_image(doc, page, id, "image object is not a stream".into());
        return Ok(());
    };
    let filters = filter_names(&stream.dict);
    let (extension, media_type) = match filters.as_slice() {
        [f] if f == "DCTDecode" => ("jpg", "image/jpeg"),
        [f] if f == "JPXDecode" => ("jp2", "image/jp2"),
        _ => {
            skip_image(
                doc,
                page,
                id,
                format!("filters {filters:?} produce raw pixels, not a standalone image file"),
            );
            return Ok(());
        }
    };
    let bytes = stream.content.clone();
    let total = doc
        .assets
        .iter()
        .map(|a| a.byte_length as u64)
        .sum::<u64>()
        .saturating_add(bytes.len() as u64);
    if total > options.limits.archive_bytes || doc.assets.len() >= options.limits.archive_entries {
        return Err(Error::Limit("embedded asset bytes or count".into()));
    }
    let filename = format!("page{page}-object{}-{}.{extension}", id.0, id.1);
    let source = SourceSpan {
        page: Some(page),
        path: Some(format!("object {} {}", id.0, id.1)),
        ..Default::default()
    };
    doc.asset(filename, media_type, bytes, source);
    Ok(())
}
