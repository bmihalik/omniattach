// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: runs one of the built-in tool backends on a file. Usage: `backends-convert BACKEND INPUT
//! [EXPORT_DIR]`, with BACKEND one of poppler, ocr, office-pdf, audio, frames or probe.

use omniattach::backends::*;
use omniattach::{Error, Result};

/// Runs the chosen backend and prints its manifest, optionally exporting the bundle.
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        return Err(Error::Configuration("usage: backends-convert BACKEND INPUT [EXPORT_DIR]; BACKEND=poppler|ocr|office-pdf|audio|frames|probe".into()));
    }
    let backend: Box<dyn Backend> = match args[0].as_str() {
        "poppler" => Box::new(Poppler::default()),
        "ocr" => Box::new(Tesseract::default()),
        "office-pdf" => Box::new(LibreOffice::new(OfficeFormat::Pdf)),
        "audio" => Box::new(FfmpegAudio::default()),
        "frames" => Box::new(FfmpegFrames::default()),
        "probe" => Box::new(Ffprobe::default()),
        other => return Err(Error::Configuration(format!("unknown backend {other}"))),
    };
    let ctx = BackendContext::new(&ProcessRunner);
    let result = backend.convert(std::path::Path::new(&args[1]), &ctx)?;
    if let Some(export) = args.get(2) {
        result.export(export)?;
    }
    println!("{}", result.manifest.to_json()?);
    Ok(())
}
