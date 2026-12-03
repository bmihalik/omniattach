// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Development helper: convert a manually chosen grid, bypassing discovery.
//!
//! Useful when adding a detector for a new PDF layout: read candidate
//! boundaries from `pdf-inspect` output, then check the resulting Markdown.
//! For discovered tables use the CLI: `omniattach pdf-tables` / `pdf-table`.
/// Converts a table grid given as boundaries on one page of a PDF and prints it.
#[cfg(feature = "pdf")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use omniattach_documents::{
        Options, Pdf,
        pdf_tables::{PdfTableGrid, convert_inspection},
        read_file,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 4 {
        return Err("usage: pdf-table INPUT.pdf PAGE X0,X1,... Y0,Y1,...".into());
    }
    let axis = |raw: &str| -> Result<Vec<f64>, std::num::ParseFloatError> {
        raw.split(',').map(|v| v.trim().parse()).collect()
    };
    let grid = PdfTableGrid {
        page: args[1].parse()?,
        x_boundaries: axis(&args[2])?,
        y_boundaries: axis(&args[3])?,
        cell_spans: Vec::new(),
        rotation: 0,
        text_assignment: Default::default(),
    };
    let options = Options::default();
    let bytes = read_file(&args[0], &options)?;
    let report = Pdf::new(&args[0], &bytes, &options).inspect()?;
    let result = convert_inspection(&report, &grid, &options)?;
    for warning in &result.warnings {
        eprintln!("{warning}");
    }
    print!("{}", result.markdown);
    Ok(())
}

/// Explains that the example needs the `pdf` feature.
#[cfg(not(feature = "pdf"))]
fn main() {
    eprintln!("pdf-table requires --features pdf");
    std::process::exit(1);
}
