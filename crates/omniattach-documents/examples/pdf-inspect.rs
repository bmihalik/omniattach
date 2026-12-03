// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: prints the raw content inspection report of a PDF, or with `--names` the stable
//! element names.

/// Inspects the PDF and prints the report or the naming plan as JSON.
#[cfg(feature = "pdf")]
fn main() -> omniattach_documents::Result<()> {
    let usage = || {
        omniattach_documents::Error::InvalidInput("usage: pdf-inspect [--names] INPUT.pdf".into())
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
    let options = omniattach_documents::Options::default();
    let bytes = omniattach_documents::read_file(&path, &options)?;
    let report = omniattach_documents::Pdf::new(&path, &bytes, &options).inspect()?;
    let json = if names {
        report.naming_plan()?.to_json()?
    } else {
        report.to_json()?
    };
    println!("{json}");
    Ok(())
}

/// Explains that the example needs the `pdf` feature.
#[cfg(not(feature = "pdf"))]
fn main() {
    eprintln!("pdf-inspect requires --features pdf");
    std::process::exit(1);
}
