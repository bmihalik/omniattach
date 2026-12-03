# Publishing to crates.io

The root is a virtual workspace, not a package. Release package versions are independent:

| Package | Target version |
|---|---|
| omniattach-documents | 0.4.0 |
| omniattach-backends | 0.2.0 |
| omniattach | 0.4.0 |
| omniattach-cli | 0.4.0 |

See CHANGELOG.md for breaking changes (the Unreleased API simplification included). Keep each internal path dependency's registry `version` requirement aligned with the release being published. Schema identifiers are versioned separately and are not automatically bumped.

## Prepare locally

Use current stable Rust. Let Cargo update the root Cargo.lock through normal resolution; review and commit that diff before locked release checks.

```sh
cargo check --workspace --all-features --all-targets
cargo fmt --all -- --check
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

After the root lockfile is current, repeat checks using --locked. Review package file lists, README/license inclusion and accidental fixtures or secrets:

```sh
cargo package -p omniattach-documents --list
cargo package -p omniattach-backends --list
cargo package -p omniattach --list
cargo package -p omniattach-cli --list
```

Check registry ownership, name availability and already-published versions. Never attempt to republish an existing version. Keep tokens out of source and logs; authenticate with cargo login or a securely supplied registry credential.

## Dry run and upload

Recent Cargo runs a workspace-wide `cargo publish --dry-run` against a temporary registry for interdependent packages; per-package dry runs may require dependencies to exist on crates.io first. Follow actual Cargo errors; do not bypass verification with --no-verify.

```sh
cargo publish --dry-run
```

Only after explicit local review, publish in dependency order:

```sh
cargo publish -p omniattach-documents
cargo publish -p omniattach-backends
cargo publish -p omniattach
cargo publish -p omniattach-cli
```

Skip a package whose version is already published. Wait for registry availability before dependent uploads. A dry run does not reserve names or guarantee permission to publish.

## Verify installed CLI

After publication, outside the checkout:

```sh
cargo install omniattach-cli --version 0.4.0
omniattach --version
omniattach capabilities --pretty
```

Add --features workspace when external backend adapters are wanted. The package is omniattach-cli; the binary is omniattach. Ebook routes need no external registration or execution permission. Confirm diagnostics and output on authorized representative files; no full KF8 fidelity claim is made.

Version commits do not create tags, GitHub releases or crates.io uploads; tag a release only after validation.
