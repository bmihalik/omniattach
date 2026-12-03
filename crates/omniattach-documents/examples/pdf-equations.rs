// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Print native display equations: `pdf-equations FILE.pdf [PAGE]`.
/// Prints the equations found in a PDF (all pages or one) as JSON.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: pdf-equations FILE.pdf [PAGE]")?;
    let page = args.next().map(|p| p.parse()).transpose()?;
    let scan = omniattach_documents::pdf_equations::find_pdf_equations(
        path.as_ref(),
        page,
        &omniattach_documents::Options::default(),
    )?;
    println!("{}", serde_json::to_string_pretty(&scan)?);
    Ok(())
}
