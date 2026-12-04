// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! CLI tests that run the real binary and convert through the `omniattach` facade: exports,
//! plans, deadlines, external permission, XML mappings, CSV tables and the build report of
//! `capabilities`. Tests that need the parsers are gated on the `documents` feature.

use serde_json::Value;
use std::process::Command;

/// Runs the `omniattach` binary with `args`.
fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omniattach"))
        .args(args)
        .output()
        .unwrap()
}

/// The export is complete before the result JSON is printed.
#[test]
fn actual_facade_markdown_conversion_exports_before_json_is_printed() {
    let d = tempfile::tempdir().unwrap();
    let input = d.path().join("source.txt");
    let output = d.path().join("output");
    std::fs::write(&input, "árvíz\n").unwrap();
    let result = run(&[
        "convert",
        input.to_str().unwrap(),
        "--goal",
        "markdown",
        "--output",
        output.to_str().unwrap(),
        "--progress",
        "ndjson",
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let v: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(v["manifest"]["route"]["id"], "portable-text");
    assert!(output.join("manifest.json").is_file());
    assert!(output.join("document.md").is_file());
    for line in String::from_utf8(result.stderr).unwrap().lines() {
        let _: Value = serde_json::from_str(line).unwrap();
    }
}

/// An Office file is planned on the documents route.
#[cfg(feature = "documents")]
#[test]
fn actual_facade_routes_office_zip_to_documents_at_plan() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("fake.docx");
    std::fs::write(&p, b"PK\x03\x04").unwrap();
    let o = run(&["plan", p.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stdout).unwrap()["plan"]["route"]["id"],
        "documents"
    );
}

/// A broken Office package fails and exports nothing.
#[cfg(feature = "documents")]
#[test]
fn actual_facade_malformed_office_package_fails_without_export() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("fake.docx");
    std::fs::write(&p, b"PK\x03\x04").unwrap();
    let output = d.path().join("out");
    let o = run(&[
        "convert",
        p.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
    ]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stderr).unwrap()["error"]["code"],
        "CONVERSION_FAILED"
    );
    assert!(!output.exists());
}

/// XML without a mapping fails and the message names `--xml-mapping`.
#[cfg(feature = "documents")]
#[test]
fn xml_without_mapping_fails_with_clear_invalid_argument() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("data.xml");
    std::fs::write(&p, b"<measurements/>").unwrap();
    let output = d.path().join("out");
    let o = run(&[
        "convert",
        p.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
    ]);
    assert_eq!(o.status.code(), Some(2));
    let e: Value = serde_json::from_slice(&o.stderr).unwrap();
    assert_eq!(e["error"]["code"], "INVALID_ARGUMENT");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("--xml-mapping")
    );
    assert!(!output.exists());
}

/// The tables goal exports CSV tables.
#[cfg(feature = "documents")]
#[test]
fn csv_tables_goal_exports_table_csv_through_documents_route() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("measurements.csv");
    std::fs::write(&p, "sample,value\n001,1.2300\n").unwrap();
    let output = d.path().join("out");
    let o = run(&[
        "convert",
        p.to_str().unwrap(),
        "--goal",
        "tables",
        "--output",
        output.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stdout).unwrap()["manifest"]["route"]["id"],
        "documents"
    );
    let csv = std::fs::read_to_string(output.join("table-0001.csv")).unwrap();
    assert!(csv.contains("sample,value") && csv.contains("001,1.2300"));
}

/// `plan` creates no output and converts nothing.
#[test]
fn actual_facade_plan_does_not_create_output_or_run_conversion() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("a.txt");
    std::fs::write(&p, "hi").unwrap();
    let o = run(&["plan", p.to_str().unwrap(), "--goal", "markdown"]);
    assert!(o.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stdout).unwrap()["plan"]["route"]["id"],
        "portable-text"
    );
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
}

/// A zero timeout exits with 124.
#[test]
fn actual_facade_immediate_deadline_maps_to_124() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("a.txt");
    std::fs::write(&p, "hi").unwrap();
    let output = d.path().join("out");
    let o = run(&[
        "convert",
        p.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
        "--timeout-ms",
        "0",
    ]);
    assert_eq!(o.status.code(), Some(124));
    assert!(!output.exists());
}

