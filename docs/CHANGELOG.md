# Changelog

## 0.6.0 - progress steps and cached whisper.cpp models

- Conversion progress steps: `ProgressEvent.step` (`ProgressStep::{Part, Phase, ToolStarted, ToolFinished}`, `PartUnit`) reports PDF pages, slides, sheets, EPUB chapters and MOBI/AZW3 records read, the `pdf_elements` phase, and every external tool run of a route (OCR, LibreOffice, whisper.cpp, MinerU, Marker, formula worker). Parsers report through `documents::Options::progress` (`StepObserver`); converters through `JobContext::step`. `TextProgress` writes readable lines. CLI `--progress text`.
- whisper.cpp models from the Hugging Face cache: `model_store::{whisper_cpp_spec, whisper_cpp_models}` (pinned commit and SHA-256 per ggml file, `model-specs/whisper-cpp.json`) and `InstalledModel::whisper_cpp_model`. CLI `--whisper-hub NAME` and `--hub-cache DIR` (feature `models`, in `full`; offline only, `MODEL_UNAVAILABLE`/8 when missing); `capabilities.build.models` reports the feature.
- The `provision-equation-model` example is `provision-model` and takes `--whisper NAME`.

## 0.5.0 - one library crate

### One crate

- `omniattach-documents` and `omniattach-backends` are merged into `omniattach` as the modules `omniattach::documents` and `omniattach::backends`. The paths `omniattach::documents::…` and `omniattach::backends::…` keep working; `omniattach_documents::X` becomes `omniattach::documents::X` and `omniattach_backends::X` becomes `omniattach::backends::X`. The library and the CLI share one version.
- Features: `documents` (all parsers; the old `office`, `pdf`, `epub`, `mobi`, `azw3` and `ebooks` features are gone), `backends` (installed tools), `models` (Hugging Face model store, which used to be part of `backends`) and `full`. The facade's and CLI's `workspace` feature is renamed `full`.
- One `Error` for the whole crate: the `Error::Document` and `Error::Backend` wrappers are gone and their variants (`Parse`, `MappingRequired`, `UnsupportedFormat`, `Spawn`, `ProcessFailed`, `Timeout`, `UnknownBackend`, `Unsupported`, …) are crate-level; `documents::Error` and `backends::Error` are the same type. `FeatureDisabled` is removed. The CLI maps parser input errors (such as a malformed or DRM-protected ebook) to `INVALID_INPUT`/3 instead of `CONVERSION_FAILED`/1.
- One `Limits` for policy, parsers and tools: `Policy::{max_input_bytes, max_export_bytes, max_export_files}` become `Policy::limits.{input_bytes, artifact_bytes, artifact_count}`; `input_bytes` is a `u64` and defaults to 512 MiB everywhere (the parsers used 64 MiB). The `limits` route option overrides only the fields it names and rejects the three policy fields. CLI `pdf-*` commands honor `--max-input-bytes` directly (they were capped at 64 MiB).
- Renamed: examples `documents-convert` and `backends-convert`; tests `layout_commands` (tool commands) and `pdf_equations_route` (facade route). A `module_boundaries` test keeps the documents module free of process, network and backend code.
- Layout: the library is the repository root package (`src/`, `tests/`, `examples/`, `docs/`, `model-specs/`); the `crates/` folder is gone. The CLI stays in `apps/omniattach-cli`. `MODEL_PROVISIONING.md` moved to `docs/`, and the library README is merged into the root README.
- Layout: examples are in the standard root `examples/` folder and ship with the crate (`cargo run -p omniattach --example NAME`); the CLI's Python sample is `apps/omniattach-cli/examples/python_client.py`; `scripts/` moved under `tools/` (`tools/{tables,equations,images}` for Python, `tools/smoke` for the shell smoke tests, next to `tools/lfe-formula-bobine`).
- Docs: the 20 Markdown guides are consolidated into seven files under `docs/`: `ARCHITECTURE.md` (now with fallback and CLI architecture), `FORMATS.md` (was `DOCUMENTS.md`, plus `AZW3.md`, `DEHYPHENATION.md` and the CLI ebook guide), `PDF-ELEMENTS.md`, `EXTERNAL-TOOLS.md` (was `BACKENDS.md`, plus `TOOL-CONTRACTS.md`, `LAYOUT_BACKENDS.md` and `MODEL_PROVISIONING.md`), `SECURITY.md` (library and CLI), `DEVELOPMENT.md` (was `BUILD.md`, `TESTING.md`, the CLI testing guide and an updated `PUBLISHING.md`) and this changelog (moved from the root). `RAGDBMAN.md` is removed and `apps/omniattach-cli/docs/` is gone.
- `Document.extractor` and the PDF naming plan's generator read `omniattach/<version>`; schema identifiers (`omniattach-documents/0.1`, `omniattach-backends/0.1`, …) are unchanged.

