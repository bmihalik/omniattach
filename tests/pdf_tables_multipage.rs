// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Joining tables continued over page breaks, on generated PDFs.
//!
//! Real-document checks are `#[ignore]`d and read the layout samples from
//! `OMNIATTACH_TABLE_SAMPLES` (see `pdf_tables.rs`).
#![cfg(feature = "documents")]

use lopdf::{Object, Stream, dictionary};
use omniattach::documents::Options;
use omniattach::documents::pdf_tables::{
    JoinBetween, PdfTableJoin, PdfTableSet, SplitRows, TABLE_SET_SCHEMA,
};

/// Ruled table with its top edge at `top`; one 30 pt row per entry, columns
/// split at `xs`.
fn table(xs: &[f64], top: f64, rows: &[&[&str]]) -> String {
    let bottom = top - 30.0 * rows.len() as f64;
    let (left, right) = (xs[0], xs[xs.len() - 1]);
    let mut out = String::new();
    for k in 0..=rows.len() {
        let y = top - 30.0 * k as f64;
        out.push_str(&format!("{left} {y} m {right} {y} l "));
    }
    for x in xs {
        out.push_str(&format!("{x} {bottom} m {x} {top} l "));
    }
    out.push_str("S\nBT /F1 10 Tf ");
    for (k, row) in rows.iter().enumerate() {
        let y = top - 30.0 * k as f64 - 20.0;
        for (cell, x) in row.iter().zip(xs).filter(|(cell, _)| !cell.is_empty()) {
            out.push_str(&format!("1 0 0 1 {} {y} Tm ({cell}) Tj ", x + 10.0));
        }
    }
    out.push_str("ET\n");
    out
}

/// Text lines at the given baselines.
fn lines(items: &[(f64, &str)]) -> String {
    let mut out = String::from("BT /F1 10 Tf ");
    for (y, text) in items {
        out.push_str(&format!("1 0 0 1 50 {y} Tm ({text}) Tj "));
    }
    out + "ET\n"
}

/// PDF with one page per content stream and Helvetica as /F1.
fn pdf(pages_content: &[String]) -> Vec<u8> {
    let mut doc = lopdf::Document::with_version("1.4");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let mut kids: Vec<Object> = Vec::new();
    for content in pages_content {
        let stream = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => stream,
            "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}},
            "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
        });
        kids.push(page.into());
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        pages,
        Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => kids, "Count" => count}),
    );
    let root = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    doc.trailer.set("Root", root);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

/// Column boundaries of the two-column test tables.
const XS: [f64; 3] = [50.0, 200.0, 350.0];
/// Header row of the two-column test tables.
const HEADER: &[&str] = &["Name", "Value"];

/// All tables of the generated pages with the given join settings.
fn extract_with(pages: &[String], join: &PdfTableJoin) -> PdfTableSet {
    omniattach::documents::Pdf::new("multi.pdf", &pdf(pages), &Options::default())
        .tables(None, join)
        .unwrap()
}

/// All tables of the generated pages, joined or not.
fn extract(pages: &[String], join: bool) -> PdfTableSet {
    let settings = if join {
        PdfTableJoin::default()
    } else {
        PdfTableJoin::disabled()
    };
    extract_with(pages, &settings)
}

/// Page ending with a table (intro text above it, page number below).
fn first_page(rows: &[&[&str]]) -> String {
    lines(&[
        (760.0, "Table 1 Measured values"),
        (740.0, "Intro text above."),
    ]) + &table(&XS, 300.0, rows)
        + &lines(&[(30.0, "1")])
}

/// Page starting with a table, with an optional line above and prose below.
fn next_page(above: &[(f64, &str)], rows: &[&[&str]], page_number: &str) -> String {
    lines(above)
        + &table(&XS, 700.0, rows)
        + &lines(&[(400.0, "Prose after the table."), (30.0, page_number)])
}

