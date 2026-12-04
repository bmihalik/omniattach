// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for the PPTX reader: shapes in slide order, grouped shapes in XML order, and
//! alternate content read once, from its choice, with its math.
#![cfg(feature = "documents")]

use omniattach::documents::*;
use std::io::{Cursor, Write};

/// PresentationML namespace.
const PRES_NS: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
/// DrawingML namespace.
const DRAW_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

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

/// Shapes are read in slide order, not by position.
#[test]
fn pptx_shapes_read_in_slide_order_not_position() {
    let presentation = format!(
        r#"<p:presentation xmlns:p="{PRES_NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="1" r:id="rA"/></p:sldIdLst></p:presentation>"#
    );
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rA" Target="slides/slide1.xml"/></Relationships>"#;
    let slide = format!(
        r#"<p:sld xmlns:p="{PRES_NS}" xmlns:a="{DRAW_NS}"><p:cSld><p:spTree><p:sp><p:spPr><a:xfrm><a:off x="0" y="5000"/></a:xfrm></p:spPr><p:txBody><a:p><a:r><a:t>Lower</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:spPr><a:xfrm><a:off x="0" y="100"/></a:xfrm></p:spPr><p:txBody><a:p><a:r><a:t>Upper</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
    );
    let bytes = package(&[
        ("ppt/presentation.xml", &presentation),
        ("ppt/_rels/presentation.xml.rels", rels),
        ("ppt/slides/slide1.xml", &slide),
    ]);
    let doc = extract_bytes("a.pptx", &bytes, &Options::default()).unwrap();
    assert_eq!(doc.blocks.len(), 2);
    assert_eq!(doc.blocks[0].text, "Lower");
    assert_eq!(doc.blocks[1].text, "Upper");
    assert_eq!(doc.blocks[0].source.slide, Some(1));
}

/// Grouped shapes keep their XML order.
#[test]
fn pptx_group_shapes_keep_xml_order() {
    let presentation = format!(
        r#"<p:presentation xmlns:p="{PRES_NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="1" r:id="rA"/></p:sldIdLst></p:presentation>"#
    );
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rA" Target="slides/slide1.xml"/></Relationships>"#;
    let slide = format!(
        r#"<p:sld xmlns:p="{PRES_NS}" xmlns:a="{DRAW_NS}"><p:cSld><p:spTree><p:grpSp><p:nvGrpSpPr/><p:grpSpPr/><p:sp><p:txBody><a:p><a:r><a:t>Inner first</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:txBody><a:p><a:r><a:t>Inner second</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp><p:sp><p:txBody><a:p><a:r><a:t>After group</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
    );
    let bytes = package(&[
        ("ppt/presentation.xml", &presentation),
        ("ppt/_rels/presentation.xml.rels", rels),
        ("ppt/slides/slide1.xml", &slide),
    ]);
    let doc = extract_bytes("a.pptx", &bytes, &Options::default()).unwrap();
    let texts: Vec<&str> = doc.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, vec!["Inner first", "Inner second", "After group"]);
}

/// Alternate content is read once, from its choice, with its math.
#[test]
fn pptx_alternate_content_shapes_are_read_once_with_math() {
    let presentation = format!(
        r#"<p:presentation xmlns:p="{PRES_NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="1" r:id="rA"/></p:sldIdLst></p:presentation>"#
    );
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rA" Target="slides/slide1.xml"/></Relationships>"#;
    let slide = format!(
        r#"<p:sld xmlns:p="{PRES_NS}" xmlns:a="{DRAW_NS}" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><p:cSld><p:spTree><mc:AlternateContent><mc:Choice Requires="a14"><p:sp><p:txBody><a:p><a:r><a:t>Energy </a:t></a:r><a14:m><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></a14:m></a:p></p:txBody></p:sp></mc:Choice><mc:Fallback><p:sp><p:txBody><a:p><a:r><a:t>Picture copy</a:t></a:r></a:p></p:txBody></p:sp></mc:Fallback></mc:AlternateContent><p:sp><p:txBody><a:p><a:r><a:t>After</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
    );
    let bytes = package(&[
        ("ppt/presentation.xml", &presentation),
        ("ppt/_rels/presentation.xml.rels", rels),
        ("ppt/slides/slide1.xml", &slide),
    ]);
    let doc = extract_bytes("a.pptx", &bytes, &Options::default()).unwrap();
    let texts: Vec<&str> = doc.blocks.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(texts, vec!["Energy x", "After"]);
    assert_eq!(doc.blocks[0].math[0].latex, "x");
}