### API simplification (breaking)

- Removed the unused `omniattach-core` crate (its contracts duplicated the facade and backend models), the facade `core` feature, and the two standalone verification harnesses.
- One path per shared type, at the crate root: `Error`, `Result`, `Limits` and `CancellationToken` are no longer re-exported from `documents` or `backends` (use `omniattach::Error`, ...). The two `CancellationToken` definitions are one type.
- One `Format`: `documents::Format` and `documents::detect_format` are gone; the parsers take `omniattach::Format` (new `Code` variant; `Xlsx`, `Xls` and `Ods` replace `Workbook`, so `Document.format` reads `xlsx`/`xls`/`ods`). `Format::from_name` replaces `detect_format`, `documents::supports(format)` lists what the parsers read, and the code/text extension tables of the facade, the parsers and the CLI `probe` are merged (`probe` now uses `detect_prefix`, which also recognizes legacy OLE files).
- `Format` and `Goal` implement `FromStr` (`json-lines`, `pdf-layout`, `custom:NAME`); the CLI uses them instead of its own name tables, and its `EngineRequest` carries a typed `Goal`/`Format` and the `Limits` field names (`input_bytes`, `artifact_bytes`, `artifact_count`).
- Removed `backends::Registry`, `backends::Capability`, `Backend::capability` and `Error::UnknownBackend`: the facade is the only router; register a backend with `ExternalAdapter`. Removed `DocumentAdapter`: closures already implement `Converter`.
- `backends::Manifest` is `BackendManifest`, so it no longer clashes with the facade `Manifest`.
- `InstalledModel::equation_worker_config_json` is `InstalledModel::formula_worker_config` and returns a validated `FormulaWorkerConfig` (now `Serialize`); it no longer needs the `documents` feature.
- CLI: the `facade` feature is gone; `omniattach` is a required dependency. `capabilities.build` no longer has a `facade` field.
- Internal layout: the route modules (`portable`, `documents`, `pdf_images`, `pdf_equations`, `external`, `layout`) are under `src/routes/`, and model progress is `src/model_store/progress.rs`.
- Facade builder: route methods return the builder and `build()` returns `Result<OmniAttach>`, so every registration error surfaces in one place. Methods are named after their routes: `portable`, `documents`, `pdf_images`, `pdf_equations`, `external_tools`, `whisper_cpp`, `legacy_office`, `mineru`, `marker`, `register`. The `with_*`/`*_runner` pairs are gone: `runner(runner)` applies to every built-in route, and `formula_worker(config)` serves both the `documents` route and `pdf_equations`. `ExternalAdapter::new(backend, runner)` takes its runner.
- Facade names: `FacadeContext` → `Context`, `FacadeManifest` → `Manifest`, `FacadeBundle` → `Bundle`, `Route::described` → `Route::with_description`. Removed `ConversionRequest::path()` (the field is public), the `EquationWorkerConfig`/`EquationWorkerArtifact` aliases (use `backends::FormulaWorkerConfig`/`FormulaWorkerArtifact`) and the public `pdf_equations_adapter` and `model_progress` modules (progress types are in `model_store`).
- Documents: one `Pdf` handle (`Pdf::new(name, &bytes, &options)`) replaces the path/bytes function pairs: `inspect`, `table_candidates`, `table`, `tables`, `ocr_table_candidates`, `ocr_table`, `equations`, `document`, `document_with_images`, `document_with_equations`. `read_file(path, &options)` reads within the input limit. `extract_xml_table` is removed; set `Options::xml_table`. `Error::LimitExceeded` is now `Error::Limit`, as in the facade and backends.
- Backends: the job workspace is exported as `JobWorkspace` directly (no rename alias).
- Layout: the CLI moved from `crates/omniattach-cli` to `apps/omniattach-cli`; libraries stay in `crates/`. The package name, binary and `cargo install omniattach-cli` are unchanged.
- PDF: the `PDF_TEXT_ONLY` diagnostic states the de-hyphenation setting and both OCR callbacks itself; the de-hyphenation pass no longer rewrites that message.
- Documentation brought in line with the code (features, versions, route options, exit codes, publish order); stale "not run here" notes removed and `MODEL_PROGRESS.md` merged into `MODEL_PROVISIONING.md`.

