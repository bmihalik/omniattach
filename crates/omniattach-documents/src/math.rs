// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Office and web math to LaTeX: OMML (Word, PowerPoint) and MathML (ODF
//! formula objects, EPUB/HTML). Both are trees of layout elements, so the
//! converters map element to LaTeX construct and character to command; the
//! character tables are shared with the PDF equation rebuild.
// OMML is read only with the office feature and some tables only by the
// PDF equation rebuild; leaner builds compile the module without them.
#![cfg_attr(
    not(all(feature = "office", feature = "pdf")),
    allow(dead_code, unused_imports)
)]
pub(crate) mod chars;

mod mathml;

mod omml;

pub(crate) use mathml::{MathNode, mathml_latex, mathml_text};
pub(crate) use omml::{M as OMML, omml_latex, omml_text};

use chars::{FUNCTIONS, Style, symbol};

/// Most nesting accepted before the rest of a formula is dropped, so a
/// hostile document cannot overflow the stack.
pub(crate) const MAX_DEPTH: usize = 64;

/// LaTeX being assembled; a command followed by a letter gets a space.
#[derive(Default)]
struct Out(String);

impl Out {
    /// Appends a LaTeX token, adding a space when a command would otherwise run into a letter.
    fn push(&mut self, token: &str) {
        if token.is_empty() {
            return;
        }
        let tail_is_command = {
            let letters = self.0.trim_end_matches(|c: char| c.is_ascii_alphabetic());
            letters.len() < self.0.len() && letters.ends_with('\\')
        };
        if tail_is_command && token.starts_with(|c: char| c.is_ascii_alphabetic()) {
            self.0.push(' ');
        }
        self.0.push_str(token);
    }

    /// The collected LaTeX, trimmed.
    fn finish(self) -> String {
        self.0.trim().to_owned()
    }
}

/// `{body}`, or `body` alone for one letter or digit.
fn group(body: &str) -> String {
    let mut chars = body.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => body.to_owned(),
        _ => format!("{{{body}}}"),
    }
}

/// Text of a token: function names become `\sin`, other upright words
/// `\mathrm{..}`, characters their commands.
fn token(text: &str, upright: bool) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    if text.chars().count() > 1 && text.chars().all(|c| c.is_ascii_alphabetic()) {
        if FUNCTIONS.contains(&text) {
            return format!("\\{text}");
        }
        if upright {
            return format!("\\mathrm{{{text}}}");
        }
    }
    let style = if upright {
        Style::Upright
    } else {
        Style::Italic
    };
    let mut out = Out::default();
    for c in text.chars() {
        if c.is_whitespace() {
            continue;
        }
        out.push(&symbol(c, style));
    }
    out.finish()
}

/// `\left` / `\right` delimiter for a fence character (`.` for none).
fn fence(c: Option<char>) -> String {
    match c {
        None => ".".into(),
        Some('{') => r"\{".into(),
        Some('}') => r"\}".into(),
        Some('⟨' | '〈') => r"\langle".into(),
        Some('⟩' | '〉') => r"\rangle".into(),
        Some('‖') => r"\|".into(),
        Some('⌈') => r"\lceil".into(),
        Some('⌉') => r"\rceil".into(),
        Some('⌊') => r"\lfloor".into(),
        Some('⌋') => r"\rfloor".into(),
        Some(c) => symbol(c, Style::Upright),
    }
}

