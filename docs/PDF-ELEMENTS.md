# PDF elements: tables, images and equations

LFE ("lopdf floating elements") extracts non-prose elements from native PDFs.
Ordinary conversion (`extract`, `convert --goal markdown`) includes tables,
display equations and inline math by default (see [In PDF conversion](#in-pdf-conversion)); the
commands below give the full detail per element. Nothing runs a model or OCR
unless you ask for it (`--ocr`, an equation worker).

| Element | Library entry point | CLI | Status |
|---|---|---|---|
| PDF conversion | `extract`, `Options::{pdf_tables, pdf_equations, pdf_inline_math, pdf_formula, pdf_ocr_page, pdf_table_join}` | `convert --goal markdown` (`--no-pdf-tables`, `--no-pdf-equations`, `--no-pdf-inline-math`, `--pdf-image-equations`, `--join-*`) | Tables, display equations and inline math in place of their text; image equations and OCR-page tables on request |
| Inspection | `Pdf::inspect` | `pdf-inspect` example | Stable base |
| Images | `Pdf::document_with_images` | `convert --goal custom:pdf-images` | JPEG, JPEG 2000, 8-bit Gray/RGB rasters |
| Equations (text) | `Pdf::equations` | `pdf-equations` (`--inline`) | Native-text display and inline math rebuilt as LaTeX (TeX, Word, browsers) |
| Equations (images) | `pdf_equations::{image_equation_blocks, recognize_image_equations}` | `pdf-equations --recognize-images`, `convert --goal custom:pdf-equations` | Detected (or selected) image equations + external worker |
| Tables | `Pdf::{table_candidates, table, ocr_table_candidates, ocr_table}` | `pdf-tables`, `pdf-table` (`--ocr`) | Ruled grids, rule-only/open/rotated layouts, scanned pages via OCR |
| Tables (document) | `Pdf::tables` | `pdf-tables-all` | Every table of a page range; tables continued over page breaks joined |

Everything here needs the `documents` Cargo feature (on by default in the CLI).
Every PDF entry point is a method of `Pdf`, a PDF in memory with its options:

```rust,ignore
let options = Options::default();
let bytes = read_file("paper.pdf", &options)?;
let pdf = Pdf::new("paper.pdf", &bytes, &options);
let set = pdf.tables(None, &PdfTableJoin::default())?;
```

## In PDF conversion

`extract` / `convert --goal markdown` inspect the PDF once more and run the
`pdf-tables-all` and `pdf-equations` passes on it. Each table and display
equation records the text runs it was built from, and the line builder
records the runs of every text line, so the lines made (at least half) of
those runs are replaced in reading position:

- Tables with two or more columns and rows become `Table` blocks (first row
  as header, `has_header: true`), joined over page breaks with
  `Options::pdf_table_join` (the `PdfTableJoin` of `pdf-tables-all`).
  One-column or one-row candidates (boxes, frames) stay text. On a page
  holding part of a multi-page table, lines that only say "(continued)" or
  "Table 1.1 (continued)" are dropped.
- Native-text display equations become `Equation { number }` blocks whose
  text is LaTeX; Markdown writes `$$ … \tag{n} $$`, plain text `latex (n)`.
- Inline math is recorded on the paragraph as `Block.math` (byte ranges of
  `Block.text` plus LaTeX). Markdown writes `$latex$` there and escapes the
  rest of the paragraph, including `$` as `\$`; plain text and `Block.text`
  keep the original characters. An item is placed only when all its runs are
  on one line and its text (spaces ignored) is found there, so math broken
  over lines stays text; de-hyphenation moves the ranges with the text.
  Text hidden in figures (`<latexit sha1_base64=…>`) and items over 160
  characters are skipped.
- Image equations (display images that `pdf-equations` detects) stay images
  unless `Options::pdf_formula` is set: then all of them are sent to it in one
  batch (PNG/JPEG bytes), and each recognized one becomes an `Equation` block
  where the image was drawn (before the first text line drawn after it); its
  `(n)` number is the tag. An image object that is also drawn elsewhere stays
  an asset. Diagnostics `PDF_IMAGE_EQUATIONS` (counts),
  `PDF_IMAGE_EQUATIONS_SKIPPED`, `PDF_IMAGE_EQUATIONS_UNREADABLE`.
- Pages without text use `Options::pdf_ocr_page` when set (else the older
  text-only `pdf_ocr`): the callback returns the page raster and OCR words
  (`pdf_tables::ocr::PdfTableOcrPage`). Lines are built from the word boxes
  with the native line rules, and with `pdf_tables` the `ocr_layout` tables
  of two or more columns and rows become `Table` blocks (`source.path:
  "ocr"`) before the first line below them; their words leave the text.
- A failed pass leaves the text as before with a `PDF_TABLES_SKIPPED`,
  `PDF_EQUATIONS_SKIPPED` or `PDF_ELEMENTS_SKIPPED` diagnostic; `PDF_ELEMENTS`
  counts what was replaced.

| Option (`Options` / route option) | CLI flag | Default |
|---|---|---|
| `pdf_tables` | `--no-pdf-tables` | on |
| `pdf_equations` | `--no-pdf-equations` | on |
| `pdf_inline_math` | `--no-pdf-inline-math` | on (needs `pdf_equations`) |
| `pdf_image_equations` (route) / `pdf_formula` (`Options`) | `--pdf-image-equations` | off |
| `pdf_table_join` | `--no-join`, `--join-*`, `--split-rows`, `--join-config` | `PdfTableJoin::default()` |

The route options apply only to PDF input (other formats reject them).
`pdf_image_equations` needs a documents route built with
`OmniAttach::builder().formula_worker(config).documents()` (the CLI does this when
`OMNIATTACH_PDF_EQUATION_WORKER_CONFIG` is set with `--external-backends`) and
a job that allows external execution (`--allow-external`); the worker runs
once per document. The facade's `ocr: true` uses `pdf_ocr_page`
(`pdftoppm -gray`, Tesseract on `GrayRaster::for_ocr`), so scanned tables
come out as tables. On the DDPM paper all 26
numbered equations come out tagged (1)–(26) and the results tables as tables,
with 206 inline math items in the paragraphs; conversion takes about 40%
longer (release build: 1.5 s → 2.2 s). On the 12 non-math table samples
inline math marks 8 items (Greek letters, `P+`, `−0.40`). The 20 equation
images of `image-equations.pdf` all become tagged LaTeX with the TexTeller
worker; a scanned WHO table page (7 columns, 36 rows) becomes one table.

## How it fits together

```text
PDF bytes
  └─ pdf/lines.rs        content-stream interpreter (text runs, fonts, Forms)
       ├─ ordinary extraction     → Document (paragraphs)
       └─ inspection              → PdfInspection (elements + estimated bounds)
            ├─ naming plan        → stable file names for elements
            ├─ pdf_images         → Document with image blocks + assets
            │    └─ pdf_equations → image blocks replaced by LaTeX (worker)
            ├─ pdf_equations      → native-text equations as LaTeX, image-equation candidates
            └─ pdf_tables         → Markdown tables from ruled grids
```

`PdfInspection` is the shared base: a list of elements (text runs, image
occurrences, equation/table hints) with one-based page, an operation anchor and
bounds. Bounds are in unnormalized PDF user space (origin bottom-left, CropBox,
Rotate and UserUnit not applied). Text bounds are estimates from font metrics.

## CLI quick reference

```sh
# Tables: list candidates on a page, then convert one
omniattach pdf-tables input.pdf --page 2 --pretty
omniattach pdf-table  input.pdf --page 2 --candidate 1 --output-format markdown
# Every table of the document (or --pages 6-18), continued tables joined
omniattach pdf-tables-all input.pdf --output-format markdown
omniattach pdf-tables-all input.pdf --join-column-tolerance 0.1 --split-rows never
# Scanned page: render + Tesseract (runs pdftoppm and tesseract from PATH)
omniattach pdf-table  scan.pdf --page 1 --candidate 1 --ocr --ocr-language eng --output-format markdown

# Images: Markdown with image links plus an images/ folder
omniattach convert input.pdf --goal custom:pdf-images --output out-images

# Equations typeset as text (most TeX, Word and browser PDFs): no model needed
omniattach pdf-equations paper.pdf --pretty
omniattach pdf-equations paper.pdf --page 4 --output-format markdown
omniattach pdf-equations paper.pdf --inline          # also math inside sentences

# Equation images: detected automatically, recognized by a worker (see below)
omniattach pdf-equations input.pdf --recognize-images --worker-config /abs/worker.json
# Same through the facade route (bundle with document.md/json):
export OMNIATTACH_PDF_EQUATION_WORKER_CONFIG=/abs/worker.json
omniattach --external-backends convert input.pdf --goal custom:pdf-equations \
  --allow-external --options-json '{}' --output out-eq
# or pick image blocks yourself: --options-json '{"block_ids":["<doc-hash>:b2"]}'
```

Developer examples (`examples`):

```sh
cargo run -p omniattach --features documents --example pdf-inspect -- [--names] input.pdf
cargo run -p omniattach --features documents --example pdf-images  -- input.pdf NEW_DIR
cargo run -p omniattach --features documents --example pdf-table   -- input.pdf PAGE 50,150,250 100,130,160
cargo run -p omniattach --features documents --example pdf-equations -- input.pdf [PAGE]
```

`pdf-table` converts a hand-written grid (X and Y boundaries) and is the quickest
way to test text assignment on a new layout before writing a detector for it.

## Tables

### Discovery

`pdf.table_candidates(page)` returns `PdfTableDiscovery` with
one-based, page-local candidates. Candidate numbers are only valid for the same
input bytes. Strict detectors run first; they only accept drawn grids they can
fully prove:

| Detector | Recognizes | Merged cells |
|---|---|---|
| `stroked_grid` | One stroked path (`S`/`s`) whose segments are all full-span horizontal or vertical rulings, at least three per axis | No |
| `filled_grid` | Thin filled rectangles (`re f`, ≤ 2 units thick); collinear pieces are merged; consecutive rows with the same columns form one band; a full-width heading row becomes its own candidate | No |
| `open_rows` | Fallback when `filled_grid` finds nothing: filled rules with no outer vertical borders and full-height interior dividers | Row spans (missing rule inside a column) |

Form XObjects that look like table content (no curves, diagonal lines,
images or nested forms) are read as page content first; other forms (plots,
figures) are skipped. The strict detectors decline pages that still draw
XObjects (`Do`), clips they cannot prove harmless, mixed
stroked and filled rulings or non-default page Rotate/UserUnit. When they decline
or find nothing, the `layout` detector runs (the reason is kept as a warning):

1. **Rules** (`rules.rs`): every visible axis-aligned rule, whatever the painting
   style: stroked lines, thin filled rectangles, edges of shaded cells and rows
   (also multi-cell fill paths), cut to the clip and the MediaBox. White paint and
   images are ignored; table-like Form XObjects are read as above. Up to
   `pdf_path_segments` rectangular clips are tracked.
2. **Frames** (`frame.rs`): the page is tried upright and, if at least 20% of its
   text runs up or down the page, rotated by 90 or 270 degrees. Inspection
   gives rotated runs correct bounds and a `text_rotation` angle.
3. **Tables** (`layout.rs`): horizontal rules with the same extent form a table
   region; bands between rules that hold prose split it; a one-line caption
   crossing the columns is dropped. Columns come from interior vertical rules
   (pieces at one x add up, so full-width section rows do not cut a column
   rule; together they must cover half the table height) and from whitespace
   shared by the lines. Between two rules, whitespace splits a column only
   when most lines have text on both sides (three lines, or two lines with two
   such gaps), so padding beside right-aligned numbers is not a column. Rows come from the rules; inside a
   tall band a new row starts at a vertical gap, when the first column starts
   again, or on every line for dense data. The header band stays one row. Column
   rules running past the last rule (a table cut by the page edge) close the
   table where they end. Empty outer columns are merged away. A region needs two
   rows with text in two columns (one with drawn column rules).

All thresholds are relative to the median text height. Layout candidates carry
`rotation` (0, 90 or 270; boundaries are in the rotated frame: 90 maps `(x, y)`
to `(y, -x)`, 270 to `(-y, x)`) and convert with `text_assignment: centre`.

### Scanned pages (OCR)

`pdf_tables::ocr` runs the same layout detector on a scanned page. The crate
starts no processes; the caller supplies a `PdfTableOcrPage`: the rendered page as
a `GrayRaster` (PGM/PPM parser included), its DPI and OCR words with pixel boxes.
Rules are long thin lines darker than both sides (so shading is not a rule);
`GrayRaster::for_ocr` flattens light shading and erases rules before OCR, which
keeps Tesseract from dropping shaded rows. Words below confidence 0 are dropped
and ruling fragments (`| _ [ ]`) are trimmed. `Pdf::ocr_table_candidates` and
`Pdf::ocr_table` mirror the native methods; candidates use detector
`ocr_layout` and `source_sequences` index the OCR word list.

The CLI `--ocr` flag (feature `table-ocr`, on by default) does the whole round
trip with `pdftoppm -gray` and `tesseract ... tsv` (`--ocr-language`,
`--ocr-dpi`, default 300). Native discovery on a page without text warns that the
OCR path is needed.

### Conversion

`pdf.table(page, candidate)` re-discovers the candidate,
inspects the same bytes and calls `convert_inspection`. You can also call
`convert_inspection(&report, &grid, &options)` with any `PdfTableGrid`.

`text_assignment: contained` (default, used for drawn grids):

- Horizontally the run must lie fully inside one column; otherwise the
  conversion fails with "text crosses grid boundary".
- Vertically the run's centre selects the row. Estimated bounds may spill over
  the row by at most min(1.5 units, 15% of text height) and are clamped. A small
  incursion from outside the table is ignored. Larger overlaps fail.
- For merged cells a centre exactly on a missing rule belongs to the merged cell.

`text_assignment: centre` (inferred grids): each run goes to the cell holding its
centre; runs centred outside the grid are skipped. Both modes then:

- Inside a cell, group runs into lines (subscripts and superscripts stay
  inline), order them top-down and left-to-right, and join lines with `<br>`.
- Markdown/HTML-sensitive characters are written as entities. The first row is
  always the Markdown header.

The result `PdfTableConversion` (schema `omniattach/pdf-table/0.1`) holds the
source name and SHA-256, the grid (including `cell_spans`, `rotation` and
`text_assignment` when not default), the sequences of the placed text runs, the
Markdown and warnings.

### Multi-page tables

`pdf.tables(pages, &join)` (CLI `pdf-tables-all INPUT
[--pages A-B]`) converts every candidate of each page in the range, top to
bottom, and returns a `PdfTableSet` (schema `omniattach/pdf-table-set/0.2`)
that also echoes the `join` settings used. A candidate that fails to convert
becomes a warning. Each `PdfTable` lists its `parts` (page, candidate,
detector, grid, rows added) and spans `page..end_page`.

The last table of a page continues as the first table of the next page when:

- both have the same rotation and column count, and every column boundary
  matches within `column_tolerance` of the table width;
- nothing stands below the first or above the second table (read in the
  table's own, possibly rotated, frame) but page numbers, lines containing a
  marker ("Table 1.1 (continued)") and up to `furniture_lines` outermost lines
  set more than `furniture_gap` line heights apart from the body (running
  header/footer). `between: any` skips this check.

A first row equal to the table's header (letters and digits, case-insensitive)
is dropped (`repeated_headers_removed`). A row broken by the page break is
merged back (`split_rows_merged`, cells joined with `<br>`). With `split_rows:
auto` this happens when the two halves fill different columns, or when the
continuation leaves the identity column empty: the leftmost column that every
other body row fills (at least three rows). A new row with a blank cell keeps
its identity cell, so it is not merged. Chains run over any number of pages.

| `PdfTableJoin` field | CLI flag | Default |
|---|---|---|
| `enabled` | `--no-join` | `true` |
| `column_tolerance` | `--join-column-tolerance F` | `0.05` |
| `between` | `--join-between furniture\|any` | `furniture` |
| `furniture_lines` | `--join-furniture-lines N` | `2` |
| `furniture_gap` | `--join-furniture-gap LINES` | `2.0` |
| `markers` | `--join-marker TEXT` (repeat; replaces the list) | `continued`, `cont.`, `contd` |
| `split_rows` | `--split-rows auto\|always\|never` | `auto` |

`--join-config FILE` reads a JSON object with any of these fields (unknown
fields are rejected); flags override it. Out-of-range values are usage errors.

### Adding a detector

1. Reproduce the layout as a generated PDF in `tests/pdf_tables.rs`, using the
   `pdf()` helper and a raw content string.
2. Check the text assignment first with the `pdf-table` example and a hand-made
   grid. If that already fails, the problem is in conversion, not discovery.
3. Decide where it belongs. A new drawn-grid style is a strict detector: add a
   module next to `stroked.rs` / `filled.rs`, use `paths::scan` for transformed
   painted paths and return `PdfTableGrid` values. Anything inferred from text
   (new row/column heuristics, other rule sources) extends `layout.rs`, which
   works on plain rules and boxes and so serves native and OCR pages alike.
4. Add a `PdfTableDetector` variant if needed and route to it in `discovery.rs`.
5. Run the real-PDF corpus (see Testing) to check nothing else changed.

## Images

`pdf.document_with_images()` returns a `Document` whose
blocks interleave paragraphs and image blocks in content order, plus image
assets named from the naming plan (`<slug>-<hash8>-fe-000001.png`). Supported:
`DCTDecode` (JPEG) and `JPXDecode` (JPEG 2000) streams are copied unchanged;
unfiltered or `FlateDecode` 8-bit DeviceGray/DeviceRGB rasters (including PNG
predictors) are written as PNG. Masks, custom `Decode`, other color spaces and
inline images are skipped with a `PDF_IMAGE_SKIPPED` diagnostic. Text between
images uses the same line builder as ordinary extraction but no furniture
removal or dehyphenation. Output schema: `omniattach-documents/0.2`.

## Equations

### Native text (`pdf-equations`)

Most papers draw equations as positioned glyphs, so no OCR or model is needed.
`pdf.equations(page)`
returns `PdfEquationScan` (`omniattach/pdf-native-equations/0.2`). Each
equation has its page, number (`3`, `2.1`, `A.1`, `4b`), bounds, best-effort
LaTeX, plain text, source inspection sequences, `end_page` for a display that
continues on the next page (`page` and `bounds` describe its first part), and
`display`: `true` for an
equation on its own line, `false` for inline math, which also carries
`context` (the text of its line). Image equations have `image_sequence` set
(see below). The CLI prints displays only unless `--inline` is given.

How it works (`src/documents/pdf_equations/`):

1. `native.rs` finds equations. Text runs are grouped into lines and split at
   wide gaps. A segment is prose when it has at least four text-font words or
   is mostly body-font letters; otherwise it is math when it uses a math font
   (CMMI/CMSY/CMEX, `*Math*`, Symbol, MSBM, ...) or math symbols. Nearby math
   segments, the segments a fraction bar connects and a trailing `(n)` number
   form one equation; two numbered lines never merge. A number that stands
   alone on the line just below a row reaching the right margin belongs to
   that row (TeX moves it down when the row is too long). A block needs a
   relation or a number; paragraph-ending inline math, numbered algorithm
   steps and digit-only table rows are dropped. TeX extension glyphs (CMEX)
   and radicals hang below their origin, so their boxes are re-estimated.
2. Multi-line displays: an unnumbered row joins the row below or above when
   they are close, overlap horizontally, at most one of them is numbered, and
   one of them starts or ends with a relation/operator or their first
   relations line up. The rows become one `aligned` block (`&` before the
   first relation). A tight block whose relations line up is split at those
   baselines in the same way (long proofs).
3. Page breaks: the last display of a page body and the first display of
   the next one become one `aligned` equation when nothing else lies between
   them (up to two outermost lines set more than two line heights apart,
   such as running headers and page numbers, are ignored), at most one of
   them is numbered, and either the break falls at a relation or operator
   or the first relations of the two rows share one column (a page-broken
   `align`). A display that fills a whole page body keeps the chain open,
   so one equation can run over any number of pages.
4. Inline math: in prose lines, runs in a math font, a non-text font, with
   math symbols, or small and off the baseline (text-font scripts) are math;
   nearby small runs above and below the line join them. A prose-font run
   such as ` = 3 be the value` only contributes the math before its first and
   after its last word. Footnote markers, bullets, lone operators and lines
   with URLs are skipped.
5. `layout.rs` rebuilds the structure: upright letters become words
   (`\log`, `\mathrm{softmax}`), accents attach to their base, horizontal
   rules become `\sqrt` (after a `√`), `\frac` (text above and below) or
   `\overline`, innermost first. TeX draws `\underbrace`/`\overbrace` as two
   collinear rules per brace; such pairs take the content on one side and the
   smaller label on the other. A tall `{` with two or more baselines to its
   right is a `cases` block (each row split at its widest gap into value and
   condition). Big operators and `lim`-like words take stacked limits; several
   full-size baselines become `matrix` rows; finally sizes and baselines give
   sub- and superscripts.
6. `latex.rs` maps characters and fonts: Greek, operators, relations, arrows,
   math alphanumerics (U+1D400 block: bold, script, double-struck, ...), font
   alphabets (CMBX bold, CMMIB bold italic, MSBM `\mathbb`, EUFM, RSFS).

Rules come from page content, including Form XObjects and image-mask rules
(dvips/Ghostscript draw fraction bars as tiny image masks). Simple TeX fonts
without ToUnicode are decoded with the OT1/OML/OMS/OMX tables
(`pdf/lines/tex_encoding.rs`), and codes a ToUnicode map leaves as U+FFFD
(CMEX integrals and big delimiters) fall back to them; inspection text runs
carry their `font`. A page with more drawn rules than the limit (dense plots)
is read without rules and reported in `warnings` instead of failing the scan.

Measured with `tools/equations/native_vs_source.py` against the arXiv LaTeX
sources (token similarity after removing spacing, `\left`/`\right`, braces and
environment names; rows split at top-level `\\` only):

| Paper | Numbered | Found | Mean | ≥ 0.9 |
|---|---|---|---|---|
| Attention (1706.03762) | 3 | 3 | 1.000 | 3 |
| DDPM (2006.11239) | 26 | 26 | 0.995 | 26 |
| VAE (1312.6114) | 24 | 24 | 0.970 | 22 |
| Neural ODE (1806.07366) | 53 | 50 | 0.846 | 33 |
| DDIM (2010.02502) | 67 | 67 | 0.895 | 47 |
| VAE tutorial (1606.05908) | 22 | 17 | 0.710 | 12 |
| Diffusion (1503.03585), `--max-pdf-forms 20000` | 64 | 51 | 0.565 | 27 |

Adam (1412.6980), hep-th/9711200 and Wikipedia's Maxwell's equations PDF were
checked by eye.

### Images (worker)

Equations drawn as images (Word equation objects, scanned or pasted formulas)
need an image model. `Pdf::equations` reports image candidates with empty
`latex` and `image_sequence` set: an image 0.6 to 8 text lines tall, wider than
tall, with no prose beside it; a `(n)` to its right becomes the number. Small
icons inside sentences and large figures are skipped.

- CLI: `pdf-equations --recognize-images --worker-config worker.json` (or
  `$OMNIATTACH_PDF_EQUATION_WORKER_CONFIG`) exports the candidate images and
  runs the worker once for all of them; recognized LaTeX fills `latex`, failures
  stay as warnings. Needs the `equation-worker` CLI feature (default).
- Facade: `convert --goal custom:pdf-equations` with `{}` options recognizes
  the detected candidates; `{"block_ids": [...]}` selects image blocks by hand.
- Library: `image_equation_blocks(&image_doc, &scan)` maps candidates to image
  blocks of `Pdf::document_with_images`; implement `EquationRecognizer` (or pass a
  closure) and call `recognize_image_equations(doc, &block_ids, &mut
  recognizer, &limits)`. The returned `EquationDocument` renders successful
  selections as display LaTeX and keeps the image as fallback otherwise
  (`omniattach/pdf-equations/0.1`). `omniattach::backends::run_formula_worker`
  is the shared worker call (artifact hash checks, request file, result
  validation).

The worker is configured by JSON; every file is hash-checked before each run:

```json
{
  "argv": ["/abs/lfe-formula-bobine", "/abs/encoder.onnx", "/abs/decoder.onnx", "/abs/tokenizer.json", "512"],
  "env": {"ORT_DYLIB_PATH": "/abs/libonnxruntime.so"},
  "timeout_ms": 600000,
  "artifacts": [{"path": "/abs/lfe-formula-bobine", "sha256": "..."}, {"path": "/abs/encoder.onnx", "sha256": "..."}]
}
```

The reference worker is `tools/lfe-formula-bobine` (TexTeller 3 ONNX via
Bobine), built separately with `cargo build --release --manifest-path
tools/lfe-formula-bobine/Cargo.toml` (about 15 minutes, ~1.4 GB target dir). The
model files (encoder 343 MB, decoder 909 MB, tokenizer; SHA-256s in
`model-specs/texteller3-onnx.json`) can be fetched with the
facade's `provision-equation-model` example (see
[EXTERNAL-TOOLS.md](EXTERNAL-TOOLS.md#model-provisioning)). `ORT_DYLIB_PATH` must point at an
ONNX Runtime shared library (for example the one in the `onnxruntime` Python
wheel). The protocol is `omniattach/formula-worker/0.1`: a JSON request
`{images:[{id,path}]}` in, one `{id,status,latex}` result per image out.

Measured on CPU with `tools/equations/image_equations.py`: 20 numbered
equations cropped at 300 dpi from DDPM and VAE and placed as images in a
generated document were all detected with their numbers, the icon and the
figure were not, and the recognized LaTeX scored mean 0.980 against the arXiv
sources (19 of 20 at ≥ 0.9). Loading the model takes about 15 s, each equation
about 2–6 s; the whole run took 2 min 12 s.

## Limits

`Options::limits` (`Limits`) bounds the work of one extraction. Every field
has a default and can be set from the API, from JSON (`Limits` is
`Deserialize`; any subset of fields), as the `limits` option of the document,
`custom:pdf-images` and `custom:pdf-equations` routes (`input_bytes` there comes
from the job policy), and from the CLI:

| Field | Default | CLI flag | Bounds |
|---|---|---|---|
| `input_bytes` | 64 MiB | `--max-input-bytes` | Input file |
| `archive_bytes` | 256 MiB | `--max-archive-bytes` | Decompressed streams, images, table text |
| `archive_entries` | 10,000 | `--max-archive-entries` | Archive members, exported assets |
| `xml_nodes` | 1,000,000 | `--max-xml-nodes` | XML nodes; PDF content operations per page |
| `blocks` | 100,000 | `--max-blocks` | Output blocks, equations |
| `cells` | 1,000,000 | `--max-cells` | Table cells |
| `pdf_form_invocations` | 10,000 | `--max-pdf-forms` | Form XObject calls per PDF (plots drawn as many Forms) |
| `pdf_path_segments` | 10,000 | `--max-pdf-path-segments` | Path segments and drawn rules per page |

The flags exist on `convert`/`plan` (sent as the `limits` option; a flag and
the same key in `--options-json` is an error) and on `pdf-tables`, `pdf-table`
and `pdf-equations`. A document that hits a limit fails with `LIMIT_EXCEEDED`
(exit 6), and the message names the limit, e.g. `PDF Form invocations
(pdf_form_invocations); raise it with --max-pdf-forms`. Example: the diffusion
paper 1503.03585 needs `--max-pdf-forms 20000`. Table code also has fixed caps:
257 boundaries per axis, 16,384 cells, 128 candidates per page, 8 MiB table
text. These are work bounds, not an OS sandbox; use isolated workers for
untrusted input.

## Source map

All paths are under `src/documents/`.

| File | Purpose |
|---|---|
| `pdf_api.rs` | The `Pdf` handle: one entry point for documents, inspection, tables, equations and images |
| `pdf.rs` | Ordinary extraction, outlines, OCR hook, inspection entry points |
| `pdf/lines.rs` | Content interpreter, line builder, furniture removal |
| `pdf/lines/candidates.rs` | Inspection element collector and equation/table hints |
| `pdf/lines/tex_encoding.rs` | TeX OT1/OML/OMS/OMX decoding for fonts without ToUnicode |
| `pdf/elements.rs` | Tables and display equations placed into ordinary extraction |
| `lfe_names.rs` | Deterministic element names |
| `pdf_images.rs`, `pdf_images/{raster,raster/predictor,text}.rs` | Image projection, raster to PNG (undoing PNG predictors), text between images |
| `pdf_equations.rs` | Image equations: candidate-to-block mapping, substitution (worker) |
| `pdf_equations/{native,layout,latex}.rs` | Native-text equations: detection, layout tree, LaTeX |
| `pdf_tables.rs` | Table types and Markdown rendering |
| `pdf_tables/{discovery,paths,stroked,filled,open_rows}.rs` | Strict candidate discovery |
| `pdf_tables/{rules,frame,layout}.rs` | Layout detector: rules, rotated frames, table inference |
| `pdf_tables/ocr.rs` | Scanned pages: raster rules, OCR words, PGM parsing |
| `pdf_tables/{convert,cell_lines}.rs` | Text-to-cell assignment and in-cell line order |
| `pdf_tables/multipage.rs` | Whole-document table set and page-break joining |

The facade routes are in `src/routes/` (`documents.rs`, `pdf_images.rs`, `pdf_equations.rs`).

## Testing

```sh
cargo test -p omniattach --features documents                 # unit + generated-PDF tests
cargo test -p omniattach-cli --test pdf_table_commands --test pdf_equation_commands  # CLI subprocess tests
```

Opt-in suites (ignored by default) need local data:

```sh
# Equation corpus generated by Python (see tools/README.md)
python3 tools/equations/fixtures.py /tmp/eq && python3 tools/equations/validate_fixtures.py /tmp/eq
OMNIATTACH_EQUATION_CORPUS=/tmp/eq cargo test -p omniattach --features documents --test lfe_equation_corpus -- --ignored

# Native-text equations on real papers (arXiv 1706.03762, 2006.11239, 1312.6114,
# 1412.6980, hep-th/9711200 as arxiv-<id>.pdf, plus wiki-maxwell.pdf) and the
# image-equation document from `image_equations.py build`
OMNIATTACH_EQUATION_SAMPLES=/path/papers cargo test -p omniattach --features documents --test pdf_native_equations -- --ignored
python3 tools/equations/native_vs_source.py /path/papers/arxiv-2006.11239.pdf /path/src/2006.11239

# Image equations end to end (needs the worker and models, see above)
python3 tools/equations/image_equations.py build /path/papers /path/src /tmp/imgeq
omniattach pdf-equations /tmp/imgeq/image-equations.pdf --recognize-images --worker-config worker.json > rec.json
python3 tools/equations/image_equations.py score /tmp/imgeq rec.json -v

# Private real-PDF table regressions (TABLE_SAMPLES: folder with 03-...-12-... samples)
OMNIATTACH_FILLED_TABLE_SAMPLE=/path/01-evibaseprac.pdf OMNIATTACH_OPEN_ROWS_SAMPLE=/path/02-healthbig.pdf \
OMNIATTACH_TABLE_SAMPLES=/path/samples \
  cargo test -p omniattach --features documents --test pdf_tables --test pdf_tables_multipage -- --ignored
# OCR round trip (needs pdftoppm and tesseract)
OMNIATTACH_TABLE_SAMPLES=/path/samples cargo test -p omniattach-cli --test pdf_table_commands -- --ignored
```

For a folder of real PDFs, `tools/tables/table_corpus.py` runs discovery and
conversion on every page and writes a report (optionally compared with MinerU).

## Known gaps

Tables: column spans, merged cells in layout tables (a spanning or perpendicular
label lands in one row; a row label beside a column group rule can join the
next column, as η in DDIM table 1), Form XObjects with curves or images around
the table, borderless
tables without any horizontal rule, skewed scans (no deskewing), forms that are
ruled like tables (they produce layout candidates), small OCR digits, white text
on dark OCR header rows (read as noise).

Equations: inline math broken over two lines stays text; inline math is found
by font and symbol evidence, so math set in
the body font between words (`x = 3` all in Times) is missed, and single
variables make up most inline items; page-break joining needs a relation or
operator at the break or aligned relations, so a break inside a long sum
between two operands is missed, and a float or footnote between the parts
keeps them apart (no tested real paper has a page-broken display; generated
PDFs cover it); glyphs drawn as vector outlines (e.g. Chrome's `∯`) are
missing; fonts without any Unicode
mapping (some Word/InDesign Cambria Math PDFs) give unreadable text. Image
equations: detection is geometric (a small standalone figure can match), images
behind filter chains (e.g. ASCII85 + Flate) or inline images are not exported,
and recognition needs the external worker and ~1.3 GB of model files.