### Office, ODF, ebook and spreadsheet conversion

- Content that was lost or corrupted:
  - AZW3/KF8: the FDST check compared the declared text length (record 0, offset 4) with the first flow. KindleGen and Calibre write the end of the last flow there, so every real Gutenberg AZW3 was rejected. The primary flow is now read when the flows end at the declared length.
  - KF8 content in a `.mobi` file is read as AZW3 instead of failing. A record offset past the end of the file reports a truncated download.
  - PPTX shapes inside `mc:AlternateContent` (PowerPoint wraps text boxes with equations this way) are read from their `mc:Choice`, once. They were dropped before.
  - DOCX horizontally merged cells (`w:gridSpan`) keep their columns: the spanned columns follow as empty cells instead of shifting the rest of the row left. DOCX text boxes no longer repeat their VML fallback copy.
- Headers:
  - DOCX, PPTX, ODT and ODP tables use their first row as the header (`has_header: true`) when a body row follows; the old `column_N` names remain only for one-row tables.
  - XLSX, XLS and ODS sheets do the same when the first row holds distinct, non-empty text cells; otherwise columns keep their letters.
- Equations as LaTeX (new `math` module shared with the PDF equation tables):
  - DOCX and PPTX OMML (`m:oMath`, `m:oMathPara`; fractions, scripts, radicals, n-ary operators, delimiters, functions, accents, matrices, equation arrays).
  - ODT/ODP formula objects (`Formula-N/content.xml` MathML).
  - EPUB/HTML MathML, taking the TeX annotation when present, which removes the doubled "E=mc2E = mc^2" text. Pandoc/MathJax `span.math` with `\(…\)`, `\[…\]` or `$$…$$` is read too.
  - Inline math becomes `Block.math` spans (`$…$` in Markdown). A paragraph that is only a display formula becomes an `Equation` block (`$$…$$`).
- Structure:
  - MOBI 6 (KindleGen) paragraphs whose text is all in `<font size>` 4 or larger are headings (7 and 6 → level 1, 5 → 2, 4 → 3). Moby-Dick: 0 → 149 headings.
  - DOCX list markers leave the item text (they stay in `source.path`), so Markdown no longer prints "1. 1. First". Nested items link to their enclosing item through `parent_id`, and Markdown indents them; consecutive items form one tight list.
  - ODT lists are numbered or bulleted from their `text:list-style`.
  - ODT notes are no longer folded into their paragraph ("Footnote here.1The footnote text."). The note body is its own paragraph with `source.path` `footnote:<id>`.
  - A paragraph's `parent_id` is its heading (or none); it no longer inherits a list item's parent.