/// `\hat`, `\bar`, ... for an accent character, also as an over-script.
fn accent(c: char) -> Option<&'static str> {
    match c {
        '→' | '⃗' => Some(r"\vec"),
        '‾' | '¯' | '̅' | '_' => Some(r"\bar"),
        '~' => Some(r"\tilde"),
        _ => chars::accent(&c.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The LaTeX of an OMML fragment wrapped in `m:oMath`.
    fn omml(xml: &str) -> String {
        let wrapped = format!(
            "<m:oMath xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\">{xml}</m:oMath>"
        );
        let doc = roxmltree::Document::parse(&wrapped).unwrap();
        omml_latex(doc.root_element())
    }

    /// The LaTeX of a MathML string.
    fn mathml(xml: &str) -> String {
        let doc = roxmltree::Document::parse(xml).unwrap();
        mathml_latex(&MathNode::from_xml(doc.root_element()))
    }

    /// OMML scripts, fractions, radicals, n-ary operators, delimiters, functions and accents
    /// convert.
    #[test]
    fn omml_scripts_fractions_and_operators() {
        let r = |t: &str| format!("<m:r><m:t>{t}</m:t></m:r>");
        let p = |t: &str| format!("<m:r><m:rPr><m:sty m:val=\"p\"/></m:rPr><m:t>{t}</m:t></m:r>");
        let sup = format!(
            "{}{}{}<m:sSup><m:e>{}</m:e><m:sup>{}</m:sup></m:sSup>",
            r("E"),
            p("="),
            r("m"),
            r("c"),
            r("2")
        );
        assert_eq!(omml(&sup), "E=mc^2");
        let frac = format!(
            "<m:f><m:num>{}</m:num><m:den><m:rad><m:radPr><m:degHide m:val=\"on\"/></m:radPr><m:deg/><m:e>{}{}{}</m:e></m:rad></m:den></m:f>",
            r("x"),
            r("1"),
            p("+"),
            r("x")
        );
        assert_eq!(omml(&frac), r"\frac{x}{\sqrt{1+x}}");
        let sum = format!(
            "<m:nary><m:naryPr><m:chr m:val=\"∑\"/></m:naryPr><m:sub>{}{}{}</m:sub><m:sup>{}</m:sup><m:e>{}</m:e></m:nary>",
            r("n"),
            p("="),
            r("1"),
            p("∞"),
            r("a")
        );
        assert_eq!(omml(&sum), r"\sum_{n=1}^{\infty}a");
        let int = format!(
            "<m:nary><m:sub>{}</m:sub><m:sup>{}</m:sup><m:e>{}</m:e></m:nary>",
            r("0"),
            r("1"),
            r("f")
        );
        assert_eq!(omml(&int), r"\int_0^1f");
        let delim = format!(
            "<m:d><m:dPr><m:begChr m:val=\"[\"/><m:endChr m:val=\"]\"/></m:dPr><m:e>{}</m:e></m:d>",
            r("x")
        );
        assert_eq!(omml(&delim), r"\left[x\right]");
        let func = format!(
            "<m:func><m:fName>{}</m:fName><m:e>{}</m:e></m:func>",
            p("sin"),
            r("θ")
        );
        assert_eq!(omml(&func), r"\sin\theta");
        let acc = format!("<m:acc><m:e>{}</m:e></m:acc>", r("x"));
        assert_eq!(omml(&acc), r"\hat{x}");
    }

    /// MathML uses its TeX annotation when present and converts the layout otherwise.
    #[test]
    fn mathml_with_and_without_tex_annotation() {
        let ns = "xmlns=\"http://www.w3.org/1998/Math/MathML\"";
        assert_eq!(
            mathml(&format!(
                "<math {ns}><mrow><mi>E</mi><mo>=</mo><mi>m</mi><msup><mi>c</mi><mn>2</mn></msup></mrow></math>"
            )),
            "E=mc^2"
        );
        assert_eq!(
            mathml(&format!(
                "<math {ns}><semantics><mrow><mi>x</mi></mrow><annotation encoding=\"application/x-tex\">x_{{1}}</annotation></semantics></math>"
            )),
            "x_{1}"
        );
        assert_eq!(
            mathml(&format!(
                "<math {ns}><munderover><mo>∑</mo><mrow><mi>n</mi><mo>=</mo><mn>1</mn></mrow><mi>∞</mi></munderover><mfrac><mn>1</mn><msup><mi>n</mi><mn>2</mn></msup></mfrac></math>"
            )),
            r"\sum_{n=1}^{\infty}\frac{1}{n^2}"
        );
        assert_eq!(
            mathml(&format!(
                "<math {ns}><msqrt><mi>x</mi></msqrt><mover><mi>v</mi><mo>→</mo></mover><mi>sin</mi></math>"
            )),
            r"\sqrt{x}\vec{v}\sin"
        );
    }
}
