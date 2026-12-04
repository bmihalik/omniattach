// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The `probe` command: detects a file's format from its signature and extension, without
//! converting it.

use crate::{CliError, Result, Runtime};
use omniattach::Format;
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path};

/// Conservative signature/extension inspection with the library's detection; nothing is
/// converted.
pub fn probe(path: &Path, limit: u64, runtime: &Runtime) -> Result<Value> {
    runtime.check()?;
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(CliError::input("input is not a regular file"));
    }
    if metadata.len() > limit {
        return Err(CliError::limit("input bytes"));
    }
    let mut prefix = Vec::new();
    File::open(path)?.take(8192).read_to_end(&mut prefix)?;
    runtime.check()?;
    let mut detection = omniattach::detect_prefix(
        &prefix,
        path.extension().and_then(|s| s.to_str()).unwrap_or(""),
    );
    if matches!(detection.format, Format::Mobi | Format::Azw3) {
        detection.warnings.push(
            "MOBI/AZW3 is extension-hinted; ebook records are validated during conversion".into(),
        );
    }
    Ok(
        json!({"schema":"omniattach-cli/probe/0.1","source":path,"bytes":metadata.len(),"detection":detection,"conversion_support_checked":false}),
    )
}
