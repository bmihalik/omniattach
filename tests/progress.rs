// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for conversion progress steps: the parsers report the pages they read through
//! `Options::progress`, and the documents route forwards them as `Converting` events with a
//! `step`, between the staging and completed events.
#![cfg(feature = "documents")]

use omniattach::documents::{Options, extract_bytes};
use omniattach::{
    Context, ConversionRequest, Goal, OmniAttach, PartUnit, ProgressEvent, ProgressStep, Stage,
    StepObserver,
};
use std::sync::{Arc, Mutex};

/// A PDF with `pages` empty pages.
fn pdf(pages: usize) -> Vec<u8> {
    let kids: Vec<String> = (0..pages).map(|i| format!("{} 0 R", i + 3)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        ),
    ];
    for _ in 0..pages {
        objects.push("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>".into());
    }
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

/// The parser reports every page, then the elements phase.
#[test]
fn pdf_parser_reports_each_page_and_the_elements_phase() {
    let steps = Arc::new(Mutex::new(Vec::new()));
    let sink = steps.clone();
    let options = Options {
        progress: Some(StepObserver(Arc::new(move |s: &ProgressStep| {
            sink.lock().unwrap().push(s.clone())
        }))),
        ..Default::default()
    };
    extract_bytes("three.pdf", &pdf(3), &options).unwrap();
    let steps = steps.lock().unwrap();
    let pages: Vec<(u64, Option<u64>)> = steps
        .iter()
        .filter_map(|s| match s {
            ProgressStep::Part {
                unit: PartUnit::Page,
                done,
                total,
            } => Some((*done, *total)),
            _ => None,
        })
        .collect();
    assert_eq!(pages, vec![(1, Some(3)), (2, Some(3)), (3, Some(3))]);
    assert_eq!(
        steps.last(),
        Some(&ProgressStep::Phase {
            name: "pdf_elements".into()
        })
    );
}

/// The facade sends the steps as converting events, in order, and serializes them with a
/// `kind` tag; events without a step carry no `step` field.
#[test]
fn facade_forwards_parser_steps_between_staging_and_completed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.pdf");
    std::fs::write(&path, pdf(2)).unwrap();
    let events = Arc::new(Mutex::new(Vec::<ProgressEvent>::new()));
    let sink = events.clone();
    let context = Context::default()
        .with_progress(move |e: &ProgressEvent| sink.lock().unwrap().push(e.clone()));
    let engine = OmniAttach::builder().documents().build().unwrap();
    engine
        .convert(&ConversionRequest::new(&path, Goal::Markdown), &context)
        .unwrap();
    let events = events.lock().unwrap();
    assert_eq!(events.first().unwrap().stage, Stage::Staging);
    assert_eq!(events.last().unwrap().stage, Stage::Completed);
    let steps: Vec<&ProgressEvent> = events.iter().filter(|e| e.step.is_some()).collect();
    assert!(
        steps
            .iter()
            .all(|e| e.stage == Stage::Converting && e.route == "documents")
    );
    let json = serde_json::to_value(steps[1]).unwrap();
    assert_eq!(
        json["step"],
        serde_json::json!({"kind": "part", "unit": "page", "done": 2, "total": 2})
    );
    let staging = serde_json::to_value(events.first().unwrap()).unwrap();
    assert!(staging.get("step").is_none());
}
