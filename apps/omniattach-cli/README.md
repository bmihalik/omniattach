# omniattach-cli

Version 0.6.0. Machine-friendly CLI for local document and media conversion. The executable is named `omniattach`.

## Build

```sh
cargo build -p omniattach-cli --release
# Also compile optional external-tool adapters:
cargo build -p omniattach-cli --release --features full
```

The CLI always links the `omniattach` library. Default features add the document parsers: Office, PDF, EPUB, MOBI and experimental AZW3. External binaries are runtime requirements only for routes that invoke them. See [docs/DEVELOPMENT.md](../../docs/DEVELOPMENT.md).

## Commands

| Command | Purpose |
|---|---|
| capabilities | Registered routes and compiled support, without health probes |
| probe INPUT | Conservative signature/extension inspection, not conversion validation |
| xml-probe INPUT | Namespace-aware XML structure, without text/attribute values |
| plan INPUT | Advisory route selection; legacy permitted Office requests may probe LibreOffice |
| convert INPUT --output NEW_DIR | Convert, durably export and print the result |
| pdf-tables INPUT --page N | List table candidates on a PDF page (JSON) |
| pdf-table INPUT --page N --candidate K | Convert one candidate (JSON, or `--output-format markdown`) |
| pdf-tables-all INPUT [--pages A-B] [--no-join] | Convert every table, joining tables continued over page breaks and rows broken by them (JSON or Markdown); join rules via `--join-*`, `--split-rows`, `--join-config` |
| pdf-equations INPUT [--page N] [--inline] [--recognize-images] | Native-text equations as LaTeX (JSON, or `--output-format markdown`); image equations through a worker |

```sh
omniattach capabilities --pretty
omniattach probe book.azw3 --pretty
omniattach plan book.azw3 --goal markdown
omniattach convert book.azw3 --goal markdown --output book-export
omniattach convert book.mobi --goal markdown --output mobi-export
omniattach convert renamed.bin --format azw3 --output explicit-export
```

