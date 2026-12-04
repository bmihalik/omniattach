// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Native-text display equations rebuilt as LaTeX, on generated PDFs. Real papers are
//! `#[ignore]`d and read from a directory, so the PDFs never enter the repository:
//! ```sh
//! OMNIATTACH_EQUATION_SAMPLES=/path/to/papers \
//!   cargo test -p omniattach --features documents --test pdf_native_equations -- --ignored
//! ```
//! The directory holds the arXiv PDFs under the names used below (`arxiv-1706.03762.pdf`
//! from <https://arxiv.org/pdf/1706.03762>, ...) and `wiki-maxwell.pdf` (Wikipedia's PDF
//! rendering of "Maxwell's equations").
#![cfg(feature = "documents")]

use lopdf::{Object, Stream, dictionary};
use omniattach::documents::Options;
use omniattach::documents::pdf_equations::PdfEquationScan;

/// Type1 font without ToUnicode and with flat 0.5 em widths.
fn font(doc: &mut lopdf::Document, base: &str) -> Object {
    let widths: Vec<Object> = (32..=126).map(|_| Object::Integer(500)).collect();
    doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base,
        "FirstChar" => 32, "LastChar" => 126, "Widths" => widths,
    })
    .into()
}

/// A one-page PDF with `content`.
fn pdf(content: &str) -> Vec<u8> {
    pdf_pages(&[content])
}

