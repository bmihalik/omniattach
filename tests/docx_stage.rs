// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for the DOCX reader: headings from styles, lists, notes, text boxes, equations and
//! tables.
#![cfg(feature = "documents")]

use omniattach::documents::*;
use std::io::{Cursor, Write};

/// WordprocessingML namespace.
const DOC_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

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

/// A `word/document.xml` with `body` inside.
fn document(body: &str) -> String {
    format!(r#"<w:document xmlns:w="{DOC_NS}"><w:body>{body}</w:body></w:document>"#)
}

/// A style based on a heading style is a heading.
#[test]
fn docx_heading_inherits_level_through_based_on() {
    let styles = format!(
        r#"<w:styles xmlns:w="{DOC_NS}"><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/></w:style><w:style w:type="paragraph" w:styleId="Custom"><w:basedOn w:val="Heading2"/></w:style></w:styles>"#
    );
    let body = document(
        r#"<w:p><w:pPr><w:pStyle w:val="Custom"/></w:pPr><w:r><w:t>Inherited</w:t></w:r></w:p>"#,
    );
    let doc = read(
        "a.docx",
        &[("word/document.xml", &body), ("word/styles.xml", &styles)],
    );
    assert!(matches!(
        doc.blocks[0].kind,
        BlockKind::Heading { level: 2 }
    ));
    assert_eq!(doc.blocks[0].text, "Inherited");
}

/// List items keep their level in the source path.
#[test]
fn docx_list_items_keep_level_in_source_path() {
    let body = document(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr></w:pPr><w:r><w:t>Nested item</w:t></w:r></w:p>"#,
    );
    let doc = read("a.docx", &[("word/document.xml", &body)]);
    assert!(matches!(
        doc.blocks[0].kind,
        BlockKind::ListItem { ordered: false }
    ));
    assert_eq!(doc.blocks[0].source.path.as_deref(), Some("list-level:1"));
}

/// Notes, headers and footers come after the body.
#[test]
fn docx_footnotes_headers_and_footers_follow_body() {
    let body = document(r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p>"#);
    let notes = format!(
        r#"<w:footnotes xmlns:w="{DOC_NS}"><w:footnote w:id="-1" w:type="separator"><w:p><w:r><w:t>sep</w:t></w:r></w:p></w:footnote><w:footnote w:id="1"><w:p><w:r><w:t>Note text</w:t></w:r></w:p></w:footnote></w:footnotes>"#
    );
    let header = format!(
        r#"<w:hdr xmlns:w="{DOC_NS}"><w:p><w:r><w:t>Header text</w:t></w:r></w:p></w:hdr>"#
    );
    let footer = format!(
        r#"<w:ftr xmlns:w="{DOC_NS}"><w:p><w:r><w:t>Footer text</w:t></w:r></w:p></w:ftr>"#
    );
    let doc = read(
        "a.docx",
        &[
            ("word/document.xml", &body),
            ("word/footnotes.xml", &notes),
            ("word/header1.xml", &header),
            ("word/footer1.xml", &footer),
        ],
    );
    assert_eq!(doc.blocks[0].text, "Body");
    assert_eq!(doc.blocks[0].source.path, None);
    let rest: Vec<(&str, Option<&str>)> = doc.blocks[1..]
        .iter()
        .map(|b| (b.text.as_str(), b.source.path.as_deref()))
        .collect();
    assert_eq!(rest.len(), 3);
    assert!(rest.contains(&("Note text", Some("footnote:1"))));
    assert!(rest.contains(&("Header text", Some("header"))));
    assert!(rest.contains(&("Footer text", Some("footer"))));
}

/// Numbered paragraphs use the numbering definition.
#[test]
fn docx_numbered_paragraphs_use_numbering_format() {
    let numbering = format!(
        r#"<w:numbering xmlns:w="{DOC_NS}"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="decimal"/></w:lvl><w:lvl w:ilvl="1"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:num w:numId="7"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let body = document(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="7"/></w:numPr></w:pPr><w:r><w:t>First</w:t></w:r></w:p><w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="7"/></w:numPr></w:pPr><w:r><w:t>Sub</w:t></w:r></w:p>"#,
    );
    let doc = read(
        "a.docx",
        &[
            ("word/document.xml", &body),
            ("word/numbering.xml", &numbering),
        ],
    );
    assert!(matches!(
        doc.blocks[0].kind,
        BlockKind::ListItem { ordered: true }
    ));
    assert!(matches!(
        doc.blocks[1].kind,
        BlockKind::ListItem { ordered: false }
    ));
    assert_eq!(doc.blocks[1].source.path.as_deref(), Some("list-level:1"));
}

/// Markers count and restart per list; the marker stays out of the text.
#[test]
fn docx_list_markers_count_and_restart() {
    let numbering = format!(
        r#"<w:numbering xmlns:w="{DOC_NS}"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%2)"/></w:lvl></w:abstractNum><w:num w:numId="7"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
    );
    let item = |ilvl: u8, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{ilvl}"/><w:numId w:val="7"/></w:numPr></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let body = document(&format!(
        "{}{}{}{}",
        item(0, "First"),
        item(0, "Second"),
        item(1, "Sub"),
        item(0, "Third")
    ));
    let doc = read(
        "a.docx",
        &[
            ("word/document.xml", &body),
            ("word/numbering.xml", &numbering),
        ],
    );
    let paths: Vec<Option<&str>> = doc
        .blocks
        .iter()
        .map(|b| b.source.path.as_deref())
        .collect();
    assert_eq!(
        paths,
        vec![
            Some("list-level:0;marker:1."),
            Some("list-level:0;marker:2."),
            Some("list-level:1;marker:a)"),
            Some("list-level:0;marker:3."),
        ]
    );
    // Markers stay in the source path; the text is the item content.
    let texts: Vec<&str> = doc.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, vec!["First", "Second", "Sub", "Third"]);
    assert_eq!(doc.blocks[2].parent_id.as_ref(), Some(&doc.blocks[1].id));
    assert_eq!(doc.blocks[3].parent_id, None);
    assert_eq!(
        doc.to_markdown(),
        "1. First\n1. Second\n   1. Sub\n1. Third\n"
    );
}