- Routes:
  - `.xls` converts in process through calamine (`documents` route), with no LibreOffice step.
  - XML converts with the new `xml_table` route option (an `XmlTableSpec` object; `namespaces` and `repeated` are optional, unknown fields are rejected) or CLI `convert`/`plan --xml-mapping FILE`. Example: `crates/omniattach-documents/tests/data/measurements-mapping.json`.
  - `capabilities` reports the `documents`, `table_ocr` and `equation_worker` build features next to `facade` and `external_adapter`, and the documents route lists `xls`.
- Breaking: `Block.text` changes for DOCX list items (no marker) and for documents with equations; Office table `columns` are the header cells. `XmlTableSpec`/`XmlColumn` deserialization rejects unknown fields.

### PDF conversion: inline math, image equations, OCR tables, form tables

- Inline math: PDF paragraphs carry `Block.math` (`InlineMath { start, end, latex }`, byte ranges of `Block.text`, omitted from JSON when empty). Markdown writes `$latex$` there and escapes the rest of such paragraphs, `$` as `\$`; `to_text` and `Block.text` are unchanged. De-hyphenation keeps the ranges on their text. `Options::pdf_inline_math` (on), route option `pdf_inline_math`, CLI `--no-pdf-inline-math`. DDPM: 206 inline items; the 12 table samples: 8.
- Image equations: `Options::pdf_formula` (`PdfFormula`, a batch callback over `PdfFormulaImage` PNG/JPEG bytes) recognizes the detected display images during conversion; recognized ones become `Equation` blocks where the image was drawn, with their number. Facade: `OmniAttachBuilder::formula_worker(config).documents()` and route option `pdf_image_equations` (needs external execution); CLI `convert --pdf-image-equations` with `OMNIATTACH_PDF_EQUATION_WORKER_CONFIG`. `image-equations.pdf`: 20 of 20 with TexTeller.
- OCR pages: `Options::pdf_ocr_page` (`PdfOcrPage`, returns `pdf_tables::ocr::PdfTableOcrPage`) takes precedence over `pdf_ocr`; lines follow the word boxes and `ocr_layout` tables become `Table` blocks with `source.path: "ocr"`. The facade's `ocr: true` uses it (`pdftoppm -gray` plus Tesseract on `GrayRaster::for_ocr`). `PdfTableConversion::plain_cells()` added.
- Tables: Form XObjects without curves, diagonal lines, images or nested forms are read as page content by table discovery. Rectangular clips are no longer capped at 128 (the cap is `pdf_path_segments`), which made pages 2–7 of the WHO situation report fail; vertical rule pieces at one x add up, so section rows no longer cut column rules; between rules, shared whitespace still splits columns when most lines have text on both sides. WHO report: 0 → 2 tables (7×36, and 5×68 over two pages); Attention p9 splits PPL/BLEU/params into 3 columns; Word AIP template gains its 3-column table; DDIM table 1 loses its empty first column (the η label joins the S column). No other change on the 618-page corpus.
- Breaking: `Block` has a new `math` field (struct literals need it); `Options` has new fields (`pdf_inline_math`, `pdf_formula`, `pdf_ocr_page`).

### PDF conversion with tables and equations

- `extract` / `convert --goal markdown` on PDFs now include tables and display equations in place of their text, by default. The document is inspected once; the lines built from a table's or equation's text runs are replaced by a `Table` block (header row, joined over page breaks, "(continued)" captions dropped; two or more columns and rows) or a new `BlockKind::Equation { number }` block with LaTeX text (Markdown `$$ … \tag{n} $$`). Inline math, image equations and OCR pages stayed as before (see above for their later integration).
- `Options` gains `pdf_tables`, `pdf_equations` (both on) and `pdf_table_join`; `PdfTableJoin`, `JoinBetween`, `SplitRows` move to the crate root (still re-exported from `pdf_tables`). Route options `pdf_tables`, `pdf_equations`, `pdf_table_join` (PDF input only); CLI `convert`/`plan` flags `--no-pdf-tables`, `--no-pdf-equations` and the join flags of `pdf-tables-all`.
- `PdfTable::plain_cells()` gives unescaped cell text. Table discovery over many pages reuses one parsed document instead of reloading it per page.
- Samples: DDPM converts with all 26 numbered equations tagged in order and its results tables as tables; the healthbig table over two pages and the rotated 13-page table are one table each with no repeated text. On the comparison corpus no text is lost (IRS 1040: 3 of 1,626 words differ through cell joining). Release-build conversion of DDPM: 1.5 s → 2.2 s.
- Breaking: `BlockKind` has a new `Equation` variant; `Options` struct literals need `..Options::default()`. `capabilities` now lists `pdf-tables-all`.