/// A PDF with one page per content stream and Times and math fonts.
fn pdf_pages(contents: &[&str]) -> Vec<u8> {
    let mut doc = lopdf::Document::with_version("1.4");
    let pages = doc.new_object_id();
    let times = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Times-Roman", "Encoding" => "WinAnsiEncoding",
    });
    let fonts = dictionary! {
        "F1" => times,
        "F2" => font(&mut doc, "CMMI10"),
        "F3" => font(&mut doc, "CMR10"),
        "F4" => font(&mut doc, "CMSY10"),
        "F5" => font(&mut doc, "CMR7"),
    };
    let image = doc.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
        },
        b"ABC".to_vec(),
    ));
    let mut kids: Vec<Object> = Vec::new();
    for content in contents {
        let stream = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => stream,
            "Resources" => dictionary! {"Font" => fonts.clone(), "XObject" => dictionary! {"Im" => image}},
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

/// TeX-like layout of `x^2 = \frac{a}{b} + \sqrt{y}   (1)` under a prose
/// paragraph, plus a prose line with inline math.
const DISPLAY: &str = "\
BT /F1 10 Tf 1 0 0 1 72 700 Tm (This paragraph explains the following equation in plain words.) Tj ET
BT /F2 10 Tf 1 0 0 1 200 600 Tm (x) Tj ET
BT /F5 7 Tf 1 0 0 1 205.5 604 Tm (2) Tj ET
BT /F3 10 Tf 1 0 0 1 212 600 Tm (=) Tj ET
BT /F2 10 Tf 1 0 0 1 226 607 Tm (a) Tj ET
224 602.8 10 0.4 re f
BT /F2 10 Tf 1 0 0 1 226 596 Tm (b) Tj ET
BT /F3 10 Tf 1 0 0 1 238 600 Tm (+) Tj ET
BT /F4 10 Tf 1 0 0 1 249 609 Tm (p) Tj ET
254 608.8 6 0.4 re f
BT /F2 10 Tf 1 0 0 1 255 600 Tm (y) Tj ET
BT /F1 10 Tf 1 0 0 1 450 600 Tm ((1)) Tj ET
BT /F1 10 Tf 1 0 0 1 72 500 Tm (Let ) Tj ET
BT /F2 10 Tf 1 0 0 1 90 500 Tm (x) Tj ET
BT /F1 10 Tf 1 0 0 1 96 500 Tm ( = 3 be the value used in this paragraph.) Tj ET
";

/// The equations of a one-page PDF.
fn scan(content: &str) -> PdfEquationScan {
    omniattach::documents::Pdf::new("math.pdf", &pdf(content), &Options::default())
        .equations(None)
        .unwrap()
}

/// A display with scripts, a fraction, a root and a number is rebuilt.
#[test]
fn display_equation_with_script_fraction_root_and_number() {
    let found = scan(DISPLAY);
    assert_eq!(found.schema_version, "omniattach/pdf-native-equations/0.2");
    let displays: Vec<_> = found.equations.iter().filter(|e| e.display).collect();
    assert_eq!(displays.len(), 1, "{found:#?}");
    let eq = displays[0];
    assert_eq!(eq.latex, r"x^2=\frac{a}{b}+\sqrt{y}");
    assert_eq!(eq.number.as_deref(), Some("1"));
    assert_eq!(eq.page, 1);
    assert!(eq.text.contains('='), "{}", eq.text);
}

/// Inline math is reported with its sentence.
#[test]
fn inline_math_keeps_its_sentence() {
    let found = scan(DISPLAY);
    let inline: Vec<_> = found.equations.iter().filter(|e| !e.display).collect();
    assert_eq!(inline.len(), 1, "{inline:#?}");
    assert_eq!(inline[0].latex, "x=3");
    assert!(
        inline[0]
            .context
            .as_deref()
            .is_some_and(|c| c.starts_with("Let x = 3 be")),
        "{inline:#?}"
    );
}

/// `a = b + c` continued by `= d (2)` on the next line.
const ROWS: &str = "\
BT /F1 10 Tf 1 0 0 1 72 700 Tm (This paragraph explains the following equation in plain words.) Tj ET
BT /F2 10 Tf 1 0 0 1 200 600 Tm (a) Tj ET
BT /F3 10 Tf 1 0 0 1 212 600 Tm (=) Tj ET
BT /F2 10 Tf 1 0 0 1 224 600 Tm (b) Tj ET
BT /F3 10 Tf 1 0 0 1 232 600 Tm (+) Tj ET
BT /F2 10 Tf 1 0 0 1 242 600 Tm (c) Tj ET
BT /F3 10 Tf 1 0 0 1 212 586 Tm (=) Tj ET
BT /F2 10 Tf 1 0 0 1 224 586 Tm (d) Tj ET
BT /F1 10 Tf 1 0 0 1 450 586 Tm ((2)) Tj ET
";

/// Unnumbered rows join the numbered equation.
#[test]
fn unnumbered_rows_join_the_numbered_equation() {
    let found = scan(ROWS);
    let displays: Vec<_> = found.equations.iter().filter(|e| e.display).collect();
    assert_eq!(displays.len(), 1, "{displays:#?}");
    assert_eq!(
        displays[0].latex,
        r"\begin{aligned}a&=b+c \\ &=d\end{aligned}"
    );
    assert_eq!(displays[0].number.as_deref(), Some("2"));
}

/// `a = b + c` ends page 1 (above the page number); `= d (5)` starts page
/// 2 (below a running header). `between` adds a prose line before it.
fn page_break(between: bool) -> PdfEquationScan {
    let first = "\
BT /F1 10 Tf 1 0 0 1 72 700 Tm (This paragraph explains the following equation in plain words.) Tj ET
BT /F2 10 Tf 1 0 0 1 200 80 Tm (a) Tj ET
BT /F3 10 Tf 1 0 0 1 212 80 Tm (=) Tj ET
BT /F2 10 Tf 1 0 0 1 224 80 Tm (b) Tj ET
BT /F3 10 Tf 1 0 0 1 232 80 Tm (+) Tj ET
BT /F2 10 Tf 1 0 0 1 242 80 Tm (c) Tj ET
BT /F1 10 Tf 1 0 0 1 300 30 Tm (1) Tj ET
";
    let mut second = String::from(
        "BT /F1 10 Tf 1 0 0 1 72 770 Tm (A running header of this paper with several words) Tj ET\n",
    );
    if between {
        second.push_str("BT /F1 10 Tf 1 0 0 1 72 735 Tm (Then we also find the following relation for d.) Tj ET\n");
    }
    second.push_str(
        "\
BT /F3 10 Tf 1 0 0 1 212 720 Tm (=) Tj ET
BT /F2 10 Tf 1 0 0 1 224 720 Tm (d) Tj ET
BT /F1 10 Tf 1 0 0 1 450 720 Tm ((5)) Tj ET
BT /F1 10 Tf 1 0 0 1 72 690 Tm (The paragraph after the equation goes on in plain words.) Tj ET
",
    );
    omniattach::documents::Pdf::new(
        "break.pdf",
        &pdf_pages(&[first, &second]),
        &Options::default(),
    )
    .equations(None)
    .unwrap()
}

/// A display continued on the next page is one equation.
#[test]
fn display_continued_on_the_next_page_is_one_equation() {
    let found = page_break(false);
    let displays: Vec<_> = found.equations.iter().filter(|e| e.display).collect();
    assert_eq!(displays.len(), 1, "{displays:#?}");
    let eq = displays[0];
    assert_eq!(eq.latex, r"\begin{aligned}a&=b+c \\ &=d\end{aligned}");
    assert_eq!((eq.page, eq.end_page), (1, Some(2)));
    assert_eq!(eq.number.as_deref(), Some("5"));
}

/// Prose after a page break keeps equations apart.
#[test]
fn prose_after_a_page_break_keeps_equations_apart() {
    let found = page_break(true);
    let displays: Vec<_> = found.equations.iter().filter(|e| e.display).collect();
    assert_eq!(displays.len(), 2, "{displays:#?}");
    assert!(displays.iter().all(|e| e.end_page.is_none()));
}

/// A page of `rows` (font, x, y, text) between a running header and a
/// page number.
fn page(rows: &[(&str, f64, f64, &str)]) -> String {
    let mut out = String::from(
        "BT /F1 10 Tf 1 0 0 1 72 770 Tm (A running header of this paper with several words) Tj ET\n",
    );
    for (font, x, y, text) in rows {
        out.push_str(&format!(
            "BT /{font} 10 Tf 1 0 0 1 {x} {y} Tm ({text}) Tj ET\n"
        ));
    }
    out.push_str("BT /F1 10 Tf 1 0 0 1 300 30 Tm (9) Tj ET\n");
    out
}

/// The display equations of several pages.
fn displays(pages: &[String]) -> Vec<omniattach::documents::pdf_equations::PdfEquation> {
    let pages: Vec<&str> = pages.iter().map(String::as_str).collect();
    omniattach::documents::Pdf::new("pages.pdf", &pdf_pages(&pages), &Options::default())
        .equations(None)
        .unwrap()
        .equations
        .into_iter()
        .filter(|e| e.display)
        .collect()
}

/// A prose line (font, x, y, text) placed above an equation.
const PROSE: (&str, f64, f64, &str) = (
    "F1",
    72.0,
    700.0,
    "This paragraph explains the following equation in plain words.",
);

/// A display over three pages is one equation.
#[test]
fn display_over_three_pages_is_one_equation() {
    let found = displays(&[
        page(&[
            PROSE,
            ("F2", 200.0, 80.0, "a"),
            ("F3", 212.0, 80.0, "="),
            ("F2", 224.0, 80.0, "b"),
            ("F3", 232.0, 80.0, "+"),
        ]),
        // The middle page holds only the continued display.
        page(&[
            ("F3", 212.0, 720.0, "="),
            ("F2", 224.0, 720.0, "c"),
            ("F3", 212.0, 706.0, "="),
            ("F2", 224.0, 706.0, "d"),
            ("F3", 232.0, 706.0, "+"),
        ]),
        page(&[
            ("F3", 212.0, 720.0, "="),
            ("F2", 224.0, 720.0, "e"),
            ("F1", 450.0, 720.0, "(7)"),
            (PROSE.0, PROSE.1, 690.0, PROSE.3),
        ]),
    ]);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert_eq!(
        found[0].latex,
        r"\begin{aligned}a&=b+ \\ &=c \\ &=d+ \\ &=e\end{aligned}"
    );
    assert_eq!((found[0].page, found[0].end_page), (1, Some(3)));
    assert_eq!(found[0].number.as_deref(), Some("7"));
}

/// Aligned rows join across a page break.
#[test]
fn aligned_relations_join_across_a_page_break() {
    let rows = |x: f64| {
        displays(&[
            page(&[
                PROSE,
                ("F2", 200.0, 80.0, "a"),
                ("F3", 212.0, 80.0, "="),
                ("F2", 224.0, 80.0, "b"),
            ]),
            page(&[
                ("F2", x - 12.0, 720.0, "c"),
                ("F3", x, 720.0, "="),
                ("F2", x + 12.0, 720.0, "d"),
                ("F1", 450.0, 720.0, "(8)"),
                (PROSE.0, PROSE.1, 690.0, PROSE.3),
            ]),
        ])
    };
    // `=` in the same column: one `align` broken by the page.
    let joined = rows(212.0);
    assert_eq!(joined.len(), 1, "{joined:#?}");
    assert_eq!(joined[0].latex, r"\begin{aligned}a&=b \\ c&=d\end{aligned}");
    assert_eq!(joined[0].number.as_deref(), Some("8"));
    // Different columns and no operator at the break: two equations.
    assert_eq!(rows(260.0).len(), 2);
}

/// A number placed below a long row is attached.
#[test]
fn number_set_below_a_long_row_is_attached() {
    // TeX moves `(6)` to the next line when the row reaches the margin.
    let content = "\
BT /F1 10 Tf 1 0 0 1 72 700 Tm (This paragraph explains the following equation in plain words.) Tj ET
BT /F2 10 Tf 1 0 0 1 200 600 Tm (x) Tj ET
BT /F3 10 Tf 1 0 0 1 212 600 Tm (=) Tj ET
BT /F2 10 Tf 1 0 0 1 224 600 Tm (yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy) Tj ET
BT /F1 10 Tf 1 0 0 1 450 586 Tm ((6)) Tj ET
BT /F1 10 Tf 1 0 0 1 72 560 Tm (The paragraph after the equation goes on in plain words.) Tj ET
";
    let found = scan(content);
    let displays: Vec<_> = found.equations.iter().filter(|e| e.display).collect();
    assert_eq!(displays.len(), 1, "{displays:#?}");
    assert_eq!(displays[0].number.as_deref(), Some("6"));
}

/// Images on their own line are equation candidates.
#[test]
fn standalone_images_are_equation_candidates() {
    let content = "\
BT /F1 10 Tf 1 0 0 1 72 700 Tm (This paragraph explains the following equation in plain words.) Tj ET
q 120 0 0 20 200 600 cm /Im Do Q
BT /F1 10 Tf 1 0 0 1 450 606 Tm ((3)) Tj ET
BT /F1 10 Tf 1 0 0 1 72 560 Tm (Click the) Tj ET
q 12 0 0 9 112 559 cm /Im Do Q
BT /F1 10 Tf 1 0 0 1 128 560 Tm (icon to open the settings of the viewer.) Tj ET
q 300 0 0 200 100 300 cm /Im Do Q
";
    let found = scan(content);
    let images: Vec<_> = found
        .equations
        .iter()
        .filter(|e| e.image_sequence.is_some())
        .collect();
    assert_eq!(images.len(), 1, "{:#?}", found.equations);
    assert_eq!(images[0].number.as_deref(), Some("3"));
    assert!(images[0].latex.is_empty());
    assert!(images[0].warnings[0].contains("formula worker"));
}

/// With a formula recognizer, an image equation becomes an equation block
/// where the image was drawn; an image drawn elsewhere too stays an asset.
#[test]
fn conversion_recognizes_image_equations() {
    use omniattach::Format;
    use omniattach::documents::{BlockKind, PdfFormula, extract_as};
    use std::sync::{Arc, Mutex};
    let content = "\
BT /F1 10 Tf 1 0 0 1 72 700 Tm (This paragraph explains the following equation in plain words.) Tj ET
q 120 0 0 20 200 600 cm /Im Do Q
BT /F1 10 Tf 1 0 0 1 450 606 Tm ((3)) Tj ET
BT /F1 10 Tf 1 0 0 1 72 560 Tm (The text after the equation continues the argument here.) Tj ET
";
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let options = Options {
        pdf_formula: Some(PdfFormula(Arc::new(move |images| {
            log.lock()
                .unwrap()
                .extend(images.iter().map(|i| (i.page, i.media_type.clone())));
            Ok(images
                .iter()
                .map(|_| Ok(r"\[ E=mc^2 \]".to_string()))
                .collect())
        }))),
        ..Options::default()
    };
    let doc = extract_as("math.pdf", &pdf(content), Format::Pdf, &options).unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![(1, "image/png".to_string())]);
    let kinds: Vec<_> = doc.blocks.iter().map(|b| &b.kind).collect();
    assert!(
        matches!(
            kinds[..],
            [
                BlockKind::Paragraph,
                BlockKind::Equation { .. },
                BlockKind::Paragraph
            ]
        ),
        "{kinds:?}"
    );
    let markdown = doc.to_markdown();
    assert!(markdown.contains("$$\nE=mc^2 \\tag{3}\n$$"), "{markdown}");
    assert!(doc.assets.is_empty());
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.code == "PDF_IMAGE_EQUATIONS")
    );

    // Recognizer failure: the image stays.
    let failing = Options {
        pdf_formula: Some(PdfFormula(Arc::new(|images| {
            Ok(images.iter().map(|_| Err("no model".to_string())).collect())
        }))),
        ..Options::default()
    };
    let doc = extract_as("math.pdf", &pdf(content), Format::Pdf, &failing).unwrap();
    assert!(
        doc.blocks
            .iter()
            .all(|b| !matches!(b.kind, BlockKind::Equation { .. }))
    );
}