/// Registering external routes does not allow running them.
#[cfg(feature = "backends")]
#[test]
fn external_route_permission_is_distinct_from_registration() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("a.pdf");
    std::fs::write(&p, b"%PDF-1.4").unwrap();
    let o = run(&[
        "--external-backends",
        "plan",
        p.to_str().unwrap(),
        "--route",
        "poppler",
    ]);
    assert_eq!(o.status.code(), Some(5));
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stderr).unwrap()["error"]["code"],
        "EXTERNAL_DISABLED"
    );
}

/// `--xml-mapping` turns XML records into a table; for other formats it is rejected.
#[cfg(feature = "documents")]
#[test]
fn xml_mapping_file_converts_records_to_a_table() {
    let d = tempfile::tempdir().unwrap();
    let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data");
    let output = d.path().join("out");
    let o = run(&[
        "convert",
        &format!("{data}/measurements.xml"),
        "--goal",
        "markdown",
        "--xml-mapping",
        &format!("{data}/measurements-mapping.json"),
        "--output",
        output.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let markdown = std::fs::read_to_string(output.join("document.md")).unwrap();
    assert!(
        markdown.starts_with("| id | material | value | unit | tags |"),
        "{markdown}"
    );
    assert!(
        markdown.contains("| 001 | Reference A | 1.2300 | ppm |"),
        "{markdown}"
    );
    // A mapping for a non-XML input is rejected.
    let o = run(&[
        "convert",
        &format!("{data}/names.xls"),
        "--xml-mapping",
        &format!("{data}/measurements-mapping.json"),
        "--output",
        d.path().join("other").to_str().unwrap(),
    ]);
    assert_eq!(o.status.code(), Some(2));
}

/// An `.xls` workbook converts in process with its header row.
#[cfg(feature = "documents")]
#[test]
fn legacy_xls_converts_in_process_with_header_row() {
    let d = tempfile::tempdir().unwrap();
    let input = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/data/names.xls");
    let output = d.path().join("out");
    let o = run(&[
        "convert",
        input,
        "--goal",
        "markdown",
        "--output",
        output.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let markdown = std::fs::read_to_string(output.join("document.md")).unwrap();
    assert!(
        markdown.starts_with("| Name | Value |\n| --- | --- |\n| Alpha | 42 |"),
        "{markdown}"
    );
}

/// `capabilities` reports the build features and lists `xls`.
#[test]
fn capabilities_report_build_features_and_xls() {
    let o = run(&["capabilities"]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let build = &v["build"];
    assert_eq!(build["documents"], cfg!(feature = "documents"));
    assert_eq!(build["table_ocr"], cfg!(feature = "table-ocr"));
    assert_eq!(build["equation_worker"], cfg!(feature = "equation-worker"));
    assert_eq!(build["external_adapter"], cfg!(feature = "backends"));
    assert_eq!(build["models"], cfg!(feature = "models"));
    if cfg!(feature = "documents") {
        let routes = v["registered"]["routes"].as_array().unwrap();
        let documents = routes.iter().find(|r| r["id"] == "documents").unwrap();
        let formats = documents["formats"].as_array().unwrap();
        assert!(formats.iter().any(|f| f == "xls"));
    }
}

/// `--progress text` prints one readable line per event, including the pages of a PDF.
#[cfg(feature = "documents")]
#[test]
fn progress_text_reports_pdf_pages_and_completion() {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>",
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend(b"xref\n0 5\n0000000000 65535 f \n");
    for off in &offsets {
        pdf.extend(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend(
        format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    let d = tempfile::tempdir().unwrap();
    let input = d.path().join("two.pdf");
    std::fs::write(&input, pdf).unwrap();
    let output = d.path().join("out");
    let result = run(&[
        "convert",
        input.to_str().unwrap(),
        "--goal",
        "markdown",
        "--output",
        output.to_str().unwrap(),
        "--progress",
        "text",
    ]);
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(result.status.success(), "{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert!(
        lines.iter().any(|l| l.ends_with("documents: page 1/2")),
        "{stderr}"
    );
    assert!(
        lines.iter().any(|l| l.ends_with("documents: page 2/2")),
        "{stderr}"
    );
    assert!(
        lines.last().unwrap().ends_with("documents: completed"),
        "{stderr}"
    );
}