/// A continued table is joined and its repeated header dropped.
#[test]
fn joins_continued_table_and_drops_repeated_header() {
    let set = extract(
        &[
            first_page(&[HEADER, &["Alpha", "1"], &["Beta", "2"]]),
            next_page(
                &[(740.0, "Table 1 (continued)")],
                &[HEADER, &["Gamma", "3"]],
                "2",
            ),
        ],
        true,
    );
    assert_eq!(set.schema_version, TABLE_SET_SCHEMA);
    assert_eq!(set.tables.len(), 1, "{:#?}", set.tables);
    let t = &set.tables[0];
    assert_eq!((t.page, t.end_page, t.parts.len()), (1, 2, 2));
    assert_eq!((t.columns, t.rows, t.repeated_headers_removed), (2, 4, 1));
    assert!(t.first_row_is_header);
    assert_eq!(
        t.markdown,
        "| Name | Value |\n| --- | --- |\n| Alpha | 1 |\n| Beta | 2 |\n| Gamma | 3 |\n"
    );
}

/// Tables stay apart without joining or with text between them.
#[test]
fn keeps_tables_apart_without_join_or_with_text_between() {
    let continued = [
        first_page(&[HEADER, &["Alpha", "1"]]),
        next_page(&[], &[&["Beta", "2"], &["Delta", "4"]], "2"),
    ];
    assert_eq!(extract(&continued, true).tables.len(), 1);
    let separate = extract(&continued, false);
    assert_eq!(separate.tables.len(), 2);
    assert!(separate.tables.iter().all(|t| t.page == t.end_page));

    // A paragraph right above the second table means it is a new table.
    let prose = [
        first_page(&[HEADER, &["Alpha", "1"]]),
        next_page(
            &[
                (760.0, "A new section starts here and"),
                (746.0, "describes a different table"),
                (732.0, "of results."),
                (718.0, "Table 2 Other values"),
            ],
            &[HEADER, &["Beta", "2"]],
            "2",
        ),
    ];
    assert_eq!(extract(&prose, true).tables.len(), 2);
}

/// Tables with different columns stay apart.
#[test]
fn keeps_tables_apart_when_columns_differ() {
    let set = extract(
        &[
            first_page(&[HEADER, &["Alpha", "1"]]),
            lines(&[])
                + &table(
                    &[50.0, 120.0, 350.0],
                    700.0,
                    &[&["Beta", "2"], &["Delta", "4"]],
                )
                + &lines(&[(30.0, "2")]),
        ],
        true,
    );
    assert_eq!(set.tables.len(), 2);
}

/// A table over three pages is one table, and the page range is respected.
#[test]
fn chains_over_three_pages_and_honours_page_range() {
    let pages = [
        first_page(&[HEADER, &["Alpha", "1"]]),
        // Full-page table: continued above and below.
        table(&XS, 700.0, &[HEADER, &["Beta", "2"]]) + &lines(&[(30.0, "2")]),
        next_page(&[], &[HEADER, &["Gamma", "3"]], "3"),
    ];
    let set = extract(&pages, true);
    assert_eq!(set.tables.len(), 1, "{:#?}", set.tables);
    let t = &set.tables[0];
    assert_eq!(
        (t.page, t.end_page, t.rows, t.repeated_headers_removed),
        (1, 3, 4, 2)
    );

    let bytes = pdf(&pages);
    let part = omniattach::documents::Pdf::new("m", &bytes, &Options::default())
        .tables(Some((2, 3)), &PdfTableJoin::default())
        .unwrap();
    assert_eq!(part.pages, vec![2, 3]);
    assert_eq!((part.tables[0].page, part.tables[0].end_page), (2, 3));
    assert!(
        omniattach::documents::Pdf::new("m", &bytes, &Options::default())
            .tables(Some((2, 9)), &PdfTableJoin::default())
            .is_err()
    );
}

/// Column boundaries of the three-column test tables.
const XS3: [f64; 4] = [50.0, 150.0, 300.0, 450.0];

/// Three-column table over two pages: four full rows, then the last row
/// broken by the page (`second` starts page 2).
fn broken_row(first: &[&str], second: &[&str]) -> [String; 2] {
    let head: &[&str] = &["Study", "Sample", "Result"];
    let rows1: Vec<&[&str]> = vec![
        head,
        &["Ann", "10 pupils", "4%"],
        &["Bob", "20 pupils", "5%"],
        &["Cid", "30 pupils", "6%"],
        first,
    ];
    let rows2: Vec<&[&str]> = vec![head, second, &["Eve", "50 pupils", "8%"]];
    [
        table(&XS3, 300.0, &rows1) + &lines(&[(30.0, "1")]),
        table(&XS3, 700.0, &rows2) + &lines(&[(30.0, "2")]),
    ]
}

