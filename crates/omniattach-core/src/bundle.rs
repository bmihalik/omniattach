// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! ConversionBundle: canonical result envelope and typed records.

use serde::{Deserialize, Serialize};

pub const BUNDLE_SCHEMA: &str = "omniattach.bundle.v1";

/// The full result of converting one source file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionBundle {
    /// Version of the bundle format.
    pub schema_version: String,
    /// Whether the conversion finished.
    pub status: BundleStatus,
    /// Facts about the input file.
    pub source: SourceManifest,
    /// Text documents.
    pub documents: Vec<Document>,
    /// Tables.
    pub tables: Vec<Table>,
    /// Media timelines.
    pub timelines: Vec<Timeline>,
    /// Files written, such as images and CSV files.
    pub assets: Vec<AssetRef>,
    /// Products made and their status.
    pub products: Vec<Product>,
    /// How each part of the output was made.
    pub derivations: Vec<Derivation>,
    /// Warnings and errors.
    pub diagnostics: Vec<Diagnostic>,
}

impl ConversionBundle {
    /// An empty, completed bundle for `source`, with the current schema version.
    pub fn new(source: SourceManifest) -> Self {
        Self {
            schema_version: BUNDLE_SCHEMA.into(),
            status: BundleStatus::Completed,
            source,
            documents: vec![],
            tables: vec![],
            timelines: vec![],
            assets: vec![],
            products: vec![],
            derivations: vec![],
            diagnostics: vec![],
        }
    }
}

/// How a conversion ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BundleStatus {
    /// Everything requested was made.
    Completed,
    /// Some required products are missing.
    Partial,
    /// The conversion failed.
    Failed,
    /// The conversion was cancelled.
    Cancelled,
}

/// Facts about an input file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceManifest {
    /// Stable id of the source.
    pub source_id: String,
    /// Path of the file, if known.
    pub path: Option<String>,
    /// Media type of the file.
    pub media_type: String,
    /// SHA-256 hash of the file content.
    pub sha256: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Number of pages, if the format has pages.
    pub page_count: Option<u32>,
    /// Length in microseconds, for audio and video.
    pub duration_us: Option<i64>,
}

/// A text document made of blocks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    /// Stable id of the document.
    pub document_id: String,
    /// Document title, if known.
    pub title: Option<String>,
    /// Language code, if known.
    pub language: Option<String>,
    /// The blocks in reading order.
    pub blocks: Vec<Block>,
}

/// One piece of a document, such as a heading, paragraph or table reference.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    /// Stable id of the block.
    pub block_id: String,
    /// Id of the enclosing block, such as the section heading.
    pub parent_id: Option<String>,
    /// What kind of block this is.
    pub kind: BlockKind,
    /// How the text was obtained.
    pub evidence: EvidenceKind,
    /// The block text.
    pub text: String,
    /// Text of the nearest heading above the block.
    pub heading: Option<String>,
    /// Path of the headings above the block.
    pub section_path: Option<String>,
    /// True when the block should not be split into chunks.
    pub keep_together: bool,
    /// Where the block comes from in the source.
    pub spans: Vec<SourceSpan>,
    /// Assets used by the block, such as images.
    pub asset_ids: Vec<String>,
    /// The table this block refers to, if any.
    pub table_id: Option<String>,
}

/// The kinds of document blocks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BlockKind {
    /// A heading of the given level.
    Heading { level: u8 },
    /// A paragraph.
    Paragraph,
    /// A code block, with its language if known.
    Code { language: Option<String> },
    /// A list item; ordered or not, and its nesting depth.
    ListItem { ordered: bool, depth: u8 },
    /// A reference to a table.
    TableRef,
    /// An equation; display or inline.
    Equation { display: bool },
    /// A figure caption.
    FigureCaption,
    /// A piece of a transcript, with its speaker if known.
    TranscriptSegment { speaker: Option<String> },
    /// Text recognized by OCR.
    OcrRegion,
}

/// How a piece of text was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    /// Read directly from the source.
    Extracted,
    /// Recognized by OCR or a model.
    Recognized,
    /// Worked out from the structure of the source.
    Inferred,
    /// Written by the converter.
    Generated,
}

