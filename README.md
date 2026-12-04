# omniattach

Version 0.5.0. Local document and media conversion for Rust and LLM ingestion: in-process parsers, adapters for installed tools, and explicit routes with staged source identity, owned temporary bundles, diagnostics and durable exports. This text/semantic extraction is not a renderer and does not guarantee visual fidelity.

The repository holds one library crate and one application that uses it:

| Package | Path | Role |
|---|---|---|
| `omniattach` | `/` (`src/`, `tests/`, `docs/`, `model-specs/`) | The library: parsers (`documents`), tool adapters (`backends`), model store (`models`), routes and export |
| `omniattach-cli` | `apps/omniattach-cli` | Machine-friendly command line; the executable is `omniattach` |

Both are at version 0.5.0. `examples/` holds the library's Cargo examples, published with the crate (`cargo run -p omniattach --example NAME`). `tools/` holds development tools: Python corpus and evaluation scripts (`tables/`, `equations/`, `images/`), smoke tests (`smoke/`) and the standalone formula worker `lfe-formula-bobine/`; see [tools/README.md](tools/README.md).

## Quick start (CLI)

```sh
cargo build -p omniattach-cli
./target/debug/omniattach capabilities --pretty
./target/debug/omniattach plan notes.txt --goal markdown
./target/debug/omniattach convert notes.txt --goal markdown --output notes-export
./target/debug/omniattach convert book.azw3 --goal markdown --output book-export
```

Default CLI builds include document, PDF (tables, equations, inline math), EPUB, MOBI and experimental AZW3 extraction. The output directory must be new and its parent must exist. Markdown conversion exports `document.md`, `document.json` and `manifest.json`; stdout is a JSON result envelope. `--stdout text` emits extracted plain text while retaining the export. See the [CLI README](apps/omniattach-cli/README.md).

External tools need both registration and permission:

```sh
cargo build -p omniattach-cli --features full
./target/debug/omniattach --external-backends convert legacy.doc \
  --allow-external --output legacy-export
```

Legacy DOC/RTF/PPT requests probe LibreOffice on demand; a failed probe returns `TOOL_UNAVAILABLE`/8 before conversion staging. Registration and capabilities do not probe tools.

## Library features

| Feature | Module | Purpose |
|---|---|---|
| Default: none | crate root | Portable text/Markdown routes, routing, policy, bundles, export |
| `documents` | `omniattach::documents` | In-process parsers: Office, ODF, EPUB, MOBI, AZW3, PDF (tables, equations, images), HTML, CSV, JSON, XML |
| `backends` | `omniattach::backends` | Adapters for installed tools: Poppler, Tesseract, LibreOffice, FFmpeg, whisper.cpp, MinerU, Marker, formula workers |
| `models` | `omniattach::model_store` | Model downloads from Hugging Face (implies `backends`) |
| `full` | all | `documents` + `backends` + `models` |

Enabling a feature compiles its code; routes are still registered explicitly with the builder. The `documents` module never starts a process or uses the network (a `module_boundaries` test checks this).

```toml
[dependencies]
omniattach = { version = "0.5.0", features = ["documents"] }
```

```rust,no_run
use omniattach::{ConversionRequest, Context, Goal, OmniAttach};
fn main() -> omniattach::Result<()> {
    let engine = OmniAttach::builder().portable().documents().build()?;
    let bundle = engine.convert(
        &ConversionRequest::new("book.azw3", Goal::Markdown),
        &Context::default(),
    )?;
    bundle.export("new-book-export")?;
    Ok(())
}
```