/// Prose is not an equation and bad pages are rejected.
#[test]
fn prose_and_bad_pages_are_rejected() {
    let prose =
        "BT /F1 10 Tf 1 0 0 1 72 500 Tm (Plain words without any math at all, x = 3.) Tj ET\n";
    assert!(scan(prose).equations.iter().all(|e| !e.display));
    let err = omniattach::documents::Pdf::new("math.pdf", &pdf(prose), &Options::default())
        .equations(Some(2));
    assert!(err.is_err());
}

/// The equations of a sample PDF from `OMNIATTACH_EQUATION_SAMPLES`.
fn sample(name: &str) -> PdfEquationScan {
    let dir = std::env::var("OMNIATTACH_EQUATION_SAMPLES")
        .expect("OMNIATTACH_EQUATION_SAMPLES points at the sample directory");
    let options = Options::default();
    let bytes =
        omniattach::documents::read_file(std::path::Path::new(&dir).join(name), &options).unwrap();
    omniattach::documents::Pdf::new(name, &bytes, &options)
        .equations(None)
        .unwrap()
}

/// The LaTeX of the equation with this number.
fn numbered<'a>(scan: &'a PdfEquationScan, number: &str) -> &'a str {
    &scan
        .equations
        .iter()
        .find(|e| e.number.as_deref() == Some(number))
        .unwrap_or_else(|| panic!("equation ({number}) not found"))
        .latex
}