/// The body rows of a Markdown table.
fn rows_of(markdown: &str) -> Vec<String> {
    markdown.lines().skip(2).map(String::from).collect()
}

/// A row split by the page break is merged.
#[test]
fn merges_a_row_broken_by_the_page() {
    // The continuation leaves the identity column (Study) empty.
    let pages = broken_row(&["Dan", "40 pupils", "aged 11"], &["", "", "to 14; 7%"]);
    let t = &extract(&pages, true).tables[0];
    assert_eq!(
        (t.rows, t.split_rows_merged, t.repeated_headers_removed),
        (6, 1, 1)
    );
    assert_eq!(
        rows_of(&t.markdown)[3],
        "| Dan | 40 pupils | aged 11<br>to 14; 7% |"
    );
    assert_eq!(t.parts[1].rows, 1);
    // The two halves fill different columns.
    let pages = broken_row(&["Dan", "", ""], &["", "40 pupils", "7%"]);
    let t = &extract(&pages, true).tables[0];
    assert_eq!(t.split_rows_merged, 1);
    assert_eq!(rows_of(&t.markdown)[3], "| Dan | 40 pupils | 7% |");
    // `never` keeps both rows.
    let never = PdfTableJoin {
        split_rows: SplitRows::Never,
        ..PdfTableJoin::default()
    };
    let t = &extract_with(&pages, &never).tables[0];
    assert_eq!((t.rows, t.split_rows_merged), (7, 0));
}

/// Complete rows with an empty cell are not merged.
#[test]
fn keeps_full_rows_with_a_blank_cell_apart() {
    // A new row (Study filled) with an empty Result is not a continuation.
    let pages = broken_row(&["Dan", "40 pupils", "7%"], &["Fay", "45 pupils", ""]);
    let t = &extract(&pages, true).tables[0];
    assert_eq!((t.rows, t.split_rows_merged), (7, 0));
    // `always` merges regardless.
    let always = PdfTableJoin {
        split_rows: SplitRows::Always,
        ..PdfTableJoin::default()
    };
    let t = &extract_with(&pages, &always).tables[0];
    assert_eq!((t.rows, t.split_rows_merged), (6, 1));
    assert_eq!(
        rows_of(&t.markdown)[3],
        "| Dan<br>Fay | 40 pupils<br>45 pupils | 7% |"
    );
}

/// The join settings change the result.
#[test]
fn join_rules_are_configurable() {
    let prose = [
        first_page(&[HEADER, &["Alpha", "1"]]),
        next_page(
            &[
                (760.0, "A new section starts here and"),
                (746.0, "describes a different table"),
                (732.0, "of results."),
            ],
            &[HEADER, &["Beta", "2"]],
            "2",
        ),
    ];
    assert_eq!(extract(&prose, true).tables.len(), 2);
    let any = PdfTableJoin {
        between: JoinBetween::Any,
        ..PdfTableJoin::default()
    };
    assert_eq!(extract_with(&prose, &any).tables.len(), 1);

    // Column tolerance: boundaries 30 pt apart on a 300 pt wide table.
    let shifted = [
        first_page(&[HEADER, &["Alpha", "1"]]),
        table(&[50.0, 230.0, 350.0], 700.0, &[HEADER, &["Beta", "2"]]) + &lines(&[(30.0, "2")]),
    ];
    assert_eq!(extract(&shifted, true).tables.len(), 2);
    let loose = PdfTableJoin {
        column_tolerance: 0.15,
        ..PdfTableJoin::default()
    };
    assert_eq!(extract_with(&shifted, &loose).tables.len(), 1);

    // A running header counts as furniture by default, not with zero lines.
    let header = [
        first_page(&[HEADER, &["Alpha", "1"]]),
        next_page(
            &[(780.0, "Journal of Tests 12 (2026)")],
            &[HEADER, &["Beta", "2"]],
            "2",
        ),
    ];
    assert_eq!(extract(&header, true).tables.len(), 1);
    let strict = PdfTableJoin {
        furniture_lines: 0,
        ..PdfTableJoin::default()
    };
    assert_eq!(extract_with(&header, &strict).tables.len(), 2);
    // ... unless it is a configured marker.
    let marked = PdfTableJoin {
        furniture_lines: 0,
        markers: vec!["journal of tests".into()],
        ..PdfTableJoin::default()
    };
    assert_eq!(extract_with(&header, &marked).tables.len(), 1);
}

