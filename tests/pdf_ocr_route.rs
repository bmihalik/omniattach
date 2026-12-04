// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for the `ocr` option of the documents route on scanned PDFs, with fake pdftoppm and
//! tesseract.
#![cfg(all(feature = "documents", feature = "backends"))]

use omniattach::{Context, ConversionRequest, Error, Goal, OmniAttach};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// A one-page PDF without text.
fn blank_pdf() -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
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

/// The Tesseract TSV answer of the fake OCR tool.
const FAKE_TSV: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t10\t20\t30\t40\t95.5\tScanned\n\
5\t1\t1\t1\t1\t2\t50\t20\t35\t40\t92.0\twords\n";

/// A runner that fakes the page renderer and Tesseract.
struct FakeOcrRunner;

impl omniattach::backends::Runner for FakeOcrRunner {
    /// Returns a gray image for pdftoppm and fixed TSV words for tesseract.
    fn run(
        &self,
        spec: &omniattach::backends::CommandSpec,
        _: &omniattach::backends::RunOptions,
    ) -> omniattach::Result<omniattach::backends::ProcessOutput> {
        let program = spec
            .program
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let stdout = match program.as_str() {
            "pdftoppm" => {
                // `-gray` output: a white 200x200 binary PGM.
                let mut pgm = b"P5\n200 200\n255\n".to_vec();
                pgm.resize(pgm.len() + 200 * 200, 255);
                std::fs::write(spec.cwd.join("page.pgm"), pgm)?;
                Vec::new()
            }
            "tesseract" => FAKE_TSV.as_bytes().to_vec(),
            other => panic!("unexpected program {other}"),
        };
        Ok(omniattach::backends::ProcessOutput {
            stdout,
            stderr: Vec::new(),
            elapsed: Duration::ZERO,
        })
    }
}

/// Without `ocr` a scanned page gives no text and a warning.
#[test]
fn pdf_without_ocr_option_yields_no_text_and_page_without_text_warning() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("scan.pdf");
    std::fs::write(&pdf, blank_pdf()).expect("write blank pdf");
    let engine = OmniAttach::builder()
        .documents()
        .build()
        .expect("document routes register");
    let request = ConversionRequest::new(&pdf, Goal::Extract).with_route("documents");
    let bundle = engine
        .convert(&request, &Context::default())
        .expect("default conversion succeeds");
    assert!(bundle.plain_text().trim().is_empty());
    assert!(
        bundle
            .manifest()
            .warnings
            .iter()
            .any(|w| w.code == "PAGE_WITHOUT_TEXT")
    );
}

/// With `ocr` the page's words come from the OCR tools.
#[test]
fn pdf_ocr_route_with_fake_runner_recognizes_words_without_tools() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("scan.pdf");
    std::fs::write(&pdf, blank_pdf()).expect("write blank pdf");
    let engine = OmniAttach::builder()
        .runner(Arc::new(FakeOcrRunner))
        .documents()
        .build()
        .expect("document routes register");
    let request = ConversionRequest::new(&pdf, Goal::Extract)
        .with_route("documents")
        .with_options(serde_json::json!({"ocr": true}));
    let bundle = engine
        .convert(&request, &Context::default())
        .expect("fake OCR conversion succeeds");
    assert!(bundle.plain_text().contains("Scanned words"));
    assert!(
        bundle
            .manifest()
            .warnings
            .iter()
            .any(|w| w.code == "OCR_TEXT")
    );
    assert!(
        !bundle
            .manifest()
            .warnings
            .iter()
            .any(|w| w.code == "PAGE_WITHOUT_TEXT")
    );
    assert!(
        bundle
            .manifest()
            .text
            .iter()
            .any(|t| t.location["ocr_pages"] == serde_json::json!([1]))
    );
    let payload = bundle
        .payload("omniattach-backends/pdf-ocr/0.1")
        .expect("pdf-ocr payload");
    let words = payload["words"].as_array().expect("words array");
    assert_eq!(words.len(), 2);
    assert_eq!(words[0]["location"]["page"], 1);
    assert_eq!(words[0]["location"]["bbox"]["width"], 30);
    assert_eq!(words[0]["confidence"], 95.5);
}

/// Bad OCR languages and DPI values are rejected.
#[test]
fn pdf_ocr_validates_language_and_dpi_options() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("scan.pdf");
    std::fs::write(&pdf, blank_pdf()).expect("write blank pdf");
    let engine = OmniAttach::builder()
        .documents()
        .build()
        .expect("document routes register");
    for bad in [
        serde_json::json!({"ocr_dpi": 200}),
        serde_json::json!({"ocr": true, "ocr_dpi": 10}),
        serde_json::json!({"ocr": true, "ocr_dpi": 5000}),
        serde_json::json!({"ocr": true, "ocr_language": ""}),
        serde_json::json!({"ocr": true, "ocr_language": "eng;rm"}),
    ] {
        let req = ConversionRequest::new(&pdf, Goal::Extract)
            .with_route("documents")
            .with_options(bad.clone());
        assert!(
            matches!(
                engine.convert(&req, &Context::default()),
                Err(Error::Configuration(_))
            ),
            "expected Configuration error for {bad}"
        );
    }
}

