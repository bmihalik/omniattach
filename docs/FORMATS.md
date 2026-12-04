# Document formats

The `documents` feature (`omniattach::documents`): local extraction into typed blocks, tables, diagnostics and source metadata for LLM ingestion. Markdown, text, JSON and CSV are projections of the canonical `Document`; they are not visual renderings of the original. The module never starts a process or uses the network (a `module_boundaries` test checks this). PDF tables, equations and images are described in [PDF-ELEMENTS.md](PDF-ELEMENTS.md).

## Formats

| Input | Scope |
|---|---|
| Text/source/Markdown/HTML/CSV/TSV/JSON | Text, code, semantic blocks and supported tables |
| XML | Explicit namespace-aware record/column mapping, not automatic schema inference |
| DOCX/PPTX/ODF/workbooks (XLSX, XLS, ODS) | Package/document parsing; format-specific diagnostics describe losses |
| PDF | Page text, bookmark headings, tables and equations (on by default), supported embedded images; see [PDF-ELEMENTS.md](PDF-ELEMENTS.md) |
| EPUB | Spine-ordered text/table extraction |
| MOBI | DRM-free uncompressed, PalmDOC and HUFF/CDIC text projection |
| AZW3 | Experimental KF8 primary-flow HTML projection |

```toml
[dependencies]
omniattach = { version = "0.6.0", features = ["documents"] }
```

## API

```rust,no_run
use omniattach::documents::{extract, Options};
fn main() -> omniattach::Result<()> {
    let doc = extract("notes.md", &Options::default())?;
    println!("{}", doc.to_markdown());
    for diagnostic in &doc.diagnostics {
        eprintln!("{}: {}", diagnostic.code, diagnostic.message);
    }
    Ok(())
}
```

Use `extract_bytes` for named byte buffers and `extract_as` with an explicit `omniattach::Format` for renamed input (`documents::supports(format)` tells which formats the parsers read). XML needs a mapping in `Options::xml_table`. For PDF tables, equations, images and raw elements, read the file with `read_file` and use the `Pdf` handle: `Pdf::new(name, &bytes, &options)` then `inspect()`, `table_candidates(page)`, `table(page, candidate)`, `tables(pages, &join)`, `equations(page)`, `document_with_images()` or `document_with_equations(...)`. `extract` and `extract_bytes` take the format from the file name (`Format::from_name`); each parser validates the content. Unsupported formats or disabled features return errors, without silently switching to another backend.

`Options::progress` (a `StepObserver`) receives the parts read: PDF pages, PPTX slides, workbook sheets, EPUB chapters and MOBI/AZW3 records, plus the `pdf_elements` phase.

Document::to_json retains the canonical model, Document::to_text renders text and table rows, and Table::to_csv exports one table. The library does not write sidecars; callers or the CLI choose exports.

CLI: `omniattach convert INPUT --goal markdown --output NEW_DIR` uses the same API through the `documents` route; `--format` overrides detection for renamed or extensionless input, and `--stdout text` prints the plain text while still exporting.

## XML, provenance and limits

XML requires explicit record/column selectors with namespaces and an explicit repeated-value policy. It is not full XPath. Missing versus empty values, significant numeric strings and CSV null markers need caller policy; see `XmlTableSpec`, `examples/xml-mapping.json` and `tests/data/measurements-mapping.json`.

Source identity includes original name, byte length and SHA-256. IDs are extraction-local identifiers, not stable cache keys. Page/slide/row/column locations are one-based where available; decoded byte spans are zero-based and half-open. Do not interpret decoded spans as original compressed offsets or invent page positions for ebooks. Heading semantics are preserved only where the extractor recovers them; visual styling alone is not a guarantee of heading classification.

Limits bound input, declared expansion and selected model sizes, not hard RSS/CPU/disk use. Third-party parser internals may allocate before model checks. Use resource-limited isolated workers for hostile inputs. See [SECURITY.md](SECURITY.md).

## Ebooks (EPUB, MOBI, AZW3)

