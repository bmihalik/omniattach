# Development

## Layout

| Path | Contents |
|---|---|
| `Cargo.toml` | Workspace and the `omniattach` package |
| `src/`, `tests/`, `model-specs/` | The library, its integration tests and model specs |
| `apps/omniattach-cli/` | The CLI application (`omniattach-cli`, binary `omniattach`) |
| `examples/` | Library examples, published with the crate (`cargo run -p omniattach --example NAME`) |
| `docs/` | This documentation and the [changelog](CHANGELOG.md) |
| `tools/` | Python corpus/evaluation tools, smoke tests and the formula worker ([tools/README.md](../tools/README.md)) |

### Examples

Run with `cargo run -p omniattach --features FEATURE --example NAME -- ARGS` (no `--features` for the feature-free ones).

| Example | Feature | Arguments | Shows |
|---|---|---|---|
| `convert` | none | `INPUT [NEW_DIR]` | Default facade routes, manifest and export |
| `custom` | none | `INPUT.txt` | Your own converter registered as a route |
| `documents-convert` | documents | `INPUT [markdown\|text\|json\|csv] [MAPPING.json]` | The parsers directly |
| `azw3-extract` | documents | `INPUT [json\|markdown\|text]` | AZW3 (KF8) ebook extraction |
| `xml_table` | documents | none | XML with the bundled `xml-mapping.json` mapping, as CSV |
| `pdf-inspect` | documents | `[--names] INPUT.pdf` | PDF inspection report or element names |
| `pdf-table` | documents | `INPUT.pdf PAGE X0,X1,… Y0,Y1,…` | A hand-chosen table grid (detector development) |
| `pdf-equations` | documents | `FILE.pdf [PAGE]` | Native display equations as LaTeX |
| `pdf-images` | documents | `INPUT.pdf NEW_DIR` | Markdown with exported PDF images |
| `backends-convert` | backends | `BACKEND INPUT [NEW_DIR]` | One tool backend: poppler, ocr, office-pdf, audio, frames, probe |
| `external` | backends | `ROUTE INPUT NEW_DIR` | A built-in tool route through the facade |
| `transcribe` | backends | `INPUT MODEL [LANGUAGE] [NEW_DIR]` | whisper.cpp transcription |
| `custom_markdown` | backends | `WRAPPER INPUT` | A Markdown-printing command as a custom backend |
| `layout_pdf` | backends | `mineru-sdk\|mineru-legacy\|marker INPUT NEW_DIR [PROGRAM]` | MinerU or Marker through the facade |
| `provision-model` | models | `CACHE [--inspect\|--download --allow-network] [--whisper NAME]` | Hugging Face model provisioning with progress (TexTeller by default, or a whisper.cpp model) |

## Toolchain and build

Use current stable Rust with edition-2024 support. This guide does not certify a workspace-wide minimum Rust version: source features and dependency versions may require a newer compiler than the edition baseline.

```sh
rustup update stable
rustup component add rustfmt clippy
rustc --version
cargo --version
```

Dependencies are not vendored; initial builds need registry access or an existing cache. External converters are runtime prerequisites, not Rust build prerequisites.

```sh
git clone https://github.com/bmihalik/omniattach.git
cd omniattach
cargo build -p omniattach-cli
cargo build -p omniattach-cli --release --features full
```

Default CLI features enable document, PDF, EPUB, MOBI and experimental AZW3 routes. `full` also registers the external tool routes (`--external-backends`) and reads cached whisper.cpp models (`--whisper-hub`). Binaries are under `target/debug` or `target/release`.

## Features

| Package | Feature | Meaning |
|---|---|---|
| CLI | documents | Document routes including ebooks and PDF elements, default |
| CLI | table-ocr | `pdf-tables --ocr` / `pdf-table --ocr` through Tesseract, default |
| CLI | equation-worker | `pdf-equations --recognize-images` formula worker, default |
| CLI | backends | External tool routes (`--external-backends`) |
| CLI | models | `--whisper-hub`: pinned whisper.cpp models from the Hugging Face cache |
| CLI | full | documents + backends + models |
| Library | documents | All parsers: Office, ODF, EPUB, MOBI, AZW3, PDF, HTML, CSV, JSON, XML |
| Library | backends | Adapters for installed tools |
| Library | models | Hugging Face model store (implies backends) |
| Library | full | documents + backends + models |