/// Needs pdftoppm and tesseract on PATH and an image-only PDF.
/// Run: OMNIATTACH_SCANNED_PDF=/path/scan.pdf OMNIATTACH_EXPECTED_OCR_TEXT=word \
///   cargo test -p omniattach --features full --test pdf_ocr_route -- --ignored
#[test]
#[ignore = "needs pdftoppm, tesseract, OMNIATTACH_SCANNED_PDF and OMNIATTACH_EXPECTED_OCR_TEXT"]
fn pdf_ocr_option_recognizes_scanned_pages() {
    let pdf =
        PathBuf::from(std::env::var("OMNIATTACH_SCANNED_PDF").expect("set OMNIATTACH_SCANNED_PDF"));
    let expected =
        std::env::var("OMNIATTACH_EXPECTED_OCR_TEXT").expect("set OMNIATTACH_EXPECTED_OCR_TEXT");
    let engine = OmniAttach::builder()
        .documents()
        .build()
        .expect("document routes register");
    let without_ocr = ConversionRequest::new(&pdf, Goal::Extract).with_route("documents");
    let unocrd = engine
        .convert(&without_ocr, &Context::default())
        .expect("non-OCR conversion succeeds");
    assert!(
        unocrd.plain_text().trim().is_empty(),
        "expected no text without ocr=true, got: {:?}",
        unocrd.plain_text()
    );
    assert!(
        unocrd
            .manifest()
            .warnings
            .iter()
            .any(|w| w.code == "PAGE_WITHOUT_TEXT"),
        "expected PAGE_WITHOUT_TEXT warning without ocr=true"
    );

    let request = ConversionRequest::new(pdf, Goal::Extract)
        .with_route("documents")
        .with_options(serde_json::json!({"ocr": true, "ocr_language": "eng", "ocr_dpi": 300}));
    let bundle = engine
        .convert(&request, &Context::default())
        .expect("OCR conversion succeeds");
    let text = bundle.plain_text().to_lowercase();
    assert!(
        text.contains(&expected.to_lowercase()),
        "OCR text did not contain {expected:?}; got: {text}"
    );
    assert!(
        !bundle
            .manifest()
            .warnings
            .iter()
            .any(|w| w.code == "PAGE_WITHOUT_TEXT"),
        "PAGE_WITHOUT_TEXT should be cleared when OCR recognizes text"
    );
    assert!(
        bundle
            .manifest()
            .warnings
            .iter()
            .any(|w| w.code == "OCR_TEXT"),
        "expected OCR_TEXT warning when OCR recognized text"
    );
    assert!(
        bundle
            .manifest()
            .text
            .iter()
            .any(|t| t.location["ocr_pages"] == serde_json::json!([1])),
        "expected ocr_pages [1] in text location"
    );
    let ocr_payload = bundle
        .payload("omniattach-backends/pdf-ocr/0.1")
        .expect("expected omniattach-backends/pdf-ocr/0.1 payload");
    let words = ocr_payload["words"]
        .as_array()
        .expect("words array in pdf-ocr payload");
    assert!(!words.is_empty(), "expected non-empty OCR word units");
    assert_eq!(words[0]["location"]["page"], 1);
    assert!(words[0]["location"]["bbox"]["width"].as_u64().unwrap_or(0) > 0);
    assert!(words[0]["confidence"].as_f64().is_some());
}

/// OCR tool runs are reported as tool steps around the page they recognize.
#[test]
fn pdf_ocr_route_reports_tool_runs_as_progress_steps() {
    use omniattach::{PartUnit, ProgressEvent, ProgressStep};
    let dir = tempfile::tempdir().expect("tempdir");
    let pdf = dir.path().join("scan.pdf");
    std::fs::write(&pdf, blank_pdf()).expect("write blank pdf");
    let engine = OmniAttach::builder()
        .runner(Arc::new(FakeOcrRunner))
        .documents()
        .build()
        .expect("document routes register");
    let steps = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = steps.clone();
    let context = Context::default().with_progress(move |e: &ProgressEvent| {
        if let Some(step) = &e.step {
            sink.lock().unwrap().push(step.clone());
        }
    });
    let request = ConversionRequest::new(&pdf, Goal::Extract)
        .with_route("documents")
        .with_options(serde_json::json!({"ocr": true}));
    engine
        .convert(&request, &context)
        .expect("fake OCR conversion succeeds");
    let steps = steps.lock().unwrap();
    let names: Vec<String> = steps
        .iter()
        .map(|s| match s {
            ProgressStep::ToolStarted { tool } => format!("start {tool}"),
            ProgressStep::ToolFinished { tool, ok, .. } => format!("end {tool} {ok}"),
            ProgressStep::Part {
                unit: PartUnit::Page,
                done,
                total,
            } => {
                format!("page {done}/{}", total.unwrap_or(0))
            }
            other => format!("{other:?}"),
        })
        .take(5)
        .collect();
    assert_eq!(
        names,
        [
            "start pdftoppm",
            "end pdftoppm true",
            "start tesseract",
            "end tesseract true",
            "page 1/1"
        ]
    );
}
