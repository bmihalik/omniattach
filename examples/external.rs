// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: runs one built-in external tool route (poppler, ffmpeg-frames, ffprobe or
//! office-to-docx) through the facade and exports the result into a new directory.
//! Usage: `external ROUTE INPUT NEW_EXPORT_DIR`. Needs the `backends` feature.

use omniattach::*;

/// Runs one external route (poppler, ffmpeg-frames, ffprobe or office-to-docx) on the input and
/// exports the result.
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        return Err(Error::Configuration("usage: external ROUTE INPUT NEW_EXPORT_DIR; routes: poppler,ffmpeg-frames,ffprobe,office-to-docx".into()));
    }
    let goal = match args[0].as_str() {
        "ffmpeg-frames" => Goal::VideoFrames,
        "ffprobe" => Goal::MediaProbe,
        "office-to-docx" => Goal::Normalize,
        _ => Goal::Extract,
    };
    let engine = OmniAttach::builder().external_tools().build()?;
    let context = Context::default()
        .with_external(true)
        .with_progress(NdjsonProgress);
    let result = engine.convert(
        &ConversionRequest::new(&args[1], goal).with_route(&args[0]),
        &context,
    )?;
    result.export(&args[2])?;
    println!("{}", result.manifest().to_json()?);
    Ok(())
}