/// Equations of "Attention Is All You Need" (sample).
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn attention_paper() {
    let s = sample("arxiv-1706.03762.pdf");
    assert_eq!(
        numbered(&s, "1"),
        r"\mathrm{Attention}(Q,K,V)=\mathrm{softmax}(\frac{QK^T}{\sqrt{d_k}})V"
    );
    assert_eq!(
        numbered(&s, "2"),
        r"\mathrm{FFN}(x)=\max(0,xW_1+b_1)W_2+b_2"
    );
}

/// Equations of the DDPM paper (sample).
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn ddpm_paper() {
    let s = sample("arxiv-2006.11239.pdf");
    assert_eq!(
        numbered(&s, "1"),
        r"p_{\theta}(\mathbf{x}_{0:T}):=p(\mathbf{x}_T)\prod_{t=1}^Tp_{\theta}(\mathbf{x}_{t-1}|\mathbf{x}_t),\qquad p_{\theta}(\mathbf{x}_{t-1}|\mathbf{x}_t):=\mathcal{N}(\mathbf{x}_{t-1};\boldsymbol{\mu}_{\theta}(\mathbf{x}_t,t),\boldsymbol{\Sigma}_{\theta}(\mathbf{x}_t,t))"
    );
    assert_eq!(
        numbered(&s, "4"),
        r"q(\mathbf{x}_t|\mathbf{x}_0)=\mathcal{N}(\mathbf{x}_t;\sqrt{\bar{\alpha}_t}\mathbf{x}_0,(1-\bar{\alpha}_t)\mathbf{I})"
    );
    assert_eq!(
        numbered(&s, "14"),
        r"L_{\mathrm{simple}}(\theta):=\mathbb{E}_{t,\mathbf{x}_0,\boldsymbol{\epsilon}}[\|\boldsymbol{\epsilon}-\boldsymbol{\epsilon}_{\theta}(\sqrt{\bar{\alpha}_t}\mathbf{x}_0+\sqrt{1-\bar{\alpha}_t}\boldsymbol{\epsilon},t)\|^2]"
    );
    // Three `\underbrace` terms (TeX brace rules) and `cases` blocks.
    assert_eq!(numbered(&s, "5").matches(r"\underbrace{").count(), 3);
    assert!(numbered(&s, "5").contains(r"}_{L_{t-1}}"));
    let eq13 = numbered(&s, "13");
    assert!(
        eq13.starts_with(r"\begin{aligned}p_{\theta}(\mathbf{x}_0|\mathbf{x}_1)&="),
        "{eq13}"
    );
    assert_eq!(eq13.matches(r"\begin{cases}").count(), 2, "{eq13}");
    // (22) starts page 14; its number sits below the long row.
    assert!(numbered(&s, "22").starts_with(r"=\mathbb{E}_q[D_{\mathrm{KL}}"));
    let numbers = s.equations.iter().filter(|e| e.number.is_some()).count();
    assert_eq!(numbers, 26, "{numbers} numbered equations");
}

