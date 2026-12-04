// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for the OCR callbacks on PDF pages without text: OCR text and tables, pages
//! reported when no OCR is given, and failures that do not stop the other pages.
#![cfg(feature = "documents")]

use omniattach::documents::*;
use omniattach::{Error, Format, Result};
use std::sync::Arc;

/// A one-page PDF with a bookmark outline and no text.
fn pdf_with_outline() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
        "<< /Type /Outlines /First 5 0 R /Last 5 0 R /Count 1 >>",
        "<< /Title (Chapter One) /Parent 4 0 R /Dest [3 0 R /Fit] >>",
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, body).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for off in &offsets {
        out.extend(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// A two-page PDF without text.
fn two_page_blank_pdf() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, body).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for off in &offsets {
        out.extend(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// Pages without text use OCR when a callback is given.
#[test]
fn pdf_pages_without_text_use_ocr_when_supplied() {
    let options = Options {
        pdf_ocr: Some(PdfOcr(Arc::new(|page: u32| -> Result<String> {
            Ok(format!("Scanned page {page}"))
        }))),
        ..Default::default()
    };
    let doc = extract_bytes("a.pdf", &pdf_with_outline(), &options).unwrap();
    let last = doc.blocks.last().unwrap();
    assert_eq!(last.text, "Scanned page 1");
    assert_eq!(last.source.path.as_deref(), Some("ocr"));
    assert_eq!(last.source.page, Some(1));
}

/// Without OCR such pages are reported.
#[test]
fn pdf_pages_without_text_are_reported_without_ocr() {
    let doc = extract_bytes("a.pdf", &pdf_with_outline(), &Options::default()).unwrap();
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == "PAGE_WITHOUT_TEXT")
    );
}

/// An OCR failure is recorded and the other pages continue.
#[test]
fn pdf_page_ocr_failure_records_diagnostic_and_continues_remaining_pages() {
    let options = Options {
        pdf_ocr: Some(PdfOcr(Arc::new(|page: u32| -> Result<String> {
            if page == 1 {
                Err(Error::Parse("tesseract failed on page 1".into()))
            } else {
                Ok(format!("Recovered page {page}"))
            }
        }))),
        ..Default::default()
    };
    let doc = extract_bytes("two.pdf", &two_page_blank_pdf(), &options).unwrap();
    assert_eq!(doc.blocks.len(), 1);
    assert_eq!(doc.blocks[0].text, "Recovered page 2");
    assert_eq!(doc.blocks[0].source.page, Some(2));
    assert_eq!(doc.blocks[0].source.path.as_deref(), Some("ocr"));
    let diag = doc
        .diagnostics
        .iter()
        .find(|d| d.code == "PDF_PAGE_OCR_FAILED")
        .expect("PDF_PAGE_OCR_FAILED diagnostic");
    assert_eq!(diag.source.as_ref().and_then(|s| s.page), Some(1));
    assert!(diag.message.contains("page 1"));
}

/// A scanned page: a prose line, a ruled 2x3 table and a closing line.
/// With word boxes, conversion writes the prose as paragraphs and the
/// table as a table block between them.
#[test]
fn ocr_page_tables_become_table_blocks() {
    use omniattach::documents::pdf_tables::ocr::{GrayRaster, OcrWord, PdfTableOcrPage};
    let scan = || {
        let (w, h) = (600usize, 520usize);
        let mut pixels = vec![255u8; w * h];
        for y in [100usize, 200, 300, 400] {
            for x in 50..550 {
                pixels[y * w + x] = 0;
                pixels[(y + 1) * w + x] = 0;
            }
        }
        for x in [50usize, 300, 549] {
            for y in 100..402 {
                pixels[y * w + x] = 0;
            }
        }
        let word = |text: &str, left, top| OcrWord {
            text: text.into(),
            left,
            top,
            width: 80,
            height: 30,
            confidence: Some(90.0),
        };
        PdfTableOcrPage {
            page: 1,
            dpi: 150.0,
            raster: GrayRaster {
                width: w,
                height: h,
                pixels,
            },
            words: vec![
                word("Results", 60, 40),
                word("below", 150, 40),
                word("Name", 100, 130),
                word("Value", 350, 130),
                word("alpha", 100, 230),
                word("1", 350, 230),
                word("beta", 100, 330),
                word("2", 350, 330),
                word("Source", 60, 450),
            ],
        }
    };
    let options = Options {
        // Page 2 of the fixture is blank.
        pdf_ocr_page: Some(PdfOcrPage(Arc::new(move |page| {
            let mut s = scan();
            if page == 2 {
                s.words.clear();
            }
            Ok(s)
        }))),
        ..Options::default()
    };
    let doc = extract_as("scan.pdf", &two_page_blank_pdf(), Format::Pdf, &options).unwrap();
    let kinds: Vec<_> = doc
        .blocks
        .iter()
        .map(|b| (&b.kind, b.text.as_str()))
        .collect();
    assert!(
        matches!(
            kinds[..],
            [
                (BlockKind::Paragraph, "Results below"),
                (BlockKind::Table { .. }, ""),
                (BlockKind::Paragraph, "Source"),
            ]
        ),
        "{kinds:?}"
    );
    assert_eq!(doc.tables[0].columns, ["Name", "Value"]);
    assert_eq!(doc.tables[0].rows[1][0].display(), "beta");
    assert_eq!(doc.tables[0].source.path.as_deref(), Some("ocr"));
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == "PAGE_WITHOUT_TEXT")
    );
    assert!(
        doc.to_markdown()
            .contains("| Name | Value |\n| --- | --- |\n| alpha | 1 |")
    );

    let no_tables = Options {
        pdf_tables: false,
        ..options
    };
    let doc = extract_as("scan.pdf", &two_page_blank_pdf(), Format::Pdf, &no_tables).unwrap();
    assert!(doc.tables.is_empty());
    assert!(doc.to_text().contains("Name Value"));
}