## 0.4.0 - PDF elements

Documents, facade and CLI 0.4.0; backends 0.2.0; core keeps 0.1.0. Adds opt-in PDF table, equation and image extraction (see `crates/omniattach-documents/docs/PDF-ELEMENTS.md`). This entry does not assert publication.

Breaking for library users (pre-1.0 minor bump):

- `Limits` has new fields (`pdf_form_invocations`, `pdf_path_segments`); struct literals need `..Limits::default()`.
- Removed exports `pdf_tables::{Run, convert}` and the `pdf-ruled-table` example; table candidates and grids gain fields (`detector`, `cell_spans`, `rotation`, `text_assignment`).
- Inspection text runs gain optional `font` and `text_rotation`; facade document limit errors are `LIMIT_EXCEEDED`/6 instead of `CONVERSION_FAILED`.
- The CLI default features add `table-ocr` and `equation-worker`.

### Multi-page tables: split rows and join settings

- A row broken by the page break is merged back into one row (`split_rows_merged`): the halves fill different columns, or the continuation leaves the identity column (leftmost column every other row fills) empty. On 02-healthbig, "HealthPROMISE" (name on page 2, country and description on page 3) is one row again; the 13-page cyberbullying table gets no false merges.
- `PdfTableJoin` (Serialize/Deserialize, `deny_unknown_fields`) replaces the `join: bool` argument of `extract_pdf_tables(_bytes)`: `enabled`, `column_tolerance`, `between` (`furniture`/`any`), `furniture_lines`, `furniture_gap`, `markers`, `split_rows` (`auto`/`always`/`never`). CLI `pdf-tables-all` flags `--join-column-tolerance`, `--join-between`, `--join-furniture-lines`, `--join-furniture-gap`, `--join-marker` (repeatable), `--split-rows`, and `--join-config FILE`. Schema `omniattach/pdf-table-set/0.2` echoes the settings as `join`.

### Multi-page tables

- New `pdf_tables::{extract_pdf_tables, extract_pdf_tables_bytes}` and CLI `pdf-tables-all INPUT [--pages A-B] [--no-join] [--output-format json|markdown]`: every table of a page range as one `PdfTableSet` (schema `omniattach/pdf-table-set/0.1`). A table continued on the next page (only running headers, page numbers or "continued" captions between; same rotation, columns within 5% of the width) is joined into one table with `parts` and `end_page`, and a repeated header row is dropped. On the samples: an open-rows table over pages 2-3, a rotated 13-page table (pages 6-18, 12 repeated headers dropped) and a 3-page layout table are each one table; two different tables on consecutive pages stay apart. Per-page `pdf-tables`/`pdf-table` output is unchanged on the 618-page corpus.

### Configurable limits and multi-page equations