/// The long Adam proof is one aligned block (sample).
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn adam_long_proof_is_one_aligned_block() {
    let s = sample("arxiv-1412.6980.pdf");
    assert!(
        s.equations.iter().any(|e| e.page == 13
            && e.latex.starts_with(
                r"\begin{aligned}\sum_{t=1}^T\frac{\hat{m}_{t,i}^2}{\sqrt{t\hat{v}_{t,i}}}&="
            )
            && e.latex
                .contains(r"\frac{\sqrt{1-\beta_2^T}}{(1-\beta_1^T)^2}")),
        "{:#?}",
        s.equations
            .iter()
            .filter(|e| e.page == 13)
            .map(|e| &e.latex)
            .collect::<Vec<_>>()
    );
}

/// `image-equations.pdf` from `tools/equations/image_equations.py build`:
/// 20 numbered equation images between prose, an inline icon and a figure.
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn equation_images_are_detected_with_numbers() {
    let s = sample("image-equations.pdf");
    let images: Vec<_> = s
        .equations
        .iter()
        .filter(|e| e.image_sequence.is_some())
        .collect();
    assert_eq!(images.len(), 20, "{images:#?}");
    for (k, e) in images.iter().enumerate() {
        assert_eq!(e.number.as_deref(), Some((k + 1).to_string().as_str()));
    }
}

