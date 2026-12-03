// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! HTML reader (also used for EPUB chapters and Kindle books): headings, paragraphs, lists,
//! quotes, code, tables and MathML or TeX math.

use crate::documents::math::MathNode;
use crate::documents::{BlockKind, Cell, Document, Error, Options, Result, SourceSpan, Table};
use scraper::{ElementRef, Html, Node, Selector};

/// A CSS selector from a constant string.
fn selector(s: &str) -> Selector {
    Selector::parse(s).unwrap()
}

/// True when the element or one of its ancestors is not rendered (script, style, head,
/// `hidden`).
fn hidden(element: ElementRef<'_>) -> bool {
    std::iter::once(element)
        .chain(element.ancestors().filter_map(ElementRef::wrap))
        .any(|e| {
            matches!(
                e.value().name(),
                "script" | "style" | "noscript" | "template" | "head"
            ) || e.value().attr("hidden").is_some()
        })
}

/// The visible text of an element, whitespace collapsed unless `pre`.
fn content(element: ElementRef<'_>, pre: bool) -> String {
    rich(element, pre).text
}

/// A MathML `math` element as a math tree.
fn math_node(node: ego_tree::NodeRef<'_, Node>, depth: usize) -> MathNode {
    match node.value() {
        Node::Text(text) => MathNode::Text(text.to_string()),
        Node::Element(e) => MathNode::Element {
            name: e.name().to_owned(),
            attrs: e
                .attrs()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
            children: if depth > crate::documents::math::MAX_DEPTH {
                Vec::new()
            } else {
                node.children()
                    .filter(|c| matches!(c.value(), Node::Text(_) | Node::Element(_)))
                    .map(|c| math_node(c, depth + 1))
                    .collect()
            },
        },
        _ => MathNode::Text(String::new()),
    }
}

/// Text of a block with its MathML formulas as LaTeX spans.
struct Rich {
    /// The plain text.
    text: String,
    /// Inline math found in the text.
    math: Vec<crate::documents::InlineMath>,
    /// The only content is one `display="block"` formula.
    display: bool,
}

/// Stands for one formula while whitespace is normalized.
const MATH_MARK: char = '\u{E000}';

/// The visible text of an element with its formulas: MathML and TeX spans become LaTeX math
/// spans, and a lone display formula is flagged.
fn rich(element: ElementRef<'_>, pre: bool) -> Rich {
    let mut out = String::new();
    let mut formulas = Vec::new();
    let in_math = |node: ego_tree::NodeRef<'_, Node>| {
        node.ancestors()
            .filter_map(ElementRef::wrap)
            .take_while(|e| e.id() != element.id())
            .any(|e| e.value().name() == "math" || tex_span(e).is_some())
    };
    for node in element.descendants() {
        if let Some((latex, block)) = ElementRef::wrap(node)
            .filter(|_| !pre && !in_math(node))
            .and_then(tex_span)
        {
            out.push(MATH_MARK);
            formulas.push((latex.clone(), latex, block));
            continue;
        }
        match node.value() {
            Node::Element(e) if e.name() == "math" && !in_math(node) && !pre => {
                if node.ancestors().filter_map(ElementRef::wrap).any(hidden) {
                    continue;
                }
                let tree = math_node(node, 0);
                let latex = crate::documents::math::mathml_latex(&tree);
                let text = crate::documents::math::mathml_text(&tree);
                if latex.is_empty() {
                    out.push_str(&text);
                } else {
                    out.push(MATH_MARK);
                    formulas.push((
                        text.split_whitespace().collect::<String>(),
                        latex,
                        tree.is_block(),
                    ));
                }
            }
            _ if in_math(node) => {}
            Node::Text(text) => {
                if !node.ancestors().filter_map(ElementRef::wrap).any(hidden) {
                    out.push_str(&text.replace(MATH_MARK, ""));
                }
            }
            Node::Element(e) if e.name() == "br" => out.push('\n'),
            _ => {}
        }
    }
    if !pre {
        out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let display = formulas.len() == 1 && formulas[0].2 && out.trim() == MATH_MARK.to_string();
    let mut text = String::with_capacity(out.len());
    let mut math = Vec::new();
    let mut formulas = formulas.into_iter();
    for c in out.chars() {
        if c != MATH_MARK {
            text.push(c);
        } else if let Some((plain, latex, _)) = formulas.next() {
            let start = text.len();
            text.push_str(&plain);
            math.push(crate::documents::InlineMath {
                start,
                end: text.len(),
                latex,
            });
        }
    }
    Rich {
        text,
        math,
        display,
    }
}