Feature compilation and runtime route registration are separate; library callers register routes explicitly.

## Checks

After version or dependency changes, let Cargo refresh `Cargo.lock` and review its diff; do not edit it by hand. CI runs:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
for f in "" documents backends models; do
  cargo clippy -p omniattach --no-default-features --features "$f" --all-targets -- -D warnings
done
cargo clippy -p omniattach-cli --no-default-features --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace --all-features
cargo doc --workspace --all-features --no-deps
```

`cargo test --workspace --all-features` also compiles the Rust examples in README.md and the `docs/` guides as doctests. Two more workflows run separately: **Models** (`model_store` and `model_progress` tests, the provisioning example) and **PDF elements** (the Python unit tests in `tools/{tables,equations,images}`, the generated equation corpus against `lfe_equation_corpus`, and a compile check of `tools/lfe-formula-bobine`).

## Tests

```sh
cargo test -p omniattach                            # portable routes only
cargo test -p omniattach --features documents       # parsers
cargo test -p omniattach --features backends        # tool adapters
cargo test -p omniattach --all-features             # everything
cargo test -p omniattach-cli                        # CLI, default features
cargo test -p omniattach-cli --all-features         # CLI with external routes
cargo test -p omniattach-cli --no-default-features  # CLI with the portable route only
```

Each library test file is gated by the feature it needs. `module_boundaries` checks that the `documents` module has no process, network or backend code.

### Library

Coverage includes explicit, ambiguous and unknown route selection, builder errors (duplicate ids, a missing formula worker), policy gating, fallback chains, source hashes, private staging, concurrent jobs, UTF-8/UTF-16/BOM handling, strict encoding failures, text and Markdown preservation, size and count limits, traversal and symlink rejection, declared-only export, cleanup, cancellation and deadlines, progress events, document payloads and two-step pipelines.

Backend bridge, layout, OCR and equation route tests use fake runners; they do not start real tools. Tests marked `#[ignore]` need installed tools or sample files (see below).

Tests build most fixtures in code (minimal ZIP packages, PDFs written with lopdf
or raw objects); the few committed files are in `tests/data` (XML mapping sample,
a legacy `.xls`) and `tests/fixtures` (a hex-encoded JPEG).

Opt-in `#[ignore]` suites read local data from environment variables:

| Test | Variable | Data |
|---|---|---|
| `pdf::handoff_pdfs_match_poppler_words_and_source_lines` | `OMNIATTACH_PDF_LINES_DIR` | Local PDFs compared with `pdftotext` |
| `lfe_equation_corpus` | `OMNIATTACH_EQUATION_CORPUS` | Corpus from `tools/equations/fixtures.py` |
| `pdf_native_equations` | `OMNIATTACH_EQUATION_SAMPLES` | Folder with `arxiv-1706.03762.pdf`, `arxiv-2006.11239.pdf`, `arxiv-1312.6114.pdf`, `arxiv-1412.6980.pdf`, `arxiv-hep-th-9711200.pdf`, `wiki-maxwell.pdf`, and `image-equations.pdf` from `tools/equations/image_equations.py build` |
| `pdf_tables::samples` | `OMNIATTACH_FILLED_TABLE_SAMPLE`, `OMNIATTACH_OPEN_ROWS_SAMPLE`, `OMNIATTACH_TABLE_SAMPLES` (folder) | Private real table PDFs (ruled, booktabs, rotated, shaded, scanned) |

Run them with `-- --ignored`. See [PDF-ELEMENTS.md](PDF-ELEMENTS.md) for the PDF
element tools. Synthetic fixtures are regression checks, not a measure of
real-world accuracy.

### Tool adapters

```sh
# Native smoke tests: need ffmpeg, ffprobe, pdftotext and LibreOffice on PATH.
cargo test -p omniattach --features backends --test native_tools -- --ignored --test-threads=1
```

The default run uses injected runners and real local Unix programs; the five
native-tool tests are ignored unless asked for.

Native smoke coverage:

