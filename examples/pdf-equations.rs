// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: prints the native display equations of a PDF (all pages or one) as JSON with
//! their LaTeX. Usage: `pdf-equations FILE.pdf [PAGE]`. Needs the `documents` feature.

/// Prints the equations found in a PDF (all pages or one) as JSON.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: pdf-equations FILE.pdf [PAGE]")?;
    let page = args.next().map(|p| p.parse()).transpose()?;
    let options = omniattach::documents::Options::default();
    let bytes = omniattach::documents::read_file(&path, &options)?;
    let scan = omniattach::documents::Pdf::new(&path, &bytes, &options).equations(page)?;
    println!("{}", serde_json::to_string_pretty(&scan)?);
    Ok(())
}
