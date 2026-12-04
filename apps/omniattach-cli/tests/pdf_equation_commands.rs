// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for the `pdf-equations` command: argument parsing (optional page, output format,
//! worker configuration) and the real binary on a generated PDF with a display equation.

use clap::Parser;
use omniattach_cli::args::{Cli, Command, TableOutputFormat};

/// `--page` is optional and the output format can be chosen.
#[test]
fn parses_optional_page_and_format() {
    let cli = Cli::try_parse_from(["omniattach", "pdf-equations", "paper.pdf"]).unwrap();
    let Command::PdfEquations(args) = cli.command else {
        panic!("wrong command");
    };
    assert_eq!(args.page, None);
    assert_eq!(args.output_format, TableOutputFormat::Json);
    let cli = Cli::try_parse_from([
        "omniattach",
        "pdf-equations",
        "paper.pdf",
        "--page",
        "3",
        "--output-format",
        "markdown",
    ])
    .unwrap();
    let Command::PdfEquations(args) = cli.command else {
        panic!("wrong command");
    };
    assert_eq!(args.page, Some(3));
    assert_eq!(args.output_format, TableOutputFormat::Markdown);
    assert!(Cli::try_parse_from(["omniattach", "pdf-equations", "a.pdf", "--page", "0"]).is_err());
    let cli = Cli::try_parse_from([
        "omniattach",
        "pdf-equations",
        "paper.pdf",
        "--inline",
        "--recognize-images",
        "--worker-config",
        "/opt/worker.json",
    ])
    .unwrap();
    let Command::PdfEquations(args) = cli.command else {
        panic!("wrong command");
    };
    assert!(args.inline && args.recognize_images);
    assert_eq!(
        args.worker_config.as_deref(),
        Some(std::path::Path::new("/opt/worker.json"))
    );
}

/// Runs the real `omniattach` binary on a generated PDF.
#[cfg(feature = "documents")]
mod binary {
    use std::process::Command;

    /// Page content: the display equation `x = y + 1` with the number `(7)` to its right.
    const CONTENT: &str = "BT /F1 10 Tf 1 0 0 1 200 300 Tm (x = y + 1) Tj ET\nBT /F1 10 Tf 1 0 0 1 450 300 Tm ((7)) Tj ET\n";

    /// A one-page PDF with a typeset equation.
    fn pdf() -> Vec<u8> {
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 600] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_owned(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman /Encoding /WinAnsiEncoding >>".to_owned(),
            format!("<< /Length {} >>\nstream\n{CONTENT}\nendstream", CONTENT.len()),
        ];
        let mut bytes = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(bytes.len());
            bytes.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", index + 1).as_bytes());
        }
        let xref = bytes.len();
        bytes.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
        for offset in offsets {
            bytes.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        bytes.extend_from_slice(
            format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        bytes
    }

    /// Runs `pdf-equations` on the fixture with `extra` flags.
    fn run(extra: &[&str]) -> std::process::Output {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("eq.pdf");
        std::fs::write(&path, pdf()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_omniattach"))
            .arg("pdf-equations")
            .arg(&path)
            .args(extra)
            .output()
            .unwrap()
    }

    /// The equation is printed as JSON and as Markdown.
    #[test]
    fn json_and_markdown() {
        let out = run(&[]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            json["schema_version"],
            "omniattach/pdf-native-equations/0.2"
        );
        assert_eq!(json["equations"][0]["latex"], "x=y+1");
        assert_eq!(json["equations"][0]["number"], "7");
        assert_eq!(json["equations"].as_array().unwrap().len(), 1);
        let out = run(&["--output-format", "markdown"]);
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "## Page 1\n\n$$\nx=y+1 \\tag{7}\n$$\n\n"
        );
    }

    /// `--recognize-images` needs a worker configuration.
    #[test]
    #[cfg(feature = "equation-worker")]
    fn recognize_images_needs_a_worker_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("eq.pdf");
        std::fs::write(&path, pdf()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_omniattach"))
            .args(["pdf-equations", "--recognize-images"])
            .arg(&path)
            .env_remove("OMNIATTACH_PDF_EQUATION_WORKER_CONFIG")
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("worker-config"));
    }

    /// A missing page and the output cap give clean errors.
    #[test]
    fn missing_page_and_output_cap_fail_cleanly() {
        let out = run(&["--page", "2"]);
        assert_eq!(out.status.code(), Some(3));
        assert!(out.stdout.is_empty());
        let out = run(&["--max-output-bytes", "10"]);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
}
