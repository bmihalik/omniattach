# Testing

```sh
cargo test -p omniattach-cli                         # default features
cargo test -p omniattach-cli --all-features          # also external backends
cargo test -p omniattach-cli --no-default-features   # inspection-only build
cargo clippy -p omniattach-cli --all-targets --all-features -- -D warnings
```

The inspection-only build (no `facade` feature) checks that conversion commands
fail with an explicit error and `capabilities` reports `conversion_enabled: false`.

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