1. FFmpeg normalizes a generated stereo 44.1 kHz tone; FFprobe confirms mono 16 kHz PCM s16le.
2. Scene-cut extraction of generated black/white video returns frame times 0 and 1000 ms.
3. Interval extraction returns 0, 500, 1000 ms under a three-frame cap and reports the cap diagnostic.
4. Poppler extracts text from a generated two-page PDF and preserves a blank second page.
5. LibreOffice Impress converts a generated flat OpenDocument presentation to PDF in a private profile; Poppler confirms the text survives.

Generated media/PDF documents here are deterministic **test fixtures**, not measurements or corpus benchmarks. They establish command/data plumbing, not general conversion accuracy. Writer conversion (RTF, DOC) has no native smoke test.

Contract tests use injected runners for LibreOffice expected-output failure/success, whisper.cpp model/argv/JSON handling, Tesseract language/TSV handling and custom Markdown/transcript/file results. These are not actual OCR or ASR inference runs. No speech or OCR accuracy is measured, and Marker, MinerU and faster-whisper are not run.

Process tests execute real local Unix programs to check argument literalness, dual-stream capture, failures/missing tools, pipe-byte caps, cancellation before/during execution, timeout with inherited pipes, descendant cleanup, strict UTF-8 and environment overrides. Shell is used **only as an explicitly selected test program**, not by production adapter command construction.

Artifact tests verify private lifetime/cleanup, source staging, export without source leakage, input/individual/total output limits, relative path enforcement, symlink rejection, final size validation and route-level permission checks. This is regression coverage, not proof of hostile input isolation.

### CLI

Coverage includes commands, help and version, compact and pretty JSON, stderr
errors, output modes, option limits and forwarding, destination refusal, path
characters, route configuration validation, inspection size caps, XML
namespaces, aliases and rebinding, repeated-per-parent counts, entity and DTD
rejection, malformed input, illegal characters, budgets, deadlines,
cancellation, error-only output, the PDF table and equation commands, ebooks,
dehyphenation and the legacy Office routes. Engine test doubles exercise CLI
forwarding and export responses; external tools are faked.

The table OCR test in `pdf_table_commands.rs` is ignored by default; it needs
`OMNIATTACH_TABLE_SAMPLES`, `pdftoppm` and `tesseract`.

### Real files and tools

```sh
./target/debug/omniattach probe book.azw3 --pretty
./target/debug/omniattach convert book.azw3 --goal markdown --output new-book-export
OMNIATTACH_SPACING_PDF=/path/to/regression.pdf \
  cargo test -p omniattach --features documents --test pdf_spacing \
  supplied_timeline_pdf_recovers_the_reported_phrase -- --ignored
OMNIATTACH_SCANNED_PDF=/path/to/scan.pdf OMNIATTACH_EXPECTED_OCR_TEXT=word \
  cargo test -p omniattach --features full --test pdf_ocr_route -- --ignored
```

Install only the tools the selected routes need: LibreOffice, Poppler (`pdftotext`/`pdftoppm`), Tesseract and language data, FFmpeg/FFprobe, or a configured whisper.cpp executable and model. `tools/smoke/test_pdf_ocr.sh` also uses ImageMagick and a PDF-creation tool such as img2pdf; `tools/smoke/smoke-net.sh` downloads public samples. A plan is not proof that conversion will succeed, and passing tests do not establish real-tool quality.

## Releasing

Two packages are published with the same version: `omniattach` (repository root) and `omniattach-cli` (`apps/omniattach-cli`). The CLI's `omniattach` dependency `version` must match the library release. Schema identifiers are versioned separately and are not bumped automatically. Record changes in [CHANGELOG.md](CHANGELOG.md).

1. Bump both `version` fields and the CLI's dependency requirement, let Cargo refresh `Cargo.lock`, and run the checks above with `--locked`.
2. Review the package contents (the library excludes `apps/`, `tools/` and `.github/`) and do a dry run:

   ```sh
   cargo package -p omniattach --list
   cargo package -p omniattach-cli --list
   cargo publish --dry-run --workspace
   ```

3. Check registry ownership and that the version is not yet published, then publish in dependency order (never republish a version or use `--no-verify`):

   ```sh
   cargo publish -p omniattach
   cargo publish -p omniattach-cli
   ```

4. Verify outside the checkout, then tag the release:

   ```sh
   cargo install omniattach-cli --version X.Y.Z
   omniattach --version
   omniattach capabilities --pretty
   ```

Keep registry tokens out of source and logs (`cargo login` or a securely supplied credential).
