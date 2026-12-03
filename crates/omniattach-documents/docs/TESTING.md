# Testing

```sh
cargo test -p omniattach-documents                  # text formats only
cargo test -p omniattach-documents --features office
cargo test -p omniattach-documents --features pdf
cargo test -p omniattach-documents --all-features
```

Tests build most fixtures in code (minimal ZIP packages, PDFs written with lopdf
or raw objects); the few committed files are in `tests/data` (XML mapping sample,
a legacy `.xls`) and `tests/fixtures` (a hex-encoded JPEG). Builds without a feature
check that the disabled format returns an explicit error.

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
