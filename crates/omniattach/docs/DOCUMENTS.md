# Document parsers (`omniattach::documents`)

The `documents` feature. Local document extraction into typed blocks, tables, diagnostics and source metadata for LLM ingestion. Markdown, text, JSON and CSV are projections of the canonical Document; they are not visual renderings of the original. The module never starts a process or uses the network (a `module_boundaries` test checks this).

## Formats

| Input | Scope |
|---|---|
| Text/source/Markdown/HTML/CSV/TSV/JSON | Text, code, semantic blocks and supported tables |
| XML | Explicit namespace-aware record/column mapping, not automatic schema inference |
| DOCX/PPTX/ODF/workbooks (XLSX, XLS, ODS) | Package/document parsing; format-specific diagnostics describe losses |
| PDF | Page text, bookmark headings, tables and equations (on by default), supported embedded images; see PDF-ELEMENTS.md |
| EPUB | Spine-ordered text/table extraction |
| MOBI | DRM-free uncompressed, PalmDOC and HUFF/CDIC text projection |
| AZW3 | Experimental KF8 primary-flow HTML projection |

```toml
[dependencies]
omniattach = { version = "0.5.0", features = ["documents"] }
```

## API

```rust,no_run
use omniattach::documents::{extract, Options};
fn main() -> omniattach::documents::Result<()> {
    let doc = extract("notes.md", &Options::default())?;
    println!("{}", doc.to_markdown());
    for diagnostic in &doc.diagnostics {
        eprintln!("{}: {}", diagnostic.code, diagnostic.message);
    }
    Ok(())
}
```

Use `extract_bytes` for named byte buffers and `extract_as` with an explicit `Format` for renamed input. XML needs a mapping in `Options::xml_table`. For PDF tables, equations, images and raw elements, read the file with `read_file` and use the `Pdf` handle: `Pdf::new(name, &bytes, &options)` then `inspect()`, `table_candidates(page)`, `table(page, candidate)`, `tables(pages, &join)`, `equations(page)`, `document_with_images()` or `document_with_equations(...)`. detect_format uses filename extensions; individual adapters validate content. Unsupported formats or disabled features return errors, without silently switching to another backend.

Document::to_json retains the canonical model, Document::to_text renders text and table rows, and Table::to_csv exports one table. The library does not write sidecars; callers or the CLI choose exports.

## Ebooks

MOBI/AZW3 readers validate record tables, reject encryption, strip supported extra-data/overlap trailers and bound decompression. HUFF/CDIC decoding checks dictionary indices, recursion and work. KF8 uses a referenced FDST table to validate the whole decoded stream and select the primary flow; secondary-flow omission is diagnosed.

This is not full KF8 reconstruction: skeletons/fragments, hybrid boundaries, navigation, images, fonts, CSS and link targets are not reconstructed. Successful extraction does not guarantee completeness or reading order for every book. See [AZW3.md](AZW3.md) and the [main CLI ebook guide](../../../apps/omniattach-cli/docs/EBOOKS.md). MOBI decoding is implemented locally with bounded decompression; no third-party MOBI crate is used.

## PDF

Text is rebuilt into lines and paragraphs from glyph positions in content-stream order. Real-valued TJ adjustments are read as word gaps (small kerning is not a space), page-edge furniture is removed and line-end hyphenation is joined (`dehyphenate_max_tokens`, see DEHYPHENATION.md). It is not full layout reconstruction: no column sorting or vertical writing. Original input bytes and SHA-256 remain unchanged.

Bookmarks are emitted as headings before page text; named destinations are not fully resolved. A `PdfOcrPage` (words with boxes, which also keeps scanned tables) or plain-text `PdfOcr` callback may recognize pages without text; the document crate does not itself launch an OCR binary. The facade supplies a Tesseract callback when the `ocr` route option is set. Supported embedded JPEG/JP2 assets are retained; other encodings may be skipped with diagnostics.

PDF elements (tables, equations, inline math, images, inspection) and their switches (`pdf_tables`, `pdf_equations`, `pdf_inline_math`, `pdf_formula`, `pdf_table_join`) are described in [docs/PDF-ELEMENTS.md](PDF-ELEMENTS.md).

## XML, provenance and limits

XML requires explicit record/column selectors with namespaces and an explicit repeated-value policy. It is not full XPath. Missing versus empty values, significant numeric strings and CSV null markers need caller policy; consult the XML API and examples/xml-mapping.json.

Source identity includes original name, byte length and SHA-256. IDs are extraction-local identifiers, not stable cache keys. Page/slide/row/column locations are one-based where available; decoded byte spans are zero-based and half-open. Do not interpret decoded spans as original compressed offsets or invent page positions for ebooks. Heading semantics are preserved only where the extractor recovers them; visual styling alone is not a guarantee of heading classification.

Limits bound input, declared expansion and selected model sizes, not hard RSS/CPU/disk use. Third-party parser internals may allocate before model checks. Use resource-limited isolated workers for hostile inputs. See SECURITY.md.

## Build and examples

```sh
cargo test -p omniattach --features documents
cargo run -p omniattach --features documents --example documents-convert -- book.azw3 markdown
cargo run -p omniattach --features documents --example azw3-extract -- book.azw3 json
```

Fixture tests and limited real-book comparisons are not universal compatibility certification. `Limits` struct literals need `..Limits::default()`. Serialized schema identifiers keep their versions. No models, converter binaries, automatic downloads, DRM removal, embeddings or async scheduler are included.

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
