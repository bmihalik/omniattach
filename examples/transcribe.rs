// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: transcribes an audio or video file with whisper.cpp. Usage: `transcribe INPUT MODEL
//! [LANGUAGE] [EXPORT_DIR]`.

use omniattach::backends::*;
use omniattach::{Error, Result};

/// Transcribes the input and prints the manifest JSON, optionally exporting the bundle.
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        return Err(Error::Configuration(
            "usage: transcribe INPUT MODEL [LANGUAGE] [EXPORT_DIR]".into(),
        ));
    }
    let mut backend = WhisperCpp::new(&args[1]);
    if let Some(language) = args.get(2) {
        backend.language = language.into();
    }
    let ctx = BackendContext::new(&ProcessRunner);
    let result = backend.convert(std::path::Path::new(&args[0]), &ctx)?;
    if let Some(export) = args.get(3) {
        result.export(export)?;
    }
    println!("{}", result.manifest.to_json()?);
    Ok(())
}