EPUB is read through its spine. MOBI and experimental AZW3 run in process; no LibreOffice, Calibre, external-backend registration or external permission is required.

```sh
omniattach probe book.azw3 --pretty
omniattach convert book.azw3 --goal markdown --output book-export
omniattach convert book.mobi --goal markdown --output mobi-export
omniattach convert renamed.bin --format azw3 --goal markdown --output renamed-export
cargo run -p omniattach --features documents --example azw3-extract -- book.azw3 json
```

MOBI/AZW3 detection is extension-hinted, not complete Palm database identification; probe and plan do not parse the ebook. DRM/encrypted files and malformed containers fail with `INVALID_INPUT`/3 in the CLI. The facade forwards document diagnostics into its warnings and stores the document JSON as an artifact.

### Compression, trailers and flows

Uncompressed, PalmDOC and HUFF/CDIC text are supported with checked record/dictionary references and bounded output, recursion and work. Supported backwards-length trailers and the overlap suffix are removed before decompression. Encryption is rejected. UTF-8/Windows-1252 decoding does not replace invalid characters.

KF8 multiple-flow headers reference FDST using record-zero offsets 0xC0/0xC4. The reader validates signature, count, table bounds and contiguous ordered ranges. The complete flow range must cover the decoded buffer and end at the declared text length (record 0, offset 4): KindleGen and Calibre write the total of all flows there, not the length of flow zero (Gutenberg `pg11-images-kf8.azw3`: declared 239,888, flow zero 234,555). Only flow zero is projected as HTML. AZW3_SECONDARY_FLOWS_SKIPPED records omitted flow counts and bytes. This is metadata-directed selection, not arbitrary truncation. Without an applicable reference, strict decoded-length equality remains in force.

### Scope

The goal is reliable text, useful structure and provenance rather than reader-identical rendering. Full KF8 skeleton/fragment reconstruction and hybrid boundary handling are not implemented. Reading order and completeness are not guaranteed for every book. Navigation, link targets, images, fonts and CSS are not reconstructed. Primary-flow extraction can work well for some books without proving generic compatibility. No heading is guaranteed solely because a paragraph looks prominent in a reader.

Original name, SHA-256 and byte length remain source identity. Model offsets must not be interpreted as original compressed-record positions. Resource budgets are not an OS sandbox; isolate hostile input. Converter diagnostics are forwarded by the facade and retained in document.json.

## PDF text