- `Limits` gains `pdf_form_invocations` and `pdf_path_segments` (both 10,000, the old shared `archive_entries` value), is `Serialize`/`Deserialize` (any subset of fields), and is accepted as the `limits` option of document, `custom:pdf-images` and `custom:pdf-equations` routes. CLI flags `--max-pdf-forms`, `--max-pdf-path-segments`, `--max-archive-entries`, `--max-archive-bytes`, `--max-xml-nodes`, `--max-blocks`, `--max-cells` on `convert`, `plan`, `pdf-tables`, `pdf-table` and `pdf-equations`. Limit errors name the limit and flag; document limits through the facade now give `LIMIT_EXCEEDED`/6 instead of `CONVERSION_FAILED`. 1503.03585 converts with `--max-pdf-forms 20000`.
- Page-broken displays: chains over any number of pages (a display filling a page body carries on), and rows whose relations share a column join even without an operator at the break.
- `native_vs_source.py`: takes the largest `.tex` with `\begin{document}` (e-prints ship templates) and passes extra `pdf-equations` arguments after `--`.

### PDF equations: page breaks and robustness

- A display that continues on the next page (nothing but a running header or page number between, at most one numbered part, break at a relation or operator) becomes one `aligned` equation with `end_page`.
- A number TeX sets on the line below a too-long row is attached to it (DDPM (22): 25 → 26 of 26 found, mean 0.956 → 0.995).
- Codes that a ToUnicode map leaves as U+FFFD in Computer Modern fonts (CMEX integrals, big delimiters) fall back to the TeX tables. Pages with too many drawn rules no longer fail the scan (warning instead); a panic when limits stand before their operator is fixed. Both seen on Neural ODE (1806.07366). Tables are unchanged on the 618-page corpus.
- `native_vs_source.py` splits rows only at top-level `\\` (nested `cases` shifted the numbering); new reference scores for Neural ODE, DDIM and the VAE tutorial.

### PDF equations: inline math, structures, multi-line and image equations

- Native scan schema `omniattach/pdf-native-equations/0.2`: equations gain `display`, `context` (inline) and `image_sequence` (image equations). Inline math inside prose lines is extracted (math fonts, symbols, text-font scripts; a prose-font run only contributes the math before its first and after its last word); CLI `pdf-equations --inline`, displays only by default.
- `\underbrace`/`\overbrace` from TeX's two-rule braces, `cases` blocks after a tall `{`, delimiters that hang below the axis, and radicands capped at the nearest rule. Unnumbered rows of a multi-line display join their numbered row as one `aligned` block; tight long proofs are split at aligned relations.
- Image equations: standalone images shaped like display equations are reported as candidates with their `(n)` number. CLI `pdf-equations --recognize-images [--worker-config PATH]` runs the formula worker once on them (feature `equation-worker`); `custom:pdf-equations` recognizes the detected candidates when `block_ids` is omitted. The worker call (config, artifact hashes, request, result validation) moved to `omniattach_backends::formula_worker` and is shared by both; `EquationWorkerConfig` remains as an alias.
- Scores against the arXiv sources: DDPM mean 0.936 → 0.956 (22 → 25 at ≥ 0.9), VAE 0.929 → 0.970 (20 → 22). The TexTeller worker was run locally on 20 real TeX equation images (`scripts/equations/image_equations.py`): all detected and numbered, mean 0.980. Tables are unchanged on the 618-page comparison corpus.

### PDF equations: native-text extraction

- New `pdf_equations::{find_pdf_equations, find_pdf_equations_bytes}` and CLI `pdf-equations INPUT [--page N] [--output-format json|markdown]`: display equations typeset as text are found (prose vs. math lines, fraction bars, equation numbers) and rebuilt as LaTeX (fractions, roots, limits, accents, scripts, Greek, math alphabets). Schema `omniattach/pdf-native-equations/0.1`. Tested on arXiv papers against their LaTeX sources (Attention, DDPM, VAE; Adam, hep-th/9711200 by eye) and Wikipedia's browser-rendered Maxwell's equations through ignored, environment-driven tests.
- Inspection: simple TeX fonts without ToUnicode (CMMI, CMSY, CMEX, CMR, ...) are decoded with the OT1/OML/OMS/OMX encodings instead of as Latin text, and text runs gain an optional `font` (BaseFont without subset prefix).
- Rules for equations also come from Form XObjects and image-mask rules (dvips/Ghostscript). Table discovery is unchanged (identical output on the 618-page comparison corpus).

