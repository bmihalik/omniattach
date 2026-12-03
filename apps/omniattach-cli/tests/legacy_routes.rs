// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests that the legacy Office routes (DOC, RTF, PPT through LibreOffice) appear only with
//! `--external-backends`.
#![cfg(all(feature = "backends", feature = "documents"))]
use std::process::Command;

/// Runs the `omniattach` binary with `args`.
fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omniattach"))
        .args(args)
        .output()
        .unwrap()
}

/// With `--external-backends` the legacy Office routes are listed.
#[test]
fn external_backends_expose_legacy_office_pipeline_routes() {
    let o = run(&["--external-backends", "capabilities"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("legacy-doc-rtf"));
    assert!(out.contains("legacy-ppt"));
}

/// Without it they are not.
#[test]
fn legacy_office_routes_are_absent_without_external_backends() {
    let o = run(&["capabilities"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(!out.contains("legacy-doc-rtf"));
    assert!(!out.contains("legacy-ppt"));
}