This example requires the `documents` feature. Without it, use `OmniAttach::new()` for portable text/Markdown conversion. To call the parsers directly, use `omniattach::documents::extract` or the `Pdf` handle; see [docs/FORMATS.md](docs/FORMATS.md#api).

## Builder

The builder starts empty. Each method adds a group of routes and returns the builder; `build()` makes the routes and reports every error (a duplicate id, a missing worker) in one place.

| Method | Feature | Routes |
|---|---|---|
| `portable()` | none | `portable-text`: exact plain text and Markdown |
| `register(route, converter)` | none | Your own route |
| `documents()` | documents | `documents`: Office, ODF, ebooks, PDF, HTML, CSV, JSON, XML |
| `pdf_images()` | documents | `pdf-images`: Markdown with exported page images |
| `external_tools()` | backends | Poppler, Tesseract, FFmpeg, ffprobe, LibreOffice |
| `whisper_cpp(model, language)` | backends | `whisper-cpp` transcription; `model` may come from the Hugging Face cache (`model_store::whisper_cpp_spec`) |
| `mineru(backend)`, `marker(backend)` | backends | Model-based PDF layout |
| `legacy_office()` | documents + backends | `.doc`, `.rtf`, `.ppt` through LibreOffice |
| `pdf_equations()` | documents + backends | `pdf-equations`; needs `formula_worker` |

Two settings apply to all built-in routes, in any order: `runner(runner)` runs external tools through your runner (tests, sandboxes), and `formula_worker(config)` sets the equation image worker used by `documents` (the `pdf_image_equations` option) and `pdf_equations`.

Routes declare formats, goals and execution kind. Ambiguity is an error; insertion order does not select a winner. Explicit routes must match the request and policy. No fallback is attempted after conversion failure unless you call `convert_with_fallback` ([docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#fallback)). Capabilities describe registered contracts, not installed-tool health. Planning is advisory; conversion stages and checks actual input bytes.

## Route options

The `documents` route accepts these `ConversionRequest::with_options` keys (other routes reject them):

| Key | Type | Meaning |
|---|---|---|
| `ocr`, `ocr_language`, `ocr_dpi` | bool, string, 72..=1200 | OCR pages without text (`backends` feature; Tesseract) |
| `dehyphenate_max_tokens` | 0..=64 | Line-end de-hyphenation ([docs/FORMATS.md](docs/FORMATS.md#line-end-de-hyphenation)) |
| `pdf_tables`, `pdf_equations`, `pdf_inline_math` | bool | PDF elements in conversion (on by default) |
| `pdf_image_equations` | bool | Recognize equation images with the formula worker |
| `pdf_table_join` | object | `PdfTableJoin` rules for tables over page breaks |
| `xml_table` | object | `XmlTableSpec` record/column mapping (required for XML) |
| `limits` | object | Overrides of the policy's work limits (not `input_bytes`, `artifact_bytes`, `artifact_count`) |

## Progress

`Context::with_progress(observer)` receives `ProgressEvent`s: staging, converting, completed or failed, and inside the converting stage a `step`. Steps report parts read with their total (PDF pages, slides, sheets, EPUB chapters, MOBI/AZW3 records), phases (`pdf_elements`: tables and equations) and every external tool run (`tool_started`, `tool_finished` with duration and result). That covers OCR, LibreOffice, whisper.cpp, MinerU, Marker and formula workers. `NdjsonProgress` and `TextProgress` write the events to stderr. Model downloads report their own `ModelProgressEvent`s ([docs/EXTERNAL-TOOLS.md](docs/EXTERNAL-TOOLS.md#progress)). Tools report only their start and end, not progress while running.

## Limits, errors and runtime

One `Limits` struct serves the job policy (`Context::policy.limits`), the parsers (`documents::Options::limits`) and the tool adapters. Defaults: 512 MiB input and output, 10,000 output files, 256 MiB unpacked archives and work bounds for ordinary documents. One `Error` type covers routing, parsing, external tools and fallback.

External routes require both registration and explicit permission (`Context::with_external(true)`). No process starts merely because a backend is registered, and no converters or models are downloaded automatically. Deadlines and cancellation are cooperative. Keep a bundle alive while using temporary artifact paths, or export it to a new directory; exported manifests and declared artifact paths are the durable interface. Limits are not an OS sandbox: use isolated, resource-limited workers for hostile inputs.

## Ebooks and PDF

MOBI/AZW3 run in process without external permission. The reader handles uncompressed, PalmDOC and HUFF/CDIC text, record trailers and validated FDST primary-flow selection. DRM is rejected. AZW3 does not reconstruct KF8 skeletons/fragments, images, styling or navigation; inspect diagnostics.

PDF extraction keeps content-stream order and page provenance, builds lines and paragraphs from glyph positions, reads real-valued TJ adjustments as word gaps and joins line-end hyphenation. Tables (ruled, layout, rotated, scanned via OCR, joined over page breaks) and equations (native text as LaTeX, or images through a formula worker) are included in conversion; see [docs/PDF-ELEMENTS.md](docs/PDF-ELEMENTS.md). This is not full geometric layout reconstruction.

## Documentation

| Document | Contents |
|---|---|
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Layers, facade, routing and fallback, tool adapters, CLI |
| [docs/FORMATS.md](docs/FORMATS.md) | Parsers and formats, ebooks, PDF text, de-hyphenation, document model |
| [docs/PDF-ELEMENTS.md](docs/PDF-ELEMENTS.md) | PDF tables, equations and images |
| [docs/EXTERNAL-TOOLS.md](docs/EXTERNAL-TOOLS.md) | External tool adapters, command contracts, MinerU/Marker, model provisioning |
| [docs/SECURITY.md](docs/SECURITY.md) | Security and fidelity boundary |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) | Build, features, checks, tests and releasing |
| [docs/CHANGELOG.md](docs/CHANGELOG.md) | Changes and migration notes |
| [apps/omniattach-cli/README.md](apps/omniattach-cli/README.md) | CLI usage |
| [tools/README.md](tools/README.md) | Corpus, evaluation and smoke-test tools |

Apache-2.0; dependencies, external tools and models retain their own licenses.
