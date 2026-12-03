# Testing

Run the facade tests from the repository root:

```sh
cargo test -p omniattach                       # portable facade only
cargo test -p omniattach --all-features        # with documents and backends
cargo clippy -p omniattach --all-features --all-targets -- -D warnings
```

Coverage includes explicit, ambiguous and unknown route selection, builder errors (duplicate ids, a missing formula worker), policy gating, fallback chains, source hashes, private staging, concurrent jobs, UTF-8/UTF-16/BOM handling, strict encoding failures, text and Markdown preservation, size and count limits, traversal and symlink rejection, declared-only export, cleanup, cancellation and deadlines, progress events, document payloads and two-step pipelines.

Backend bridge, layout, OCR and equation route tests use fake runners; they do not start real tools. Tests marked `#[ignore]` need installed tools or sample files (see the repository BUILD.md).
