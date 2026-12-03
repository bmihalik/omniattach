// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: prints the raw content inspection report of a PDF, or with `--names` the stable
//! element names.

/// Inspects the PDF and prints the report or the naming plan as JSON.
fn main() -> omniattach::documents::Result<()> {
    let usage = || {
        omniattach::documents::Error::InvalidInput("usage: pdf-inspect [--names] INPUT.pdf".into())
    };
    let mut args = std::env::args().skip(1);
    let first = args.next().ok_or_else(usage)?;
    let names = first == "--names";
    let path = if names {
        args.next().ok_or_else(usage)?
    } else {
        first
    };
    if args.next().is_some() {
        return Err(usage());
    }
    let options = omniattach::documents::Options::default();
    let bytes = omniattach::documents::read_file(&path, &options)?;
    let report = omniattach::documents::Pdf::new(&path, &bytes, &options).inspect()?;
    let json = if names {
        report.naming_plan()?.to_json()?
    } else {
        report.to_json()?
    };
    println!("{json}");
    Ok(())
}
