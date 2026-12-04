// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for configurable PDF limits with a page that calls a Form XObject several times,
//! and for reading a partial `limits` JSON object.
#![cfg(feature = "documents")]

use lopdf::{Object, Stream, dictionary};
use omniattach::documents::Options;
use omniattach::{Error, Limits};

/// A PDF that uses forms many times.
fn forms_pdf() -> Vec<u8> {
    let mut doc = lopdf::Document::with_version("1.4");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Times-Roman", "Encoding" => "WinAnsiEncoding",
    });
    let form = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 100.into(), 20.into()],
            "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}},
        },
        b"BT /F1 10 Tf 0 5 Td (label) Tj ET".to_vec(),
    ));
    let content =
        b"q 1 0 0 1 72 700 cm /Fm Do Q q 1 0 0 1 72 600 cm /Fm Do Q q 1 0 0 1 72 500 cm /Fm Do Q";
    let stream = doc.add_object(Stream::new(dictionary! {}, content.to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => stream,
        "Resources" => dictionary! {"XObject" => dictionary! {"Fm" => form}},
        "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1},
        ),
    );
    let root = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    doc.trailer.set("Root", root);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

/// Options allowing `n` form uses.
fn with_forms(n: usize) -> Options {
    let mut options = Options::default();
    options.limits.pdf_form_invocations = n;
    options
}

/// The form use limit can be raised.
#[test]
fn form_invocation_limit_is_configurable() {
    let bytes = forms_pdf();
    match omniattach::documents::Pdf::new("forms.pdf", &bytes, &with_forms(2)).inspect() {
        Err(Error::Limit(message)) => assert!(message.contains("pdf_form_invocations")),
        other => panic!("expected the Form limit, got {other:?}"),
    }
    let report = omniattach::documents::Pdf::new("forms.pdf", &bytes, &with_forms(3))
        .inspect()
        .unwrap();
    let labels = report
        .elements
        .iter()
        .filter(|e| e.text.as_deref() == Some("label"))
        .count();
    assert_eq!(labels, 3);
    assert!(
        omniattach::documents::Pdf::new("forms.pdf", &bytes, &with_forms(2))
            .equations(None)
            .is_err()
    );
    assert!(
        omniattach::documents::Pdf::new("forms.pdf", &bytes, &with_forms(3))
            .equations(None)
            .is_ok()
    );
}

/// Limits can be given as a partial JSON object.
#[test]
fn limits_read_any_subset_from_json() {
    let limits: Limits = serde_json::from_str(r#"{"pdf_form_invocations": 50000}"#).unwrap();
    assert_eq!(limits.pdf_form_invocations, 50_000);
    assert_eq!(
        limits.pdf_path_segments,
        Limits::default().pdf_path_segments
    );
    assert!(serde_json::from_str::<Limits>(r#"{"pdf_forms": 1}"#).is_err());
}
