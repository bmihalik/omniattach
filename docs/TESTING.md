# Testing

Run from the repository root:

```sh
cargo test -p omniattach                          # portable routes only
cargo test -p omniattach --features documents     # parsers
cargo test -p omniattach --features backends      # tool adapters
cargo test -p omniattach --all-features           # everything
cargo clippy -p omniattach --all-features --all-targets -- -D warnings
```

Each test file is gated by the feature it needs. `module_boundaries` checks that the
`documents` module has no process, network or backend code.

Coverage includes explicit, ambiguous and unknown route selection, builder errors (duplicate ids, a missing formula worker), policy gating, fallback chains, source hashes, private staging, concurrent jobs, UTF-8/UTF-16/BOM handling, strict encoding failures, text and Markdown preservation, size and count limits, traversal and symlink rejection, declared-only export, cleanup, cancellation and deadlines, progress events, document payloads and two-step pipelines.

Backend bridge, layout, OCR and equation route tests use fake runners; they do not start real tools. Tests marked `#[ignore]` need installed tools or sample files (see the repository BUILD.md).

## Document parsers

Tests build most fixtures in code (minimal ZIP packages, PDFs written with lopdf
or raw objects); the few committed files are in `tests/data` (XML mapping sample,
a legacy `.xls`) and `tests/fixtures` (a hex-encoded JPEG).

Opt-in `#[ignore]` suites read local data from environment variables:

| Test | Variable | Data |
|---|---|---|
| `pdf::handoff_pdfs_match_poppler_words_and_source_lines` | `OMNIATTACH_PDF_LINES_DIR` | Local PDFs compared with `pdftotext` |
| `lfe_equation_corpus` | `OMNIATTACH_EQUATION_CORPUS` | Corpus from `scripts/equations/fixtures.py` |
| `pdf_native_equations` | `OMNIATTACH_EQUATION_SAMPLES` | Folder with `arxiv-1706.03762.pdf`, `arxiv-2006.11239.pdf`, `arxiv-1312.6114.pdf`, `arxiv-1412.6980.pdf`, `arxiv-hep-th-9711200.pdf`, `wiki-maxwell.pdf`, and `image-equations.pdf` from `scripts/equations/image_equations.py build` |
| `pdf_tables::samples` | `OMNIATTACH_FILLED_TABLE_SAMPLE`, `OMNIATTACH_OPEN_ROWS_SAMPLE`, `OMNIATTACH_TABLE_SAMPLES` (folder) | Private real table PDFs (ruled, booktabs, rotated, shaded, scanned) |

Run them with `-- --ignored`. See [PDF-ELEMENTS.md](PDF-ELEMENTS.md) for the PDF
element tools. Synthetic fixtures are regression checks, not a measure of
real-world accuracy.

## External tools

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

Artifact tests verify private lifetime/cleanup, source staging, export without source leakage, input/individual/total output limits, relative path enforcement, symlink rejection, final size validation, registry duplicate handling and explicit selection. This is regression coverage, not proof of hostile input isolation.
