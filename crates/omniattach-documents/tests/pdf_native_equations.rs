//! Native-text display equations rebuilt as LaTeX.
//!
//! Real papers are `#[ignore]`d and read from a directory, so the PDFs never
//! enter the repository:
//!
//! ```sh
//! OMNIATTACH_EQUATION_SAMPLES=/path/to/papers \
//!   cargo test -p omniattach-documents --features pdf --test pdf_native_equations -- --ignored
//! ```
//!
//! The directory holds the arXiv PDFs under the names used below
//! (`arxiv-1706.03762.pdf` from <https://arxiv.org/pdf/1706.03762>, ...) and
//! `wiki-maxwell.pdf` (Wikipedia's PDF rendering of "Maxwell's equations").
#![cfg(feature = "pdf")]
use lopdf::{Object, Stream, dictionary};
use omniattach_documents::Options;
use omniattach_documents::pdf_equations::{
    PdfEquationScan, find_pdf_equations, find_pdf_equations_bytes,
};

/// Type1 font without ToUnicode and with flat 0.5 em widths.
fn font(doc: &mut lopdf::Document, base: &str) -> Object {
    let widths: Vec<Object> = (32..=126).map(|_| Object::Integer(500)).collect();
    doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base,
        "FirstChar" => 32, "LastChar" => 126, "Widths" => widths,
    })
    .into()
}

fn pdf(content: &str) -> Vec<u8> {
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
    let stream = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
    let page = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => stream,
        "Resources" => dictionary! {"Font" => fonts},
        "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1},
        ),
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

fn scan(content: &str) -> PdfEquationScan {
    find_pdf_equations_bytes("math.pdf", &pdf(content), None, &Options::default()).unwrap()
}

#[test]
fn display_equation_with_script_fraction_root_and_number() {
    let found = scan(DISPLAY);
    assert_eq!(found.schema_version, "omniattach/pdf-native-equations/0.1");
    assert_eq!(found.equations.len(), 1, "{found:#?}");
    let eq = &found.equations[0];
    assert_eq!(eq.latex, r"x^2=\frac{a}{b}+\sqrt{y}");
    assert_eq!(eq.number.as_deref(), Some("1"));
    assert_eq!(eq.page, 1);
    assert!(eq.text.contains('='), "{}", eq.text);
}

#[test]
fn prose_and_bad_pages_are_rejected() {
    let prose =
        "BT /F1 10 Tf 1 0 0 1 72 500 Tm (Plain words without any math at all, x = 3.) Tj ET\n";
    assert!(scan(prose).equations.is_empty());
    let err = find_pdf_equations_bytes("math.pdf", &pdf(prose), Some(2), &Options::default());
    assert!(err.is_err());
}

fn sample(name: &str) -> PdfEquationScan {
    let dir = std::env::var("OMNIATTACH_EQUATION_SAMPLES")
        .expect("OMNIATTACH_EQUATION_SAMPLES points at the sample directory");
    find_pdf_equations(
        &std::path::Path::new(&dir).join(name),
        None,
        &Options::default(),
    )
    .unwrap()
}

fn numbered<'a>(scan: &'a PdfEquationScan, number: &str) -> &'a str {
    &scan
        .equations
        .iter()
        .find(|e| e.number.as_deref() == Some(number))
        .unwrap_or_else(|| panic!("equation ({number}) not found"))
        .latex
}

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
    let numbers = s.equations.iter().filter(|e| e.number.is_some()).count();
    assert!(numbers >= 24, "{numbers} numbered equations");
}

#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn vae_paper() {
    let s = sample("arxiv-1312.6114.pdf");
    assert_eq!(
        numbered(&s, "9"),
        r"\log q_{\boldsymbol{\phi}}(\mathbf{z}|\mathbf{x}^{(i)})=\log\mathcal{N}(\mathbf{z};\boldsymbol{\mu}^{(i)},\boldsymbol{\sigma}^{2(i)}\mathbf{I})"
    );
}

#[test]
#[ignore = "needs OMNIATTACH_EQUATION_SAMPLES"]
fn dvips_rules_and_dotted_numbers() {
    let s = sample("arxiv-hep-th-9711200.pdf");
    assert_eq!(
        numbered(&s, "2.1"),
        r"U\equiv\frac{r}{\alpha'}=\mathrm{fixed}."
    );
}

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
