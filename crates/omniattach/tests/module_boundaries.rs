// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Keeps the module boundaries that separate crates used to enforce: the document parsers never
//! start processes, use the network or depend on the external tool adapters.

use std::path::Path;

/// Collects every `.rs` file below `dir`.
fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The `documents` module has no process, network or backend code.
#[test]
fn documents_module_starts_no_processes() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src.join("documents.rs")];
    rust_files(&src.join("documents"), &mut files);
    let forbidden = [
        "std::process",
        "Command::new",
        "crate::backends",
        "std::net",
        "hf_hub",
        "tokio",
    ];
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for pattern in forbidden {
            assert!(
                !text.contains(pattern),
                "{} uses {pattern}; the documents module must stay in-process",
                file.display()
            );
        }
    }
}
