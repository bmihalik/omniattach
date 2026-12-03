# omniattach

Version 0.5.0. Local document and media conversion for Rust and LLM ingestion: in-process parsers, adapters for installed tools, and explicit routes with staged source identity, owned temporary bundles, diagnostics and durable exports. The command-line application is `omniattach-cli` (binary `omniattach`).

## Features

| Feature | Module | Purpose |
|---|---|---|
| Default: none | crate root | Portable text/Markdown routes, routing, policy, bundles, export |
| `documents` | `omniattach::documents` | In-process parsers: Office, ODF, EPUB, MOBI, AZW3, PDF (tables, equations, images), HTML, CSV, JSON, XML |
| `backends` | `omniattach::backends` | Adapters for installed tools: Poppler, Tesseract, LibreOffice, FFmpeg, whisper.cpp, MinerU, Marker, formula workers |
| `models` | `omniattach::model_store` | Model downloads from Hugging Face (implies `backends`) |
| `full` | all | `documents` + `backends` + `models` |

Enabling a feature compiles its code; routes are still registered explicitly with the builder. The `documents` module never starts a process or uses the network.

```toml
[dependencies]
omniattach = { version = "0.5.0", features = ["documents"] }
```

## Document conversion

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

This example requires the `documents` feature. Without it, use `OmniAttach::new()` for portable text/Markdown conversion. To call the parsers directly, use `omniattach::documents::extract` or the `Pdf` handle; see [docs/DOCUMENTS.md](docs/DOCUMENTS.md).

## Builder

The builder starts empty. Each method adds a group of routes and returns the builder; `build()` makes the routes and reports every error (a duplicate id, a missing worker) in one place.

| Method | Feature | Routes |
|---|---|---|
| `portable()` | none | `portable-text`: exact plain text and Markdown |
| `register(route, converter)` | none | Your own route |
| `documents()` | documents | `documents`: Office, ODF, ebooks, PDF, HTML, CSV, JSON, XML |
| `pdf_images()` | documents | `pdf-images`: Markdown with exported page images |
| `external_tools()` | backends | Poppler, Tesseract, FFmpeg, ffprobe, LibreOffice |
| `whisper_cpp(model, language)` | backends | `whisper-cpp` transcription |
| `mineru(backend)`, `marker(backend)` | backends | Model-based PDF layout |
| `legacy_office()` | documents + backends | `.doc`, `.rtf`, `.ppt` through LibreOffice |
| `pdf_equations()` | documents + backends | `pdf-equations`; needs `formula_worker` |

Two settings apply to all built-in routes, in any order: `runner(runner)` runs external tools through your runner (tests, sandboxes), and `formula_worker(config)` sets the equation image worker used by `documents` (the `pdf_image_equations` option) and `pdf_equations`.

Routes declare formats, goals and execution kind. Ambiguity is an error; insertion order does not select a winner. Explicit routes must match the request and policy. No fallback is attempted after conversion failure unless you call `convert_with_fallback` ([docs/FALLBACK.md](docs/FALLBACK.md)). Capabilities describe registered contracts, not installed-tool health. Planning is advisory; conversion stages and checks actual input bytes.

## Route options

The `documents` route accepts these `ConversionRequest::with_options` keys (other routes reject them):

| Key | Type | Meaning |
|---|---|---|
| `ocr`, `ocr_language`, `ocr_dpi` | bool, string, 72..=1200 | OCR pages without text (`backends` feature; Tesseract) |
| `dehyphenate_max_tokens` | 0..=64 | Line-end de-hyphenation ([docs/DEHYPHENATION.md](docs/DEHYPHENATION.md)) |
| `pdf_tables`, `pdf_equations`, `pdf_inline_math` | bool | PDF elements in conversion (on by default) |
| `pdf_image_equations` | bool | Recognize equation images with the formula worker |
| `pdf_table_join` | object | `PdfTableJoin` rules for tables over page breaks |
| `xml_table` | object | `XmlTableSpec` record/column mapping (required for XML) |
| `limits` | object | Overrides of the policy's work limits (not `input_bytes`, `artifact_bytes`, `artifact_count`) |

## Limits and errors

One `Limits` struct serves the job policy (`Context::policy.limits`), the parsers (`documents::Options::limits`) and the tool adapters. Defaults: 512 MiB input and output, 10,000 output files, 256 MiB unpacked archives and work bounds for ordinary documents. One `Error` type covers routing, parsing, external tools and fallback; `documents::Error` and `backends::Error` are the same type.

## Runtime and export

External routes require both registration and explicit permission (`Context::with_external(true)`). No process starts merely because a backend is registered. An external declaration is not a hostile-code sandbox. Deadlines and cancellation are cooperative; arbitrary in-process work and filesystem operations cannot be forcibly interrupted.

Keep a bundle alive while using temporary artifact paths, or export it to a new directory. Exported manifests and declared artifact paths are the durable interface. Export is not a hard transactional filesystem guarantee. Input/export budgets are not live disk quotas or process memory limits; use OS isolation for untrusted input.

## Documentation

- [docs/DOCUMENTS.md](docs/DOCUMENTS.md): parsers, formats, document model.
- [docs/PDF-ELEMENTS.md](docs/PDF-ELEMENTS.md): PDF tables, equations, inline math and images.
- [docs/AZW3.md](docs/AZW3.md), [docs/DEHYPHENATION.md](docs/DEHYPHENATION.md), [docs/RAGDBMAN.md](docs/RAGDBMAN.md).
- [docs/BACKENDS.md](docs/BACKENDS.md), [docs/TOOL-CONTRACTS.md](docs/TOOL-CONTRACTS.md), [docs/LAYOUT_BACKENDS.md](docs/LAYOUT_BACKENDS.md): external tools.
- [MODEL_PROVISIONING.md](MODEL_PROVISIONING.md): model store.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/FALLBACK.md](docs/FALLBACK.md), [docs/SECURITY.md](docs/SECURITY.md), [docs/TESTING.md](docs/TESTING.md).

```sh
cargo test -p omniattach
cargo test -p omniattach --all-features
cargo clippy -p omniattach --all-features --all-targets -- -D warnings
```

Apache-2.0; dependencies, external tools and models retain their own licenses.