/// Equations of the VAE paper (sample).
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn vae_paper() {
    let s = sample("arxiv-1312.6114.pdf");
    assert_eq!(
        numbered(&s, "9"),
        r"\log q_{\boldsymbol{\phi}}(\mathbf{z}|\mathbf{x}^{(i)})=\log\mathcal{N}(\mathbf{z};\boldsymbol{\mu}^{(i)},\boldsymbol{\sigma}^{2(i)}\mathbf{I})"
    );
}

/// dvips rules and dotted numbers are handled (sample).
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn dvips_rules_and_dotted_numbers() {
    let s = sample("arxiv-hep-th-9711200.pdf");
    assert_eq!(
        numbered(&s, "2.1"),
        r"U\equiv\frac{r}{\alpha'}=\mathrm{fixed}."
    );
}

/// Math rendered by a browser is read (sample).
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn browser_mathml_rendering() {
    let s = sample("wiki-maxwell.pdf");
    assert!(
        s.equations
            .iter()
            .any(|e| e.latex == r"Q=\iiint_{\Omega}\rho dV,"),
        "{:#?}",
        s.equations.iter().map(|e| &e.latex).collect::<Vec<_>>()
    );
}

/// Ordinary conversion: the display becomes an equation block; the inline
/// math is `$...$` in Markdown and plain text elsewhere.
#[test]
fn conversion_writes_display_equations_as_latex() {
    use omniattach::Format;
    use omniattach::documents::{BlockKind, extract_as};
    let doc = extract_as("math.pdf", &pdf(DISPLAY), Format::Pdf, &Options::default()).unwrap();
    let markdown = doc.to_markdown();
    assert!(
        markdown.contains("$$\nx^2=\\frac{a}{b}+\\sqrt{y} \\tag{1}\n$$"),
        "{markdown}"
    );
    assert!(
        markdown.starts_with("This paragraph explains"),
        "{markdown}"
    );
    assert!(markdown.contains("Let $x=3$ be the value"), "{markdown}");
    assert!(doc.to_text().contains("Let x = 3 be the value"));
    let prose = doc.blocks.iter().find(|b| !b.math.is_empty()).unwrap();
    let math = &prose.math[0];
    assert_eq!(&prose.text[math.start..math.end], "x = 3");
    assert_eq!(math.latex, "x=3");
    assert!(!markdown.contains("(1)"), "number is the tag: {markdown}");
    let equation = doc
        .blocks
        .iter()
        .find(|b| matches!(b.kind, BlockKind::Equation { .. }))
        .unwrap();
    assert_eq!(
        equation.kind,
        BlockKind::Equation {
            number: Some("1".into())
        }
    );
    assert_eq!(equation.source.page, Some(1));
    assert!(doc.to_text().contains("x^2=\\frac{a}{b}+\\sqrt{y} (1)"));
    assert!(doc.diagnostics.iter().any(|d| d.code == "PDF_ELEMENTS"));

    let no_inline = Options {
        pdf_inline_math: false,
        ..Options::default()
    };
    let text = extract_as("math.pdf", &pdf(DISPLAY), Format::Pdf, &no_inline).unwrap();
    assert!(text.blocks.iter().all(|b| b.math.is_empty()));
    assert!(text.to_markdown().contains("Let x = 3 be the value"));

    let off = Options {
        pdf_equations: false,
        ..Options::default()
    };
    let plain = extract_as("math.pdf", &pdf(DISPLAY), Format::Pdf, &off).unwrap();
    assert!(!plain.to_markdown().contains("$$"));
    assert!(
        plain
            .blocks
            .iter()
            .all(|b| !matches!(b.kind, BlockKind::Equation { .. }))
    );
}

