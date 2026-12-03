# Architecture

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

The document model lives in this crate; the facade wraps it in its own manifest. The crate does not invent an async engine, subprocess registry or asset store dependency.

`Document` is authoritative. Rendering never reparses Markdown to recover source positions. In particular, a table block references a canonical `Table`, rather than embedding a CSV/Markdown representation. Rendered text is a semantic projection, not a source-preserving roundtrip.

The public serializable model is early-stage. Extraction-local IDs, enum variants and the schema (`omniattach-documents/0.1`; `0.2` for the image-aware PDF projection) should be versioned by downstream stores. `extractor` records this crate version, not a complete transitive backend/build fingerprint; downstream caches must include their lockfile/build/options identity.

No implicit language/model inference, confidence score, generated summary or enrichment is attached. Everything is parser extraction; diagnostics describe limitations.
