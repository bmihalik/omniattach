//! `--max-*` limit flags: request options for routes, library limits for
//! the PDF element commands.
use clap::Parser;
use omniattach_cli::{
    args::{Cli, Command},
    service::make_request,
};
use serde_json::json;

fn request(args: &[&str]) -> omniattach_cli::Result<omniattach_cli::service::EngineRequest> {
    let cli =
        Cli::try_parse_from(std::iter::once("omniattach").chain(args.iter().copied())).unwrap();
    let Command::Plan(plan) = cli.command else {
        panic!("expected plan")
    };
    make_request(&plan.request)
}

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

#[test]
fn limit_errors_name_the_flag() {
    let error = omniattach_cli::CliError::limit("PDF Form invocations (pdf_form_invocations)");
    assert!(error.as_json().to_string().contains("--max-pdf-forms"));
}
