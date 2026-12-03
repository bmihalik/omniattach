// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: converts a file with the default facade routes and prints the manifest. Usage:
//! `convert INPUT [NEW_EXPORT_DIRECTORY]`.

use omniattach::*;

/// Converts the input to Markdown and optionally exports the bundle.
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return Err(Error::Configuration(
            "usage: convert INPUT [NEW_EXPORT_DIRECTORY]".into(),
        ));
    }
    let engine = OmniAttach::new();
    let context = FacadeContext::default().with_progress(NdjsonProgress);
    let result = engine.convert(&ConversionRequest::new(&args[0], Goal::Markdown), &context)?;
    if let Some(path) = args.get(1) {
        result.export(path)?;
    }
    println!("{}", result.manifest().to_json()?);
    Ok(())
}