/// TeX written by Pandoc and MathJax pages: `<span class="math inline">`
/// holding `\(...\)` and `<span class="math display">` holding `\[...\]`
/// or `$$...$$`. Returns the LaTeX and whether it is display math.
fn tex_span(e: ElementRef<'_>) -> Option<(String, bool)> {
    if e.value().name() != "span" || !e.value().classes().any(|c| c == "math") {
        return None;
    }
    let text = e.text().collect::<String>();
    let text = text.trim();
    let block = e.value().classes().any(|c| c == "display");
    let inner = text
        .strip_prefix("\\(")
        .and_then(|t| t.strip_suffix("\\)"))
        .or_else(|| text.strip_prefix("\\[").and_then(|t| t.strip_suffix("\\]")))
        .or_else(|| text.strip_prefix("$$").and_then(|t| t.strip_suffix("$$")))?;
    let latex = inner.split_whitespace().collect::<Vec<_>>().join(" ");
    (!latex.is_empty()).then_some((latex, block))
}

/// A KindleGen (MOBI 6) heading: a paragraph whose text is all inside
/// `<font size>` 4 or larger, as KindleGen writes `<hN>` (7 and 6 → 1,
/// 5 → 2, 4 → 3).
fn font_heading(element: ElementRef<'_>) -> Option<u8> {
    let mut level: Option<u8> = None;
    for node in element.descendants() {
        let Node::Text(text) = node.value() else {
            continue;
        };
        if text.trim().is_empty() {
            continue;
        }
        let size = node
            .ancestors()
            .filter_map(ElementRef::wrap)
            .take_while(|e| e.id() != element.id())
            .filter(|e| e.value().name() == "font")
            .find_map(|e| e.value().attr("size"))
            .and_then(|v| {
                let v = v.trim();
                match v.strip_prefix('+') {
                    Some(rel) => rel.parse::<u8>().ok().map(|r| r.saturating_add(3)),
                    None => v.parse::<u8>().ok(),
                }
            })?;
        let this = match size {
            6.. => 1,
            5 => 2,
            4 => 3,
            _ => return None,
        };
        level = Some(level.map_or(this, |l| l.min(this)));
    }
    level
}

/// True when an ancestor is itself read as a block, so the element is not read twice.
fn selected_ancestor(element: ElementRef<'_>) -> bool {
    element.ancestors().filter_map(ElementRef::wrap).any(|e| {
        matches!(
            e.value().name(),
            "p" | "pre"
                | "li"
                | "td"
                | "th"
                | "table"
                | "blockquote"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "math"
        )
    })
}

/// How the HTML was written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flavor {
    /// Ordinary HTML.
    Html,
    /// KindleGen MOBI 6 markup: headings are `<font size>` paragraphs.
    Mobi,
}

