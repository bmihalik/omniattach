// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Renders the document model as Markdown, plain text, JSON and CSV. Text is escaped for
//! Markdown and HTML, math is kept as `$...$`/`$$...$$`, and image links are written only
//! for safe asset paths.

use crate::documents::{BlockKind, Document, Result, Table};

/// Settings for writing tables as CSV.
#[derive(Debug, Clone)]
pub struct CsvOptions {
    /// Field separator.
    pub delimiter: u8,
    /// Write the column names as the first row.
    pub include_headers: bool,
    /// Text written for an empty cell.
    pub null: String,
    /// Prefix cells that a spreadsheet would read as a formula, for safety.
    pub escape_formulas: bool,
}

impl Default for CsvOptions {
    /// Comma-separated, with a header row and empty strings for missing values.
    fn default() -> Self {
        Self {
            delimiter: b',',
            include_headers: true,
            null: String::new(),
            escape_formulas: false,
        }
    }
}

/// Escapes Markdown and HTML special characters in text.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\\' | '`' | '*' | '_' | '[' | ']' | '#' | '!' | '|' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Paragraph text with inline math: `$latex$` inside the spans, escaped
/// text (and `\$`) outside them.
fn with_math(text: &str, math: &[crate::documents::InlineMath]) -> String {
    let mut out = String::new();
    let mut at = 0;
    let plain = |s: &str| escape(s).replace('$', "\\$");
    for m in math {
        let (Some(before), Some(_)) = (text.get(at..m.start), text.get(m.start..m.end)) else {
            continue;
        };
        let latex = m.latex.trim().replace(['\n', '\r'], " ");
        if latex.is_empty() || latex.contains('$') {
            continue;
        }
        out.push_str(&plain(before));
        out.push('$');
        out.push_str(&latex);
        out.push('$');
        at = m.end;
    }
    out.push_str(&plain(&text[at..]));
    out
}

/// A table cell for Markdown: escaped, with line breaks as `<br>`.
fn table_cell(text: &str) -> String {
    escape(text).replace('\n', "<br>").replace('\r', "")
}

/// An image reference to the asset's file, or a placeholder when the file name is unsafe.
fn image_markdown(doc: &Document, id: &str, label: &str) -> String {
    use std::path::{Component, Path};
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    let label = if label.is_empty() { "Image" } else { &label };
    let alt = escape(label);
    let asset = doc
        .assets
        .iter()
        .find(|a| a.id == id && a.media_type.starts_with("image/"));
    let Some(asset) = asset else {
        return format!("Image unavailable: {alt}");
    };
    let path = &asset.filename;
    if !path.starts_with("images/")
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || !Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return format!("Image unavailable: {alt}");
    }

    /// Characters percent-encoded in image link targets.
    const URL: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
        .add(b' ')
        .add(b'"')
        .add(b'<')
        .add(b'>')
        .add(b'`')
        .add(b'#')
        .add(b'?')
        .add(b'(')
        .add(b')')
        .add(b'[')
        .add(b']')
        .add(b'%');
    let path = percent_encoding::utf8_percent_encode(path, URL);
    format!("![{alt}]({path})")
}

/// `$$ ... $$` display math; a number becomes `\tag{n}`. A `$$` inside
/// the LaTeX cannot occur in valid math and is spaced apart.
fn equation_markdown(latex: &str, number: Option<&str>) -> String {
    let latex = latex.trim().replace("$$", "$ $");
    match number {
        Some(n) => format!("$$\n{latex} \\tag{{{}}}\n$$", n.replace(['{', '}'], "")),
        None => format!("$$\n{latex}\n$$"),
    }
}

impl Table {
    /// The table as CSV with the default options.
    pub fn to_csv(&self) -> Result<String> {
        self.to_csv_with(&CsvOptions::default())
    }

    /// The table as CSV with the given delimiter, header row and missing-value text.
    pub fn to_csv_with(&self, options: &CsvOptions) -> Result<String> {
        if matches!(options.delimiter, 0 | b'\"' | b'\n' | b'\r') {
            return Err(crate::Error::InvalidInput("invalid CSV delimiter".into()));
        }
        let present = |s: &str| -> String {
            if options.escape_formulas && s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
                format!("'{s}")
            } else {
                s.to_owned()
            }
        };
        let mut writer = csv::WriterBuilder::new()
            .delimiter(options.delimiter)
            .from_writer(Vec::new());
        if options.include_headers {
            writer.write_record(self.columns.iter().map(|s| present(s)))?;
        }
        for row in &self.rows {
            writer.write_record((0..self.columns.len()).map(|i| {
                present(
                    row.get(i)
                        .and_then(|c| c.raw.as_deref())
                        .unwrap_or(&options.null),
                )
            }))?;
        }
        let bytes = writer
            .into_inner()
            .map_err(|e| crate::Error::Io(e.into_error()))?;
        String::from_utf8(bytes).map_err(|e| crate::Error::Parse(e.to_string()))
    }

    /// The table as a Markdown pipe table.
    pub fn to_markdown(&self) -> String {
        if self.columns.is_empty() {
            return String::new();
        }
        let row = |items: Vec<String>| format!("| {} |\n", items.join(" | "));
        let mut out = row(self.columns.iter().map(|s| table_cell(s)).collect());
        out.push_str(&row(self.columns.iter().map(|_| "---".into()).collect()));
        for cells in &self.rows {
            out.push_str(&row((0..self.columns.len())
                .map(|i| table_cell(cells.get(i).map(|c| c.display()).unwrap_or("")))
                .collect()));
        }
        out
    }
}