### PDF tables: layout, rotated and scanned tables

- New `layout` detector, used when the strict ruled-grid detectors decline a page or find nothing: rules from any painting style (stroked, thin fills, shaded cell/row edges, multi-cell fill paths), clips and images tolerated, columns from vertical rules or shared whitespace, rows from rules and text lines, captions dropped, tables cut by the page edge closed where their column rules end. Pages that used to fail with "clipped", "XObjects" or "mixed stroked/filled" now return candidates (or none) instead of an error. Strict-detector results are unchanged on the 618-page comparison corpus.
- Rotated tables: inspection gives rotated text runs correct bounds and an optional `text_rotation`; discovery also tries 90/270-degree frames. Candidates and grids gain `rotation`; grids gain `text_assignment` (`contained` default, `centre` for inferred grids).
- Scanned tables: `pdf_tables::ocr` (`GrayRaster`, `OcrWord`, `PdfTableOcrPage`, `discover_ocr_tables`, `convert_ocr_table`) runs the layout detector on raster rulings and OCR words; detector `ocr_layout`. Backends gain `PdfPageOcr::{render_page_gray, recognize_image_words}`. CLI `--ocr`, `--ocr-language`, `--ocr-dpi` (feature `table-ocr`, default on).
- Tested on twelve new real PDFs (booktabs, rotated, clipped, mixed, shaded and scanned tables) through ignored, environment-driven regression tests.

### PDF elements cleanup

- Tables: one shared path scanner for all detectors and one text-to-cell converter for plain and merged-cell grids (previously duplicated). Discovered grids, Markdown and source sequences are unchanged on a 950-page old-vs-new comparison.
- Tables API: candidates gain `detector` (`stroked_grid`, `filled_grid`, `open_rows`); `PdfTableGrid` and conversion results carry `cell_spans`; discovery schema is always `omniattach/pdf-table-discovery/0.2`. Shorter warnings and unified "text crosses grid boundary" errors. The low-level `pdf_tables::{Run, convert}` exports and the `pdf-ruled-table` example are removed (use the CLI).
- PDF text: the image projection reuses the ordinary line builder instead of a copy. Source modules use a normal directory layout instead of `#[path]` attributes.
- Tests: table end-to-end checks moved from Python into `cargo test`; real-sample regressions are `#[ignore]` tests driven by environment variables.
- Docs and tooling: the step-by-step LFE notes are replaced by `crates/omniattach-documents/docs/PDF-ELEMENTS.md` and `scripts/README.md`; scripts are grouped into `tables/`, `equations/` and `images/`; the finished equation-recognition research scripts are removed; 14 workflows are reduced to `ci.yml`, `pdf-elements.yml` and `models.yml`.
- Workspace: unused `[workspace.dependencies]` and the unused `mobi` crate dependency are removed; crates inherit workspace lints; formatting and Clippy warnings are fixed.

### De-hyphenation

- Move line-end de-hyphenation into omniattach-documents as a single structured-document post-extraction pass for paragraphs, list items and quotes, including OCR and cross-page PDF paragraphs. Code, headings and tables remain unchanged.
- Add public dehyphenate_text and Stats { joined, skipped_long }; protect fenced code/table rows for direct text/Markdown helper calls.
- Add Options::dehyphenate_max_tokens (default 6; 0 disables), facade JSON option validation in 0..=64 and CLI --dehyphenate-max-tokens. Duplicate CLI/JSON settings are errors.
- Estimate joined words at four ASCII or three non-ASCII characters per token; preserve uppercase continuations, dashes, blank-line boundaries and over-budget candidates. Emit DEHYPHENATED when joined/skipped-long counts are nonzero.
- Update emitted PDF_TEXT_ONLY scope information and separate raw-line PDF tests from default de-hyphenation tests. External-backend/portable-text postprocessing is deferred; see crates/omniattach-documents/docs/DEHYPHENATION.md.