/// Reads the block elements of an HTML page into the document: headings (also KindleGen font
/// headings for MOBI), paragraphs with math, list items, quotes, code, tables and equations.
pub(crate) fn extract(
    doc: &mut Document,
    text: &str,
    member: Option<&str>,
    flavor: Flavor,
    options: &Options,
) -> Result<()> {
    let html = Html::parse_document(text);
    if doc.title.is_none() {
        doc.title = html
            .select(&selector("title"))
            .next()
            .map(|e| e.text().collect::<String>());
    }
    let start = doc.blocks.len();
    for element in html.select(&selector(
        "h1,h2,h3,h4,h5,h6,p,pre,li,blockquote,table,math",
    )) {
        if hidden(element) || selected_ancestor(element) {
            continue;
        }
        if doc.blocks.len() >= options.limits.blocks {
            return Err(Error::Limit("HTML blocks".into()));
        }
        let span = SourceSpan {
            member: member.map(str::to_owned),
            ..Default::default()
        };
        let name = element.value().name();
        if name == "table" {
            let mut rows = Vec::new();
            let mut header = false;
            let mut merged = false;
            let mut count = 0;
            for (ri, tr) in element.select(&selector("tr")).enumerate() {
                // Ignore rows belonging to nested tables.
                if tr
                    .ancestors()
                    .filter_map(ElementRef::wrap)
                    .find(|e| e.value().name() == "table")
                    .is_some_and(|e| e.id() != element.id())
                {
                    continue;
                }
                let mut row = Vec::new();
                for td in tr
                    .children()
                    .filter_map(ElementRef::wrap)
                    .filter(|e| matches!(e.value().name(), "td" | "th"))
                {
                    if ri == 0 && td.value().name() == "th" {
                        header = true;
                    }
                    merged |= td.value().attr("colspan").is_some()
                        || td.value().attr("rowspan").is_some();
                    count += 1;
                    if count > options.limits.cells {
                        return Err(Error::Limit("HTML table cells".into()));
                    }
                    let mut cell = Cell::text(content(td, false));
                    cell.source = span.clone();
                    row.push(cell);
                }
                rows.push(row);
            }
            let width = rows.iter().map(Vec::len).max().unwrap_or(0);
            let columns = if header && !rows.is_empty() {
                rows.remove(0)
                    .iter()
                    .map(|c| c.display().to_owned())
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let mut table = Table {
                id: String::new(),
                name: None,
                columns,
                has_header: header,
                rows,
                source: span,
            };
            while table.columns.len() < width {
                table
                    .columns
                    .push(format!("column_{}", table.columns.len() + 1));
            }
            if table.rows.len().saturating_mul(width) > options.limits.cells {
                return Err(Error::Limit("padded HTML cells".into()));
            }
            for row in &mut table.rows {
                row.resize(width, Cell::default());
            }
            if merged {
                doc.warn(
                    "TABLE_MERGES_FLATTENED",
                    "HTML row/column spans are not reconstructed",
                );
            }
            doc.add_table(table);
            continue;
        }
        let Rich {
            text: value,
            math,
            display,
        } = rich(element, name == "pre");
        if value.trim().is_empty() {
            continue;
        }
        let level = name
            .strip_prefix('h')
            .and_then(|s| s.parse::<u8>().ok())
            .or_else(|| {
                (flavor == Flavor::Mobi && name == "p")
                    .then(|| font_heading(element))
                    .flatten()
            });
        if display {
            let latex = math.into_iter().next().map(|m| m.latex).unwrap_or_default();
            doc.paragraph(BlockKind::Equation { number: None }, latex, span);
        } else if let Some(level) = level {
            doc.heading(level, value, span);
        } else {
            let kind = match name {
                "pre" => BlockKind::Code { language: None },
                "li" => BlockKind::ListItem {
                    ordered: element
                        .parent()
                        .and_then(ElementRef::wrap)
                        .is_some_and(|e| e.value().name() == "ol"),
                },
                "blockquote" => BlockKind::Quote,
                _ => BlockKind::Paragraph,
            };
            doc.paragraph(kind, value, span);
            if let Some(block) = doc.blocks.last_mut() {
                block.math = math;
            }
        }
    }
    if start == doc.blocks.len()
        && let Some(body) = html.select(&selector("body")).next()
    {
        let value = content(body, false);
        if !value.is_empty() {
            doc.paragraph(
                BlockKind::Paragraph,
                value,
                SourceSpan {
                    member: member.map(str::to_owned),
                    ..Default::default()
                },
            );
        }
    }
    doc.warn("HTML_TEXT_PROJECTION", "Inline markup/link destinations/images and CSS visibility are not preserved (MathML formulas are kept as LaTeX, from their TeX annotation when present); scripts/styles are omitted, no resources are fetched");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// KindleGen font-size paragraphs are headings in MOBI mode only.
    #[test]
    fn kindlegen_font_paragraphs_are_headings() {
        let html = r#"<p><font size="7"><b>Moby Dick</b></font></p><p height="1em"><font size="5"><b> CHAPTER 1. Loomings. </b></font></p><p>Call me <font size="5">Ishmael</font>.</p>"#;
        let empty = || {
            let mut doc = crate::documents::extract_as(
                "a.html",
                b"",
                crate::documents::Format::Html,
                &Options::default(),
            )
            .unwrap();
            doc.blocks.clear();
            doc
        };
        let mut doc = empty();
        extract(&mut doc, html, None, Flavor::Mobi, &Options::default()).unwrap();
        let kinds: Vec<_> = doc.blocks.iter().map(|b| b.kind.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                BlockKind::Heading { level: 1 },
                BlockKind::Heading { level: 2 },
                BlockKind::Paragraph
            ]
        );
        let mut doc = empty();
        extract(&mut doc, html, None, Flavor::Html, &Options::default()).unwrap();
        assert!(doc.blocks.iter().all(|b| b.kind == BlockKind::Paragraph));
    }
}
