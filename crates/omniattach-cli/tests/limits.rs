// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! `--max-*` limit flags: request options for routes, library limits for
//! the PDF element commands.
use clap::Parser;
use omniattach_cli::{
    args::{Cli, Command},
    service::make_request,
};
use serde_json::json;

/// The engine request built from a `plan` command line.
fn request(args: &[&str]) -> omniattach_cli::Result<omniattach_cli::service::EngineRequest> {
    let cli =
        Cli::try_parse_from(std::iter::once("omniattach").chain(args.iter().copied())).unwrap();
    let Command::Plan(plan) = cli.command else {
        panic!("expected plan")
    };
    make_request(&plan.request)
}

/// `--max-*` flags become the `limits` route option and merge with the options JSON.
#[test]
fn flags_become_the_limits_option() {
    assert!(
        request(&["plan", "a.pdf"])
            .unwrap()
            .options
            .get("limits")
            .is_none()
    );
    let r = request(&[
        "plan",
        "a.pdf",
        "--max-pdf-forms",
        "50000",
        "--max-cells",
        "7",
    ])
    .unwrap();
    assert_eq!(
        r.options["limits"],
        json!({"pdf_form_invocations": 50000, "cells": 7})
    );
    // Merged with other limits from the options JSON; the same limit twice is an error.
    let r = request(&[
        "plan",
        "a.pdf",
        "--options-json",
        r#"{"limits":{"blocks":9}}"#,
        "--max-pdf-forms",
        "5",
    ])
    .unwrap();
    assert_eq!(
        r.options["limits"],
        json!({"blocks": 9, "pdf_form_invocations": 5})
    );
    assert!(
        request(&[
            "plan",
            "a.pdf",
            "--options-json",
            r#"{"limits":{"pdf_form_invocations":9}}"#,
            "--max-pdf-forms",
            "5"
        ])
        .is_err()
    );
}

/// The PDF element commands accept the limit flags.
#[test]
fn element_commands_accept_limit_flags() {
    for args in [
        vec![
            "pdf-equations",
            "a.pdf",
            "--max-pdf-forms",
            "20000",
            "--max-pdf-path-segments",
            "50000",
        ],
        vec![
            "pdf-tables",
            "a.pdf",
            "--page",
            "1",
            "--max-pdf-forms",
            "20000",
        ],
        vec![
            "pdf-table",
            "a.pdf",
            "--page",
            "1",
            "--candidate",
            "1",
            "--max-pdf-path-segments",
            "9",
        ],
    ] {
        assert!(
            Cli::try_parse_from(std::iter::once("omniattach").chain(args.iter().copied())).is_ok(),
            "{args:?}"
        );
    }
    assert!(
        Cli::try_parse_from([
            "omniattach",
            "pdf-equations",
            "a.pdf",
            "--max-pdf-forms",
            "0"
        ])
        .is_err()
    );
}

/// Limit errors name the flag that raises the limit.
#[test]
fn limit_errors_name_the_flag() {
    let error = omniattach_cli::CliError::limit("PDF Form invocations (pdf_form_invocations)");
    assert!(error.as_json().to_string().contains("--max-pdf-forms"));
}

/// The PDF table, equation and join flags become route options.
#[test]
fn pdf_element_flags_become_route_options() {
    let r = request(&["plan", "a.pdf"]).unwrap();
    for key in [
        "pdf_tables",
        "pdf_equations",
        "pdf_inline_math",
        "pdf_table_join",
    ] {
        assert!(r.options.get(key).is_none(), "{key}");
    }
    let r = request(&[
        "plan",
        "a.pdf",
        "--no-pdf-tables",
        "--no-pdf-equations",
        "--no-pdf-inline-math",
        "--join-column-tolerance",
        "0.1",
        "--split-rows",
        "never",
        "--join-marker",
        "folytatás",
    ])
    .unwrap();
    assert_eq!(r.options["pdf_tables"], json!(false));
    assert_eq!(r.options["pdf_equations"], json!(false));
    assert_eq!(r.options["pdf_inline_math"], json!(false));
    assert_eq!(
        r.options["pdf_table_join"],
        json!({"column_tolerance": 0.1, "split_rows": "never", "markers": ["folytatás"]})
    );
    let r = request(&["plan", "a.pdf", "--no-join"]).unwrap();
    assert_eq!(r.options["pdf_table_join"], json!({"enabled": false}));
    let conflict = request(&[
        "plan",
        "a.pdf",
        "--no-pdf-tables",
        "--options-json",
        r#"{"pdf_tables": true}"#,
    ]);
    assert_eq!(conflict.unwrap_err().code, "INVALID_ARGUMENT");
}