impl Document {
    /// The document as indented JSON.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// The document as plain text: blocks separated by blank lines, tables as tab-separated
    /// rows.
    pub fn to_text(&self) -> String {
        self.blocks
            .iter()
            .map(|b| match &b.kind {
                BlockKind::Table { table_id } => {
                    self.tables
                        .iter()
                        .find(|t| t.id == *table_id)
                        .map(|t| {
                            let mut rows = Vec::new();
                            if t.has_header {
                                rows.push(t.columns.join("\t"));
                            }
                            rows.extend(t.rows.iter().map(|r| {
                                r.iter().map(|c| c.display()).collect::<Vec<_>>().join("\t")
                            }));
                            rows.join("\n")
                        })
                        .unwrap_or_default()
                }
                BlockKind::Image { .. } => format!(
                    "[Image: {}]",
                    b.text.split_whitespace().collect::<Vec<_>>().join(" ")
                ),
                BlockKind::ThematicBreak => "---".into(),
                BlockKind::Equation {
                    number: Some(number),
                } => format!("{} ({number})", b.text),
                _ => b.text.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// The document as Markdown: headings, paragraphs with inline math, nested lists, quotes,
    /// code, tables, equations and images.
    pub fn to_markdown(&self) -> String {
        let index: std::collections::HashMap<&str, &crate::documents::Block> =
            self.blocks.iter().map(|b| (b.id.as_str(), b)).collect();
        let text = |b: &crate::documents::Block| {
            if b.math.is_empty() {
                escape(&b.text)
            } else {
                with_math(&b.text, &b.math)
            }
        };
        let mut out = String::new();
        let mut previous_list = false;
        for b in &self.blocks {
            let is_list = matches!(b.kind, BlockKind::ListItem { .. });
            let part = match &b.kind {
                BlockKind::Heading { level } => {
                    format!("{} {}", "#".repeat((*level).clamp(1, 6) as usize), text(b))
                }
                BlockKind::Code { language } => {
                    let run = b.text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                    let fence = "`".repeat(3.max(run + 1));
                    let language = language
                        .as_deref()
                        .unwrap_or("")
                        .replace(['`', '\n', '\r'], "");
                    format!(
                        "{fence}{language}\n{}\n{fence}",
                        b.text.trim_end_matches('\n')
                    )
                }
                BlockKind::ListItem { ordered } => {
                    // Nested items are indented under the content of every
                    // enclosing list item (parent_id chain).
                    let mut indent = 0;
                    let mut parent = b.parent_id.as_deref();
                    for _ in 0..32 {
                        let Some(p) = parent.and_then(|id| index.get(id)) else {
                            break;
                        };
                        let BlockKind::ListItem { ordered } = p.kind else {
                            break;
                        };
                        indent += if ordered { 3 } else { 2 };
                        parent = p.parent_id.as_deref();
                    }
                    let marker = if *ordered { "1." } else { "-" };
                    let pad = " ".repeat(indent);
                    let cont = format!("\n{pad}{}", " ".repeat(marker.len() + 1));
                    format!("{pad}{marker} {}", text(b).replace('\n', &cont))
                }
                BlockKind::Quote => b
                    .text
                    .lines()
                    .map(|s| format!("> {}", escape(s)))
                    .collect::<Vec<_>>()
                    .join("\n"),
                BlockKind::Image { asset_id } => image_markdown(self, asset_id, &b.text),
                BlockKind::ThematicBreak => "---".into(),
                BlockKind::Equation { number } => equation_markdown(&b.text, number.as_deref()),
                BlockKind::Table { table_id } => self
                    .tables
                    .iter()
                    .find(|t| t.id == *table_id)
                    .map(Table::to_markdown)
                    .unwrap_or_default(),
                _ => text(b),
            };
            if !out.is_empty() {
                // Consecutive list items form one tight list.
                out.push_str(if is_list && previous_list {
                    "\n"
                } else {
                    "\n\n"
                });
            }
            out.push_str(&part);
            previous_list = is_list;
        }
        if out.is_empty() { out } else { out + "\n" }
    }
}