/// Around inline math, Markdown escapes `$` and the usual specials; inside
/// it the LaTeX is written as is. De-hyphenation keeps the span on its text.
#[test]
fn inline_math_markdown_escapes_the_prose_around_it() {
    use omniattach::Format;
    use omniattach::documents::extract_as;
    let content = "\
BT /F1 10 Tf 1 0 0 1 72 500 Tm (It costs $5 per item_a; let ) Tj ET
BT /F2 10 Tf 1 0 0 1 199 500 Tm (x) Tj ET
BT /F1 10 Tf 1 0 0 1 205 500 Tm ( = 3 be the num-) Tj ET
BT /F1 10 Tf 1 0 0 1 72 488 Tm (ber of items.) Tj ET
";
    let doc = extract_as("math.pdf", &pdf(content), Format::Pdf, &Options::default()).unwrap();
    let markdown = doc.to_markdown();
    assert!(
        markdown.contains("It costs \\$5 per item\\_a; let $x=3$ be the number\nof items."),
        "{markdown}"
    );
    let block = doc.blocks.iter().find(|b| !b.math.is_empty()).unwrap();
    let math = &block.math[0];
    assert_eq!(&block.text[math.start..math.end], "x = 3");
}

/// DDPM converted to Markdown: all 26 numbered displays become tagged
/// equation blocks, in order, and the results table is a table.
#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn ddpm_conversion_has_numbered_equations_and_tables() {
    let dir =
        std::env::var("OMNIATTACH_EQUATION_SAMPLES").expect("set OMNIATTACH_EQUATION_SAMPLES");
    let doc = omniattach::documents::extract(
        std::path::Path::new(&dir).join("arxiv-2006.11239.pdf"),
        &Options::default(),
    )
    .unwrap();
    let numbers: Vec<String> = doc
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            omniattach::documents::BlockKind::Equation { number } => number.clone(),
            _ => None,
        })
        .collect();
    let expected: Vec<String> = (1..=26).map(|n| n.to_string()).collect();
    assert_eq!(numbers, expected);
    let markdown = doc.to_markdown();
    assert!(
        markdown.contains("| Model | IS | FID | NLL Test (Train) |"),
        "{markdown}"
    );
    assert!(
        markdown.contains(r"q(\mathbf{x}_t|\mathbf{x}_0)=\mathcal{N}"),
        "{markdown}"
    );
}
