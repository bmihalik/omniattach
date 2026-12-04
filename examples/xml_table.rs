// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Example: reads the bundled measurements XML with an explicit column mapping
//! (`xml-mapping.json`) and prints the records as CSV, with `\N` for missing values.
//! Needs the `documents` feature.

use omniattach::documents::{
    CsvOptions, Options, Repeated, XmlColumn, XmlTableSpec, extract_bytes,
};

/// Maps the sample records to a table and prints it as CSV, with `\N` for missing values.
fn main() -> omniattach::Result<()> {
    let spec = XmlTableSpec::new(
        "/m:measurements/m:sample",
        vec![
            XmlColumn::new("id", "@id"),
            XmlColumn::new("material", "m:material"),
            XmlColumn::new("value", "m:value"),
            XmlColumn::new("unit", "m:value/@unit"),
            XmlColumn::new("tags", "m:tag").repeated(Repeated::Json),
        ],
    )
    .namespace("m", "urn:measurement");
    let options = Options {
        xml_table: Some(spec),
        ..Options::default()
    };
    let document = extract_bytes(
        "measurements.xml",
        include_bytes!("../tests/data/measurements.xml"),
        &options,
    )?;
    print!(
        "{}",
        document.tables[0].to_csv_with(&CsvOptions {
            null: "\\N".into(),
            ..Default::default()
        })?
    );
    Ok(())
}