## 0.3.0 - release preparation

Documents, facade and CLI target 0.3.0. Core and backends retain 0.1.0. This entry does not assert publication or completed release validation.

### Added

- MOBI and experimental AZW3 extraction in the document library and main CLI documents route.
- Uncompressed/PalmDOC/HUFF-CDIC text decoding with output, recursion and work limits and supported text-record trailer stripping.
- Referenced KF8 FDST flow validation and primary-flow projection, with explicit secondary-flow omission diagnostics.
- Ebook CLI probing/planning, explicit format overrides, canonical JSON/Markdown export and generated rejection/export tests.
- epub and ebooks feature aliases in the document crate; facade documents builds enable MOBI/AZW3 parsing.

### Fixed

- PDF real-valued TJ word adjustments no longer disappear solely because lopdf's spacing branch handles integer adjustments. The extraction-only shim uses the existing threshold and leaves small kerning adjustments unchanged.
- KF8 primary-text length is no longer compared against the combined decoded multi-flow stream when a validated referenced FDST table establishes separate ranges.
- CLI --version test follows CARGO_PKG_VERSION rather than a hardcoded release string.

### Compatibility and scope

- Public Format enums gained Mobi/Azw3 variants; downstream exhaustive matches may need updates.
- Internal release requirements for documents and facade move to 0.3.0. Do not resolve against earlier 0.2.x registry packages for the new ebook integration.
- Existing serialized schemas and exit codes are not bumped by package version changes.
- AZW3 remains a raw-text/HTML projection, not full skeleton/fragment, hybrid, navigation, styling or image reconstruction. Text/ordering evidence from two local books is not universal certification.
- PDF spacing compatibility is not a full layout engine. Source files are not rewritten.
- Root Cargo.lock must be refreshed with Cargo and all release checks run locally before publishing.

## 0.1.0

### omniattach-documents

- Standalone document extraction crate with optional Office and PDF families.
- Structured document/block/table/cell model and explicit provenance.
- Namespace-aware XML table mappings with missing/empty and repetition policy.
- Native ODS values/formulas and bounded repetition; cached formula access in Calamine workbooks.
- Markdown/text/JSON and configurable CSV renderers.
- Example conversion program, XML example/mapping, minimal package fixtures and feature-matrix CI.

Initial implementation; not a claim of full RagDBMan parity or production hardening.

### omniattach-backends

- Opt-in external-tool adapters: Poppler, Tesseract, LibreOffice, FFmpeg audio/frames, FFprobe and whisper.cpp.
- Explicit custom-command output contracts for Markdown, transcript JSON and declared files.
- Injectable runner, Unix bounded dual-stream process supervision, cancellation and process-group cleanup.
- Owned artifact bundle, checked output paths, source hashes, diagnostics and JSON manifests.
- Explicit backend registry, examples, architectural diagrams and command/native-tool verification tests.

Initial release: no promise of full RagDBMan parity, OCR/ASR quality, OS sandboxing or live-feed handling.

### omniattach

- Implemented portable facade: explicit routes, format/goal planning, builder, runtime context and owned result envelope.
- Added conservative detection, strict text encodings, Markdown preservation, source hashes and validated artifact export.
- Added signature-neutral DocumentAdapter and explicit two-step ArtifactPipeline.
- Added optional sibling namespace re-exports and optional backend 0.1 integration source/tests.
- Added integration tests, examples and Mermaid architecture.

### omniattach-cli

- CLI binary omniattach with capabilities/probe/xml-probe/plan/convert subcommands.
- Production facade adapter with explicit external registration/permission, source options and policy forwarding.
- Durable conversion export before success JSON, stderr NDJSON progress and symbolic errors/exit codes.
- Namespace-aware bounded XML structural inspection, encoding/DTD/entity constraints.
- Shared cancellation signals, embedding interface, Python subprocess example and Mermaid architecture.
- Inspection-only build (no facade) for probe/xml-probe/capabilities, with integration tests.
