// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The document model every reader produces: blocks (headings, paragraphs, lists, tables,
//! equations, images) with source spans, tables of cells, assets and diagnostics.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A document read from a file: blocks, tables, assets and diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Document {
    /// Version of the document format.
    pub schema_version: String,
    /// Facts about the input file.
    pub source: Source,
    /// Document title, if known.
    pub title: Option<String>,
    /// Input format name.
    pub format: String,
    /// Name and version of the reader.
    pub extractor: String,
    /// The blocks in reading order.
    pub blocks: Vec<Block>,
    /// The tables.
    pub tables: Vec<Table>,
    /// Warnings found while reading.
    pub diagnostics: Vec<Diagnostic>,
    /// Files taken from the document, such as images.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<ExtractedAsset>,
}

/// Facts about an input file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Source {
    /// File name.
    pub name: String,
    /// SHA-256 hash of the content.
    pub sha256: String,
    /// File size in bytes.
    pub byte_length: usize,
    /// Text encoding, for text formats.
    pub encoding: Option<String>,
}

/// In-memory asset bytes remain serialized as before; binary-file export is separate.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExtractedAsset {
    /// Stable id of the asset.
    pub id: String,
    /// File name to write it under.
    pub filename: String,
    /// Media type.
    pub media_type: String,
    /// SHA-256 hash of the content.
    pub sha256: String,
    /// Size in bytes.
    pub byte_length: usize,
    /// The content.
    pub bytes: Vec<u8>,
    /// Where it comes from in the document.
    pub source: SourceSpan,
}

/// One-based positions except zero-based, half-open decoded UTF-8 offsets.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceSpan {
    /// Archive member, such as `word/document.xml`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub member: Option<String>,
    /// Page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Slide number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide: Option<u32>,
    /// Sheet name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// Row number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    /// Column number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// First line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_start: Option<u32>,
    /// Last line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_end: Option<u32>,
    /// Start byte in the decoded text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decoded_byte_start: Option<usize>,
    /// End byte in the decoded text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decoded_byte_end: Option<usize>,
    /// Other location, such as an XML path or a PDF object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// The kinds of document blocks.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BlockKind {
    /// A paragraph.
    Paragraph,
    /// A heading.
    Heading {
        /// Heading level, from 1.
        level: u8,
    },
    /// A code block.
    Code {
        /// Code language, if known.
        language: Option<String>,
    },
    /// A list item.
    ListItem {
        /// True for a numbered list.
        ordered: bool,
    },
    /// A quotation.
    Quote,
    /// A table.
    Table {
        /// Id of the table in the document's table list.
        table_id: String,
    },
    /// Block.text is an alt label, not an inferred visual description.
    Image {
        /// Id of the image asset.
        asset_id: String,
    },
    /// A horizontal rule.
    ThematicBreak,
    /// Display equation; `Block.text` is LaTeX (without `$$`).
    Equation {
        /// Equation number as printed, without parentheses, e.g. `3`.
        number: Option<String>,
    },
}

/// One block of a document, such as a heading or a paragraph.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Block {
    /// Stable id of the block.
    pub id: String,
    /// Id of the heading the block belongs to.
    pub parent_id: Option<String>,
    /// What kind of block it is.
    pub kind: BlockKind,
    /// The block text.
    pub text: String,
    /// The headings above the block, outermost first.
    pub section_path: Vec<String>,
    /// Where it comes from in the file.
    pub source: SourceSpan,
    /// True when the block should not be split into chunks.
    pub keep_together: bool,
    /// Inline math inside `text` (PDF paragraphs), sorted and disjoint.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub math: Vec<InlineMath>,
}

/// A stretch of `Block.text` that is inline math. Markdown renders it as
/// `$latex$`; plain text keeps the original characters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InlineMath {
    /// Byte range in `Block.text`.
    pub start: usize,
    /// End byte of the math in the block text.
    pub end: usize,
    /// The math as LaTeX.
    pub latex: String,
}

/// A typed spreadsheet value.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum CellValue {
    /// Text.
    Text(String),
    /// A whole number.
    Integer(i64),
    /// A decimal number.
    Number(f64),
    /// True or false.
    Boolean(bool),
    /// A spreadsheet date number, with the calendar date when it can be worked out.
    SpreadsheetDate {
        /// The date serial number.
        serial: f64,
        /// The date and time as ISO text, if known.
        calendar: Option<String>,
    },
    /// An ISO date and time.
    DateTime(String),
    /// A spreadsheet error, such as `#DIV/0!`.
    Error(String),
}

/// One table cell.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Cell {
    /// The cell text, if any.
    pub raw: Option<String>,
    /// The typed value, if known.
    pub value: Option<CellValue>,
    /// The spreadsheet formula, if any.
    pub formula: Option<String>,
    /// Where it comes from in the file.
    pub source: SourceSpan,
}