MOBI/AZW3 use the in-process documents route: no external flags or Calibre required. The reader handles PalmDOC and HUFF/CDIC text, record trailers and FDST flows; it recovers text, not full KF8 layout. Inspect document.json diagnostics and manifest warnings. See [docs/FORMATS.md](../../docs/FORMATS.md#ebooks-epub-mobi-azw3).

## Options

Global options go before the command: `--pretty`, `--external-backends`, and `--whisper-model MODEL` (a ggml file) or `--whisper-hub NAME` with `--language LANG` (default `auto`) to register the `whisper-cpp` route. `--whisper-hub` takes a pinned whisper.cpp model (`tiny`, `base`, `base.en`, `small`, `medium`, `large-v3`, `large-v3-turbo`, quantized `-q5_*`/`-q8_0` variants) from the Hugging Face cache (`--hub-cache DIR`, else `HF_HUB_CACHE` or the standard cache) and checks it against its pinned SHA-256. The CLI never downloads: a missing model gives `MODEL_UNAVAILABLE`/8 with the command that provisions it (the `provision-model` example). It needs the `models` Cargo feature, part of `full`.

`plan` and `convert` take `--goal` (default `extract`; also `markdown`, `tables`, `pdf-layout`, `pdf-scientific`, `ocr`, `transcribe`, `video-frames`, `media-probe`, `normalize` or `custom:NAME`), `--format` to override detection, `--route` to pick a route, `--options-json`/`--options-file` for route options (README [route options](../../README.md#route-options)), `--allow-external`, `--timeout-ms` (cooperative deadline), `--scratch-parent DIR` for temporary files, and the size caps `--max-input-bytes`, `--max-export-bytes` and `--max-export-files` (defaults 512 MiB, 512 MiB, 10,000). `convert` also takes `--output`, `--stdout manifest|text|none` and `--progress none|ndjson|text`. `probe` accepts `--max-input-bytes`; `xml-probe` accepts `--max-input-bytes`, `--max-depth`, `--max-paths`, `--max-attributes` and `--timeout-ms` (default 30,000). `omniattach COMMAND --help` lists every flag with its default.

## PDF elements

PDF conversion includes tables and equations by default (switch them off with the flags below); exported page images need `--goal custom:pdf-images`. The `pdf-*` commands inspect or convert single elements.

```sh
omniattach pdf-tables report.pdf --page 2 --pretty
omniattach pdf-table report.pdf --page 2 --candidate 1 --output-format markdown
omniattach pdf-table scan.pdf --page 1 --candidate 1 --ocr --output-format markdown
omniattach pdf-tables-all report.pdf --pages 6-18 --output-format markdown
omniattach pdf-equations paper.pdf --output-format markdown
omniattach convert report.pdf --goal custom:pdf-images --output report-images
```

PDF `convert`/`plan` include tables (Markdown tables, joined over page breaks), display equations (`$$ … \tag{n} $$`) and inline math (`$…$`) in place of their text; `--no-pdf-tables`, `--no-pdf-equations`, `--no-pdf-inline-math` and the `pdf-tables-all` join flags (`--no-join`, `--join-*`, `--split-rows`, `--join-config`) control this and become the `pdf_tables`, `pdf_equations`, `pdf_inline_math` and `pdf_table_join` route options. `--pdf-image-equations` (route option `pdf_image_equations`) also turns equation images into LaTeX with the formula worker of `OMNIATTACH_PDF_EQUATION_WORKER_CONFIG`; it needs a `backends` build, `--external-backends` and `--allow-external`. With `--options-json '{"ocr":true}'` scanned pages keep their tables as tables. `pdf-tables`/`pdf-table` write only to stdout and accept `--max-input-bytes` and `--max-output-bytes`. They find ruled grids, rule-only (booktabs), open-sided, clipped and rotated tables; a page where the strict detectors find nothing gives `layout` candidates (or none) instead of an error. `--ocr` reads scanned pages by running `pdftoppm` and `tesseract` from PATH (`--ocr-language`, default `eng`; `--ocr-dpi`, default 300; Cargo feature `table-ocr`, on by default); missing or failing tools give `TOOL_UNAVAILABLE`/8. `pdf-equations` rebuilds equations typeset as text (TeX, Word, browser PDFs) as LaTeX with their numbers, all pages or `--page N`, with the same size caps; no model is involved. Display equations are printed by default; `--inline` adds math inside sentences (with `display: false` and the line as `context`). Equation images are reported with empty `latex` and an `image_sequence`; `--recognize-images --worker-config worker.json` (or `OMNIATTACH_PDF_EQUATION_WORKER_CONFIG`) runs the configured formula worker once on all of them (Cargo feature `equation-worker`, on by default; failures give `TOOL_UNAVAILABLE`/8). The facade route `custom:pdf-equations` (a `backends` build with `OMNIATTACH_PDF_EQUATION_WORKER_CONFIG` set, `--external-backends`, `--allow-external`) recognizes the detected images with `--options-json '{}'` or hand-picked `block_ids`. Work limits are flags on `convert`, `plan`, `pdf-tables`, `pdf-table`, `pdf-tables-all` and `pdf-equations`: `--max-pdf-forms`, `--max-pdf-path-segments`, `--max-archive-entries`, `--max-archive-bytes`, `--max-xml-nodes`, `--max-blocks`, `--max-cells` (unset flags keep the library defaults; for routes they become the `limits` option). A document that hits one fails with `LIMIT_EXCEEDED`/6 naming the flag to raise. See [PDF elements](../../docs/PDF-ELEMENTS.md).

XML converts only with a record/column mapping: `convert data.xml --goal markdown --xml-mapping mapping.json` (an `XmlTableSpec` JSON object with `record_path`, optional `namespaces` and `columns` of `name`, `selector` and optional `repeated`; see `tests/data/measurements-mapping.json`). It becomes the `xml_table` route option. Legacy `.xls` workbooks convert in process like `.xlsx`.

## External conversion

```sh
omniattach --external-backends convert report.doc --allow-external --output report-export
```

`--external-backends` registers routes; `--allow-external` permits execution. Registration does not probe tools. Legacy DOC/RTF/PPT requests probe LibreOffice on demand and report `TOOL_UNAVAILABLE`/8 if it cannot run. Other backend failures use their existing mapping and are not all classified as tool-unavailable.

## Output contract

Default successful stdout is one compact JSON value plus newline; `--pretty` produces multi-line JSON. Conversion stdout is a result envelope, not the canonical document alone. The export contains manifest.json and declared artifacts; a Markdown request includes document.md and document.json. Output directories must be new, and their parent must exist.

`--stdout manifest` (default) prints the result envelope; `--stdout text` prints extracted plain text while still exporting; `--stdout none` suppresses success output. Errors are JSON on stderr. With `--progress ndjson`, stderr contains one JSON progress record per event and, if needed, a final error record. Converting events may carry a `step`: `{"kind":"part","unit":"page","done":3,"total":12}`, `{"kind":"phase","name":"pdf_elements"}`, `{"kind":"tool_started","tool":"tesseract"}` or `{"kind":"tool_finished","tool":"tesseract","elapsed_ms":310,"ok":true}`. `--progress text` prints the same events as lines such as `[   1.2s] documents: page 3/12`. Help/version use human-readable output.

Package versions do not imply a schema bump: result/error/probe schema identifiers retain their existing versions. Diagnostics can contain sensitive text or paths. Limits and cooperative cancellation are not an OS sandbox.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success/help/version |
| 1 | Conversion/output failure |
| 2 | Invalid arguments/configuration |
| 3 | I/O or invalid input |
| 4 | Unsupported build, route/format selection failure |
| 5 | External execution denied |
| 6 | Directly classified size/count limit |
| 8 | Required tool or model missing or failed (LibreOffice probe, table OCR, formula worker, `--whisper-hub` model) |
| 124 | Deadline |
| 130 | Cancellation |

Nested converter errors, including document-library errors, may map to CONVERSION_FAILED/1 rather than a specialized status.

## Development

```sh
cargo test -p omniattach-cli --test ebooks
cargo test -p omniattach-cli --features full
cargo clippy -p omniattach-cli --all-features --all-targets -- -D warnings
```

Release steps are in [docs/DEVELOPMENT.md](../../docs/DEVELOPMENT.md#releasing). Apache-2.0.