Text is rebuilt into lines and paragraphs from glyph positions in content-stream order. Real-valued TJ adjustments are read as word gaps (small kerning is not a space), page-edge furniture is removed and line-end hyphenation is joined (`dehyphenate_max_tokens`, see [Line-end de-hyphenation](#line-end-de-hyphenation)). It is not full layout reconstruction: no column sorting or vertical writing. Original input bytes and SHA-256 remain unchanged.

Bookmarks are emitted as headings before page text; named destinations are not fully resolved. A `PdfOcrPage` (words with boxes, which also keeps scanned tables) or plain-text `PdfOcr` callback may recognize pages without text; the parsers do not launch an OCR binary themselves. The facade supplies a Tesseract callback when the `ocr` route option is set. Supported embedded JPEG/JP2 assets are retained; other encodings may be skipped with diagnostics.

PDF elements (tables, equations, inline math, images, inspection) and their switches (`pdf_tables`, `pdf_equations`, `pdf_inline_math`, `pdf_formula`, `pdf_table_join`) are described in [PDF-ELEMENTS.md](PDF-ELEMENTS.md).

## Line-end de-hyphenation

The library applies one pass at the end of extract_as to Paragraph, ListItem and Quote text, including OCR. Options::dehyphenate_max_tokens defaults to 6; 0 disables. Headings, code, tables, source identity, spans and IDs are unchanged. Cross-page PDF paragraphs retain their first source page. Text, Markdown, canonical payloads and document.json reflect the same transformed blocks.

Public API: omniattach::documents::dehyphenate::dehyphenate_text(text, max_tokens) returns (String, Stats { joined, skipped_long }). This helper protects fenced code and pipe-table rows; structured prose uses block kinds instead.

A letter followed by -, U+00AD or U+2010 at LF line end joins a lowercase continuation. Its first word and trailing punctuation move up; the rest stays on its line. Dashes, digit/uppercase continuations and blank-line boundaries remain. Chained joins are supported. Token estimates are ceil(word characters / 4) for ASCII and / 3 otherwise, matching the supplied reference rather than a model tokenizer. Over-budget candidates stay unchanged. DEHYPHENATED reports joined/skipped-long counts only when nonzero and enabled. Original spans are provenance, not rewritten-text offsets.

With the `documents` route:

```rust,ignore
ConversionRequest::new("book.pdf", Goal::Markdown)
    .with_options(serde_json::json!({"dehyphenate_max_tokens": 6}));
```

Document options accept only integer JSON values 0..=64; null options or omission select the default. A null/string/bool/floating-point field is invalid. The setting is independent of OCR; `ocr_language` and `ocr_dpi` keep their own rules.

```sh
omniattach convert book.pdf --goal markdown --dehyphenate-max-tokens 6 --output new-export
omniattach convert book.pdf --goal markdown --dehyphenate-max-tokens 0 --output raw-export
omniattach convert book.pdf --options-json '{"dehyphenate_max_tokens":6}' --output json-export
```

The CLI flag is available on plan/convert, merges with other JSON/file options and rejects a duplicate dehyphenate_max_tokens key even if the values agree. Omission does not inject a new option into unrelated routes.

Automatic processing is limited to the structured documents route. External-backend outputs (including MinerU, transcription and custom converters) and portable-text routes are not postprocessed here; adapters/callers can explicitly use the text helper. Plain-text library extraction emits separate blocks per source line, so the per-block pass cannot join those blocks. OCR text is joined only where it has line breaks: a plain-text PdfOcr callback must supply them, while the page-layout callback (PdfOcrPage, used by the facade's Tesseract path) rebuilds lines from word boxes. No second pass runs on rendered Markdown.

PDF line-fidelity tests disable the pass; separate tests cover default-on cross-page joining, OCR, the reference text helper, structured blocks, the facade option parser and the CLI flag.

## Document model

```mermaid
flowchart LR
    Input[Path or bytes] --> Route[Extension route or explicit Format]
    Route --> Guard[Input and package boundaries]
    Guard --> Text[Text / Markdown / HTML / CSV / XML]
    Guard --> Office[Optional OOXML / ODF / EPUB]
    Guard --> PDF[Optional PDF text]
    Text --> Canonical[Document / Block / Table / SourceSpan]
    Office --> Canonical
    PDF --> Canonical
    Canonical --> MD[Markdown]
    Canonical --> JSON[Canonical JSON]
    Canonical --> Plain[Plain text]
    Canonical --> CSV[CSV per selected table]
```

```mermaid
classDiagram
    Document *-- Source
    Document *-- Block
    Document *-- Table
    Document *-- Diagnostic
    Block *-- SourceSpan
    Block --> BlockKind
    Table *-- Cell
    Cell --> CellValue
    Cell *-- SourceSpan
    Document : schema_version
    Document : extractor
    Source : sha256
    Block : parent_id
    Block : section_path
    Cell : raw
    Cell : formula
```

The document model lives in this module; the facade wraps it in its own manifest. The module does not use an async engine, subprocess registry or asset store dependency.

`Document` is authoritative. Rendering never reparses Markdown to recover source positions. In particular, a table block references a canonical `Table`, rather than embedding a CSV/Markdown representation. Rendered text is a semantic projection, not a source-preserving roundtrip.

The public serializable model is early-stage. Extraction-local IDs, enum variants and the schema (`omniattach-documents/0.1`; `0.2` for the image-aware PDF projection) should be versioned by downstream stores. `extractor` records this crate version, not a complete transitive backend/build fingerprint; downstream caches must include their lockfile/build/options identity.

No implicit language/model inference, confidence score, generated summary or enrichment is attached. Everything is parser extraction; diagnostics describe limitations.