impl Cell {
    /// A text cell whose raw and typed value are `text`.
    pub fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            raw: Some(text.clone()),
            value: Some(CellValue::Text(text)),
            ..Self::default()
        }
    }

    /// The cell as written in the source (empty when missing).
    pub fn display(&self) -> &str {
        self.raw.as_deref().unwrap_or("")
    }
}

/// A table read from a document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Table {
    /// Stable id of the table.
    pub id: String,
    /// Table or sheet name, if any.
    pub name: Option<String>,
    /// Column names.
    pub columns: Vec<String>,
    /// True when the first row is a header.
    pub has_header: bool,
    /// The rows.
    pub rows: Vec<Vec<Cell>>,
    /// Where it comes from in the file.
    pub source: SourceSpan,
}

/// A warning found while reading a document.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagnostic {
    /// Short machine-readable code.
    pub code: String,
    /// Human-readable description.
    pub message: String,
    /// Where it happened, if known.
    pub source: Option<SourceSpan>,
}

impl Document {
    /// The blocks whose parent is `block_id`.
    pub fn children_of<'a>(&'a self, block_id: &'a str) -> impl Iterator<Item = &'a Block> + 'a {
        self.blocks
            .iter()
            .filter(move |b| b.parent_id.as_deref() == Some(block_id))
    }

    /// Appends a block with a new id; it starts in the section of the previous block.
    pub(crate) fn push(&mut self, kind: BlockKind, text: String, source: SourceSpan) {
        let (section_path, parent_id) = self
            .blocks
            .last()
            .map(|b| (b.section_path.clone(), b.parent_id.clone()))
            .unwrap_or_default();
        let keep_together = matches!(
            kind,
            BlockKind::Code { .. }
                | BlockKind::Table { .. }
                | BlockKind::Image { .. }
                | BlockKind::Equation { .. }
        );
        self.blocks.push(Block {
            id: format!("{}:b{}", self.source.sha256, self.blocks.len() + 1),
            parent_id,
            kind,
            text,
            section_path,
            source,
            keep_together,
            math: Vec::new(),
        });
    }

    /// Appends a heading under the nearest higher heading and extends the section path; the
    /// first heading becomes the title when there is none.
    pub(crate) fn heading(&mut self, level: u8, text: String, span: SourceSpan) {
        let parent = self
            .blocks
            .iter()
            .rev()
            .find(|b| matches!(b.kind,BlockKind::Heading {level:l} if l<level));
        let (mut path, parent_id) = parent
            .map(|b| (b.section_path.clone(), Some(b.id.clone())))
            .unwrap_or_default();
        path.push(text.clone());
        self.push(BlockKind::Heading { level }, text.clone(), span);
        let block = self.blocks.last_mut().unwrap();
        block.section_path = path;
        block.parent_id = parent_id;
        if self.title.is_none() {
            self.title = Some(text);
        }
    }

    /// A body block under the nearest heading (no parent before the first
    /// heading; list nesting is set by the readers afterwards).
    pub(crate) fn paragraph(&mut self, kind: BlockKind, text: String, span: SourceSpan) {
        self.push(kind, text, span);
        let parent = self
            .blocks
            .iter()
            .rev()
            .skip(1)
            .find(|b| matches!(b.kind, BlockKind::Heading { .. }))
            .map(|b| b.id.clone());
        self.blocks.last_mut().unwrap().parent_id = parent;
    }

    /// Stores a table with a new id and adds a table block pointing to it.
    pub(crate) fn add_table(&mut self, mut table: Table) {
        table.id = format!("{}:t{}", self.source.sha256, self.tables.len() + 1);
        self.paragraph(
            BlockKind::Table {
                table_id: table.id.clone(),
            },
            String::new(),
            table.source.clone(),
        );
        self.tables.push(table);
    }

    /// Stores an embedded file (image) with its hash and source, and returns its id.
    pub(crate) fn asset(
        &mut self,
        filename: String,
        media_type: &str,
        bytes: Vec<u8>,
        source: SourceSpan,
    ) {
        let sha256 = format!("{:x}", Sha256::digest(&bytes));
        let id = format!("{}:a{}", self.source.sha256, self.assets.len() + 1);
        self.assets.push(ExtractedAsset {
            id,
            filename,
            media_type: media_type.into(),
            sha256,
            byte_length: bytes.len(),
            bytes,
            source,
        });
    }

    /// Adds a warning diagnostic.
    pub(crate) fn warn(&mut self, code: &str, message: impl Into<String>) {
        self.diagnostics.push(Diagnostic {
            code: code.into(),
            message: message.into(),
            source: None,
        });
    }
}