/// A place in the source file. Only the fields that apply to the format are set.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SourceSpan {
    /// Start and end byte offsets.
    pub byte_range: Option<[u64; 2]>,
    /// Start and end lines.
    pub line_range: Option<[u32; 2]>,
    /// Page number.
    pub page: Option<u32>,
    /// Slide number.
    pub slide: Option<u32>,
    /// Sheet name.
    pub sheet: Option<String>,
    /// Spreadsheet cell range, such as `A1:C4`.
    pub cell_range: Option<String>,
    /// Path of the XML element.
    pub xml_path: Option<String>,
    /// Start and end time in microseconds.
    pub time_us: Option<[i64; 2]>,
    /// Start and end in media time stamps.
    pub pts: Option<RationalSpan>,
    /// Area on the page.
    pub bbox: Option<BoundingBox>,
}

/// A time range in media time stamps, where one tick lasts `num / den` seconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RationalSpan {
    /// First time stamp.
    pub start: i64,
    /// Last time stamp.
    pub end: i64,
    /// Numerator of the tick length.
    pub num: i32,
    /// Denominator of the tick length.
    pub den: i32,
}

/// A rectangle on a page, with the page size.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoundingBox {
    /// Left edge.
    pub x0: f32,
    /// Top or bottom edge, as the source defines it.
    pub y0: f32,
    /// Right edge.
    pub x1: f32,
    /// The other vertical edge.
    pub y1: f32,
    /// Page width.
    pub page_width: f32,
    /// Page height.
    pub page_height: f32,
}

/// A table found in the source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Table {
    /// Stable id of the table.
    pub table_id: String,
    /// Table name.
    pub name: String,
    /// The columns.
    pub columns: Vec<ColumnDef>,
    /// Number of rows.
    pub row_count: u64,
    /// The first rows, for a quick look.
    pub preview_rows: Vec<Vec<CellValue>>,
    /// The CSV file with all rows, if written.
    pub csv_asset_id: Option<String>,
    /// Where the table comes from in the source.
    pub spans: Vec<SourceSpan>,
}

/// One table column.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnDef {
    /// Column name.
    pub name: String,
    /// Declared type of the values.
    pub data_type: String,
}

/// One table cell.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CellValue {
    /// The cell value as text, if any.
    pub raw: Option<String>,
    /// The spreadsheet formula, if any.
    pub formula: Option<String>,
}

/// The time structure of an audio or video source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timeline {
    /// Stable id of the timeline.
    pub timeline_id: String,
    /// Length in microseconds.
    pub duration_us: i64,
    /// Video shots.
    pub shots: Vec<Shot>,
    /// Transcript segments.
    pub transcript: Vec<TranscriptItem>,
}

/// One continuous video shot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shot {
    /// Stable id of the shot.
    pub shot_id: String,
    /// Start and end time in microseconds.
    pub time_us: [i64; 2],
    /// How strong the cut at the start of the shot is.
    pub cut_score: f32,
    /// Key frames saved for the shot.
    pub frame_asset_ids: Vec<String>,
    /// Transcript segments spoken during the shot.
    pub transcript_ids: Vec<String>,
}

/// One transcript segment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptItem {
    /// Stable id of the segment.
    pub segment_id: String,
    /// Start and end time in microseconds.
    pub time_us: [i64; 2],
    /// What was said.
    pub text: String,
    /// The document block holding the same text.
    pub block_id: String,
}

/// A file written by the conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetRef {
    /// Stable id of the asset.
    pub asset_id: String,
    /// What the file is for, such as `image` or `csv`.
    pub role: String,
    /// Media type of the file.
    pub media_type: String,
    /// Path relative to the output directory.
    pub rel_path: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// SHA-256 hash of the file content.
    pub sha256: String,
    /// Where the content comes from in the source.
    pub spans: Vec<SourceSpan>,
}

/// One kind of output the caller asked for, and whether it was made.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Product {
    /// Product kind, such as `markdown`.
    pub kind: String,
    /// True when the job fails without this product.
    pub required: bool,
    /// Whether the product was made.
    pub status: BundleStatus,
    /// Files that make up the product.
    pub asset_ids: Vec<String>,
    /// The capability profile used, if any.
    pub profile: Option<String>,
}

/// How a part of the output was made.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Derivation {
    /// Id of the conversion step.
    pub step_id: String,
    /// Name of the backend or tool.
    pub extractor_name: String,
    /// Version of the backend or tool.
    pub extractor_version: String,
    /// The model used, if any.
    pub model_id: Option<String>,
    /// Hash of the settings used.
    pub config_digest: String,
}

/// A warning or error raised during conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    /// Short machine-readable code.
    pub code: String,
    /// How serious it is, such as `warning` or `error`.
    pub severity: String,
    /// The stage that raised it.
    pub stage: String,
    /// Human-readable description.
    pub message: String,
    /// Where in the source it happened, if known.
    pub span: Option<SourceSpan>,
}
