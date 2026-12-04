// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for the ODT, ODP and ODS readers: nested lists, space runs, formula objects,
//! footnotes, numbered lists and header rows.
#![cfg(feature = "documents")]

use omniattach::documents::*;
use std::io::{Cursor, Write};

/// An ODF `content.xml` skeleton; `BODY` is replaced by the test content.
const ODF: &str = r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"><office:body>BODY</office:body></office:document-content>"#;

/// A ZIP package with the given members.
fn package(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// Extracts a package built from `entries`.
fn read(name: &str, entries: &[(&str, &str)]) -> Document {
    extract_bytes(name, &package(entries), &Options::default()).unwrap()
}

/// Nested list items point to their enclosing item.
#[test]
fn odt_nested_list_items_link_to_parent_item() {
    let input = ODF.replace(
        "BODY",
        r#"<office:text><text:list><text:list-item><text:p>A</text:p><text:list><text:list-item><text:p>B</text:p></text:list-item></text:list></text:list-item><text:list-item><text:p>C</text:p></text:list-item></text:list></office:text>"#,
    );
    let doc = read("a.odt", &[("content.xml", &input)]);
    assert_eq!(doc.blocks.len(), 3);
    assert_eq!(doc.blocks[0].parent_id, None);
    assert_eq!(
        doc.blocks[1].parent_id.as_deref(),
        Some(doc.blocks[0].id.as_str())
    );
    assert_eq!(doc.blocks[2].parent_id, None);
    assert_eq!(doc.blocks[1].source.path.as_deref(), Some("list-level:2"));
}

/// `text:s` space runs expand and are capped.
#[test]
fn odt_text_space_count_expands_and_is_capped() {
    let input = ODF.replace(
        "BODY",
        r#"<office:text><text:p>A<text:s text:c="3"/>B<text:s text:c="5000"/>C</text:p></office:text>"#,
    );
    let doc = read("a.odt", &[("content.xml", &input)]);
    assert_eq!(doc.blocks[0].text, format!("A   B{}C", " ".repeat(1000)));
}

/// A paragraph after a list is not linked to a list item.
#[test]
fn odt_paragraph_after_list_does_not_inherit_list_parent() {
    let input = ODF.replace(
        "BODY",
        r#"<office:text><text:list><text:list-item><text:p>A</text:p></text:list-item></text:list><text:p>Plain</text:p></office:text>"#,
    );
    let doc = read("a.odt", &[("content.xml", &input)]);
    assert_eq!(doc.blocks.len(), 2);
    assert_eq!(doc.blocks[1].text, "Plain");
    assert_eq!(doc.blocks[1].parent_id, None);
}

/// `children_of` returns the nested items.
#[test]
fn children_of_returns_nested_items() {
    let input = ODF.replace(
        "BODY",
        r#"<office:text><text:list><text:list-item><text:p>A</text:p><text:list><text:list-item><text:p>B</text:p></text:list-item></text:list></text:list-item></text:list></office:text>"#,
    );
    let doc = read("a.odt", &[("content.xml", &input)]);
    let children: Vec<&str> = doc
        .children_of(&doc.blocks[0].id)
        .map(|b| b.text.as_str())
        .collect();
    assert_eq!(children, vec!["B"]);
}

/// Formula objects become LaTeX, notes are separate paragraphs and numbered lists stay
/// numbered.
#[test]
fn odt_formula_objects_footnotes_and_numbered_lists() {
    let content = r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:xlink="http://www.w3.org/1999/xlink"><office:automatic-styles><text:list-style style:name="L1"><text:list-level-style-number text:level="1" style:num-format="1"/></text:list-style></office:automatic-styles><office:body><office:text><text:p>Energy <draw:frame><draw:object xlink:href="./Formula-0/"/></draw:frame> holds.<text:note text:id="ftn1"><text:note-citation>1</text:note-citation><text:note-body><text:p>The note.</text:p></text:note-body></text:note></text:p><text:p><draw:frame><draw:object xlink:href="Formula-1/"/></draw:frame></text:p><text:list text:style-name="L1"><text:list-item><text:p>One</text:p></text:list-item></text:list></office:text></office:body></office:document-content>"#;
    let inline = r#"<math xmlns="http://www.w3.org/1998/Math/MathML"><msup><mi>c</mi><mn>2</mn></msup></math>"#;
    let display = r#"<math xmlns="http://www.w3.org/1998/Math/MathML" display="block"><mfrac><mi>a</mi><mi>b</mi></mfrac></math>"#;
    let doc = read(
        "a.odt",
        &[
            ("content.xml", content),
            ("Formula-0/content.xml", inline),
            ("Formula-1/content.xml", display),
        ],
    );
    let texts: Vec<&str> = doc.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(
        texts,
        vec!["Energy c2 holds.", "The note.", "\\frac{a}{b}", "One"]
    );
    assert_eq!(doc.blocks[0].math[0].latex, "c^2");
    assert_eq!(doc.blocks[1].source.path.as_deref(), Some("footnote:ftn1"));
    assert!(matches!(doc.blocks[2].kind, BlockKind::Equation { .. }));
    assert!(matches!(
        doc.blocks[3].kind,
        BlockKind::ListItem { ordered: true }
    ));
}

/// The first table row becomes the header.
#[test]
fn odt_table_first_row_is_header() {
    let input = ODF.replace(
        "BODY",
        r#"<office:text><table:table><table:table-row><table:table-cell><text:p>Name</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell><text:p>Alpha</text:p></table:table-cell></table:table-row></table:table></office:text>"#,
    );
    let doc = read("a.odt", &[("content.xml", &input)]);
    assert!(doc.tables[0].has_header);
    assert_eq!(doc.tables[0].columns, vec!["Name"]);
    assert_eq!(doc.tables[0].rows.len(), 1);
}

/// An ODS text first row becomes the header; a row with numbers does not.
#[test]
fn ods_text_first_row_is_header_numbers_are_not() {
    let sheet = |rows: &str| {
        format!(
            r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"><office:body><office:spreadsheet><table:table table:name="S">{rows}</table:table></office:spreadsheet></office:body></office:document-content>"#
        )
    };
    let row = |a: &str, b: &str| {
        format!(
            r#"<table:table-row><table:table-cell office:value-type="string"><text:p>{a}</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="{b}"><text:p>{b}</text:p></table:table-cell></table:table-row>"#
        )
    };
    let header = format!(
        r#"<table:table-row><table:table-cell office:value-type="string"><text:p>Name</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>Value</text:p></table:table-cell></table:table-row>{}"#,
        row("Alpha", "42")
    );
    let doc = read("a.ods", &[("content.xml", &sheet(&header))]);
    assert!(doc.tables[0].has_header);
    assert_eq!(doc.tables[0].columns, vec!["Name", "Value"]);
    assert_eq!(doc.tables[0].rows.len(), 1);
    let doc = read(
        "a.ods",
        &[(
            "content.xml",
            &sheet(&format!("{}{}", row("A", "1"), row("B", "2"))),
        )],
    );
    assert!(!doc.tables[0].has_header);
    assert_eq!(doc.tables[0].columns, vec!["A", "B"]);
}