/// Text box paragraphs are separate blocks.
#[test]
fn docx_text_box_paragraphs_are_separate_blocks() {
    let body = document(
        r#"<w:p><w:r><w:t>Anchor</w:t></w:r><w:r><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml"><v:textbox><w:txbxContent><w:p><w:r><w:t>Boxed</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p>"#,
    );
    let doc = read("a.docx", &[("word/document.xml", &body)]);
    assert_eq!(doc.blocks.len(), 2);
    assert_eq!(doc.blocks[0].text, "Anchor");
    assert_eq!(doc.blocks[0].source.path, None);
    assert_eq!(doc.blocks[1].text, "Boxed");
    assert_eq!(doc.blocks[1].source.path.as_deref(), Some("textbox"));
}

/// OMML math namespace.
const MATH_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// Inline and display equations become LaTeX.
#[test]
fn docx_equations_become_latex() {
    let body = format!(
        r#"<w:p><w:r><w:t xml:space="preserve">Energy </w:t></w:r><m:oMath xmlns:m="{MATH_NS}"><m:r><m:t>E=m</m:t></m:r><m:sSup><m:e><m:r><m:t>c</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup></m:oMath><w:r><w:t xml:space="preserve"> holds.</w:t></w:r></w:p><w:p><m:oMathPara xmlns:m="{MATH_NS}"><m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath></m:oMathPara></w:p>"#
    );
    let doc = read("a.docx", &[("word/document.xml", &document(&body))]);
    assert_eq!(doc.blocks.len(), 2);
    assert_eq!(doc.blocks[0].math.len(), 1);
    assert_eq!(doc.blocks[0].math[0].latex, "E=mc^2");
    assert!(matches!(doc.blocks[1].kind, BlockKind::Equation { .. }));
    assert_eq!(doc.blocks[1].text, "\\frac{a}{b}");
    assert_eq!(
        doc.to_markdown(),
        "Energy $E=mc^2$ holds.\n\n$$\n\\frac{a}{b}\n$$\n"
    );
}

/// Merged cells keep their columns and the first row is the header.
#[test]
fn docx_tables_keep_merged_columns_and_header_row() {
    let cell = |text: &str, span: u8| {
        let props = if span > 1 {
            format!(r#"<w:tcPr><w:gridSpan w:val="{span}"/></w:tcPr>"#)
        } else {
            String::new()
        };
        format!(r#"<w:tc>{props}<w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#)
    };
    let body = format!(
        "<w:tbl><w:tr>{}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl>",
        cell("Group", 2),
        cell("C", 1),
        cell("a", 1),
        cell("b", 1),
        cell("c", 1)
    );
    let doc = read("a.docx", &[("word/document.xml", &document(&body))]);
    let table = &doc.tables[0];
    assert!(table.has_header);
    assert_eq!(table.columns, vec!["Group", "", "C"]);
    let row: Vec<&str> = table.rows[0].iter().map(Cell::display).collect();
    assert_eq!(row, vec!["a", "b", "c"]);
}