/// Join settings serialize and are validated.
#[test]
fn join_settings_serialize_and_validate() {
    let set = extract(&[first_page(&[HEADER, &["Alpha", "1"]])], true);
    assert_eq!(set.join, PdfTableJoin::default());
    let partial: PdfTableJoin =
        serde_json::from_str(r#"{"column_tolerance": 0.1, "split_rows": "never"}"#).unwrap();
    assert_eq!(partial.column_tolerance, 0.1);
    assert_eq!(partial.split_rows, SplitRows::Never);
    assert_eq!(partial.furniture_lines, 2);
    assert!(serde_json::from_str::<PdfTableJoin>(r#"{"tolerance": 0.1}"#).is_err());
    let bytes = pdf(&[first_page(&[HEADER, &["Alpha", "1"]])]);
    for bad in [
        PdfTableJoin {
            column_tolerance: -1.0,
            ..PdfTableJoin::default()
        },
        PdfTableJoin {
            furniture_gap: f64::NAN,
            ..PdfTableJoin::default()
        },
        PdfTableJoin {
            markers: vec![" ".into()],
            ..PdfTableJoin::default()
        },
    ] {
        assert!(
            omniattach::documents::Pdf::new("m", &bytes, &Options::default())
                .tables(None, &bad)
                .is_err()
        );
    }
}

/// Real sample PDFs with continued tables (ignored unless samples are given).
mod samples {
    use super::*;

    /// The sample PDFs' continued tables are joined (ignored unless samples are given).
    #[test]
    #[ignore = "needs OMNIATTACH_TABLE_SAMPLES (directory of layout samples)"]
    fn real_continued_tables() {
        let dir = std::path::PathBuf::from(
            std::env::var("OMNIATTACH_TABLE_SAMPLES").expect("set OMNIATTACH_TABLE_SAMPLES"),
        );
        let run = |file: &str| {
            let options = Options::default();
            let bytes = omniattach::documents::read_file(dir.join(file), &options).unwrap();
            omniattach::documents::Pdf::new(file, &bytes, &options)
                .tables(None, &PdfTableJoin::default())
                .unwrap()
        };
        let spans = |set: &PdfTableSet| -> Vec<(u32, u32, usize)> {
            set.tables
                .iter()
                .map(|t| (t.page, t.end_page, t.columns))
                .collect()
        };
        // Open-rows table over two pages, rotated Table 5.1 over 13 pages.
        let set = run("02-healthbig.pdf");
        assert_eq!(spans(&set), vec![(2, 3, 4)]);
        // HealthPROMISE is broken by the page: name on page 2, the rest on 3.
        assert_eq!(set.tables[0].split_rows_merged, 1);
        assert!(
            set.tables[0]
                .markdown
                .contains("| HealthPROMISE &#91;58&#93; | United<br>States | Patient-engaged care")
        );
        let set = run("06-cyberbullying.pdf");
        assert_eq!(spans(&set), vec![(6, 18, 5)]);
        assert_eq!(set.tables[0].repeated_headers_removed, 12);
        // Every page starts with a new study.
        assert_eq!(set.tables[0].split_rows_merged, 0);
        assert_eq!(spans(&run("08-redcyberbullschools.pdf")), vec![(2, 4, 5)]);
        // Consecutive but different tables stay apart.
        let set = run("07-redcyberbull.pdf");
        assert!(
            set.tables.iter().all(|t| t.page == t.end_page),
            "{:?}",
            spans(&set)
        );

        // Ordinary conversion: one table for the two pages, captions gone.
        let doc = omniattach::documents::extract(dir.join("02-healthbig.pdf"), &Options::default())
            .unwrap();
        assert_eq!(doc.tables.len(), 1);
        assert_eq!(doc.tables[0].columns[0], "Apps type");
        assert_eq!(doc.tables[0].rows.len(), 32);
        let markdown = doc.to_markdown();
        assert!(!markdown.contains("(continued)"), "{markdown}");
        assert_eq!(markdown.matches("HealthPROMISE").count(), 1);
        // The rotated 13-page table is one table, its text not repeated.
        let doc =
            omniattach::documents::extract(dir.join("06-cyberbullying.pdf"), &Options::default())
                .unwrap();
        assert_eq!(doc.tables.len(), 1);
        assert_eq!(doc.tables[0].rows.len(), 24);
        assert_eq!(doc.to_markdown().matches("| Ackers (2012) |").count(), 1);
    }
}

/// Joined tables in the ordinary PDF conversion.
mod conversion {
    use super::*;
    use omniattach::Format;
    use omniattach::documents::{BlockKind, Document, extract_as};

    /// Converts the generated pages as a document.
    fn convert(pages: &[String], options: &Options) -> Document {
        extract_as("multi.pdf", &pdf(pages), Format::Pdf, options).unwrap()
    }

    /// Tables replace their text where they appear.
    #[test]
    fn tables_replace_their_text_in_place() {
        let pages = [lines(&[(760.0, "Intro text above the table.")])
            + &table(&XS, 600.0, &[HEADER, &["Alpha", "1"], &["Beta", "2"]])
            + &lines(&[(400.0, "Text after the table.")])];
        let doc = convert(&pages, &Options::default());
        assert_eq!(
            doc.to_markdown(),
            "Intro text above the table.\n\n| Name | Value |\n| --- | --- |\n| Alpha | 1 |\n\
             | Beta | 2 |\n\n\nText after the table.\n"
        );
        let table = &doc.tables[0];
        assert!(table.has_header);
        assert_eq!(table.columns, ["Name", "Value"]);
        assert_eq!(table.source.page, Some(1));
        assert!(matches!(doc.blocks[1].kind, BlockKind::Table { .. }));

        let off = Options {
            pdf_tables: false,
            ..Options::default()
        };
        let plain = convert(&pages, &off);
        assert!(plain.tables.is_empty());
        assert!(plain.to_markdown().contains("Alpha"));
    }

    /// A continued table is one table without its "continued" captions.
    #[test]
    fn continued_table_is_one_table_without_its_captions() {
        let pages = [
            first_page(&[HEADER, &["Alpha", "1"], &["Beta", "2"]])
                + &lines(&[(190.0, "(continued)")]),
            next_page(
                &[(740.0, "Table 1 (continued)")],
                &[HEADER, &["Gamma", "3"]],
                "2",
            ),
        ];
        let doc = convert(&pages, &Options::default());
        let markdown = doc.to_markdown();
        assert_eq!(doc.tables.len(), 1, "{markdown}");
        assert_eq!(doc.tables[0].rows.len(), 3);
        assert!(!markdown.to_lowercase().contains("continued"), "{markdown}");
        assert!(markdown.contains("Table 1 Measured values"), "{markdown}");
        assert!(markdown.contains("Prose after the table."), "{markdown}");
        assert_eq!(
            markdown.matches("| Name | Value |").count(),
            1,
            "{markdown}"
        );

        // Join settings come from the options.
        let apart = Options {
            pdf_table_join: PdfTableJoin::disabled(),
            ..Options::default()
        };
        assert_eq!(convert(&pages, &apart).tables.len(), 2);
    }

    /// Single-column boxes stay text.
    #[test]
    fn single_column_boxes_stay_text() {
        let pages = [table(
            &[50.0, 350.0],
            600.0,
            &[&["A boxed note"], &["Second line"]],
        )];
        let doc = convert(&pages, &Options::default());
        assert!(doc.tables.is_empty());
        assert!(doc.to_markdown().contains("A boxed note"));
    }
}
