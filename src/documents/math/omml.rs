// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Office Math Markup (OMML, `m:oMath`) to LaTeX: fractions, scripts, radicals, n-ary
//! operators, delimiters, functions, limits, accents, bars, boxes, arrays and matrices.
//! Used by the DOCX and PPTX readers.

use super::{MAX_DEPTH, Out, accent, fence, group, token};
use roxmltree::Node;

/// The OMML namespace.
pub(crate) const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// True when `n` is the OMML element `name`.
fn is(n: Node<'_, '_>, name: &str) -> bool {
    n.is_element() && n.has_tag_name((M, name))
}

/// The first OMML child element `name`.
fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| is(*c, name))
}

/// `m:val` of `<Pr><name m:val=".."/>`.
fn prop<'a>(n: Node<'a, '_>, pr: &str, name: &str) -> Option<&'a str> {
    child(n, pr)
        .and_then(|p| child(p, name))
        .map(|c| c.attribute((M, "val")).unwrap_or(""))
}

/// True for an OMML on/off value that means on.
fn on(value: Option<&str>) -> bool {
    matches!(value, Some("on" | "1" | "true" | ""))
}

/// The first character of a value, or `default` when the attribute is missing.
fn first_char(value: Option<&str>, default: Option<char>) -> Option<char> {
    match value {
        Some(v) => v.chars().next(),
        None => default,
    }
}

/// Plain text of an OMML element (its `m:t` runs).
pub(crate) fn omml_text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| is(*n, "t"))
        .filter_map(|n| n.text())
        .collect()
}

/// LaTeX of `m:oMath` or `m:oMathPara` (several equations become
/// `aligned` rows).
pub(crate) fn omml_latex(node: Node<'_, '_>) -> String {
    if is(node, "oMathPara") {
        let rows: Vec<String> = node
            .children()
            .filter(|c| is(*c, "oMath"))
            .map(|m| seq(m, 0))
            .filter(|s| !s.is_empty())
            .collect();
        return match rows.len() {
            0 => String::new(),
            1 => rows.into_iter().next().unwrap_or_default(),
            _ => format!("\\begin{{aligned}}{}\\end{{aligned}}", rows.join(r"\\")),
        };
    }
    seq(node, 0)
}

/// The children of `node` in order.
fn seq(node: Node<'_, '_>, depth: usize) -> String {
    let mut out = Out::default();
    if depth > MAX_DEPTH {
        return String::new();
    }
    for c in node.children().filter(|c| c.is_element()) {
        out.push(&element(c, depth + 1));
    }
    out.finish()
}

/// LaTeX of the child `name` of `node` (empty when absent).
fn part(node: Node<'_, '_>, name: &str, depth: usize) -> String {
    child(node, name).map_or_else(String::new, |c| seq(c, depth))
}

/// The LaTeX of one OMML element: runs, scripts, fractions, radicals, n-ary operators,
/// delimiters, functions, limits, accents, bars, boxes, arrays and matrices.
fn element(n: Node<'_, '_>, depth: usize) -> String {
    let name = n.tag_name().name();
    if n.tag_name().namespace() != Some(M) {
        // `w:r` inside math and other foreign markup: its math children only.
        return seq(n, depth);
    }
    if name.ends_with("Pr") {
        return String::new();
    }
    match name {
        "r" => {
            let text: String = n
                .children()
                .filter(|c| is(*c, "t"))
                .filter_map(|c| c.text())
                .collect();
            let plain = child(n, "rPr").is_some_and(|p| {
                child(p, "nor").is_some() || prop(n, "rPr", "sty").is_some_and(|v| v == "p")
            });
            if child(n, "rPr").is_some_and(|p| child(p, "nor").is_some())
                && text.chars().any(char::is_alphabetic)
                && text.contains(' ')
            {
                return format!("\\text{{{}}}", text.replace(['{', '}', '\\'], ""));
            }
            token(&text, plain)
        }
        "t" => token(n.text().unwrap_or(""), false),
        "sSup" => format!("{}^{}", base(n, depth), group(&part(n, "sup", depth))),
        "sSub" => format!("{}_{}", base(n, depth), group(&part(n, "sub", depth))),
        "sSubSup" => format!(
            "{}_{}^{}",
            base(n, depth),
            group(&part(n, "sub", depth)),
            group(&part(n, "sup", depth))
        ),
        "sPre" => format!(
            "{{}}_{}^{}{}",
            group(&part(n, "sub", depth)),
            group(&part(n, "sup", depth)),
            part(n, "e", depth)
        ),
        "f" => {
            let (num, den) = (part(n, "num", depth), part(n, "den", depth));
            match prop(n, "fPr", "type") {
                Some("lin") | Some("skw") => format!("{}/{}", group(&num), group(&den)),
                Some("noBar") => format!("\\genfrac{{}}{{}}{{0pt}}{{}}{{{num}}}{{{den}}}"),
                _ => format!("\\frac{{{num}}}{{{den}}}"),
            }
        }
        "rad" => {
            let deg = part(n, "deg", depth);
            let e = part(n, "e", depth);
            if on(prop(n, "radPr", "degHide")) || deg.is_empty() {
                format!("\\sqrt{{{e}}}")
            } else {
                format!("\\sqrt[{deg}]{{{e}}}")
            }
        }
        "nary" => {
            let op = first_char(prop(n, "naryPr", "chr"), Some('∫')).unwrap_or('∫');
            let mut out = super::symbol(op, super::Style::Upright);
            let (sub, sup) = (part(n, "sub", depth), part(n, "sup", depth));
            if !on(prop(n, "naryPr", "subHide")) && !sub.is_empty() {
                out.push_str(&format!("_{}", group(&sub)));
            }
            if !on(prop(n, "naryPr", "supHide")) && !sup.is_empty() {
                out.push_str(&format!("^{}", group(&sup)));
            }
            let mut o = Out(out);
            o.push(&part(n, "e", depth));
            o.0
        }
        "d" => {
            let open = first_char(prop(n, "dPr", "begChr"), Some('('));
            let close = first_char(prop(n, "dPr", "endChr"), Some(')'));
            let sep = first_char(prop(n, "dPr", "sepChr"), Some('|'))
                .map(|c| super::symbol(c, super::Style::Upright))
                .unwrap_or_default();
            let items: Vec<String> = n
                .children()
                .filter(|c| is(*c, "e"))
                .map(|e| seq(e, depth))
                .collect();
            let (l, r) = (fence(open), fence(close));
            let mut o = Out(format!("\\left{l}"));
            o.push(&items.join(&sep));
            o.push(&format!("\\right{r}"));
            o.0
        }
        "func" => {
            let mut o = Out(part(n, "fName", depth));
            o.push(&part(n, "e", depth));
            o.0
        }
        "limLow" => {
            let e = part(n, "e", depth);
            let lim = part(n, "lim", depth);
            if e.starts_with('\\') && !e.contains('{') {
                format!("{e}_{}", group(&lim))
            } else {
                format!("\\underset{{{lim}}}{{{e}}}")
            }
        }
        "limUpp" => format!(
            "\\overset{{{}}}{{{}}}",
            part(n, "lim", depth),
            part(n, "e", depth)
        ),
        "acc" => {
            let c = first_char(prop(n, "accPr", "chr"), Some('\u{302}')).unwrap_or('\u{302}');
            let e = part(n, "e", depth);
            match accent(c) {
                Some(cmd) => format!("{cmd}{{{e}}}"),
                None => format!(
                    "\\overset{{{}}}{{{e}}}",
                    super::symbol(c, super::Style::Upright)
                ),
            }
        }
        "bar" => {
            let e = part(n, "e", depth);
            if prop(n, "barPr", "pos") == Some("top") {
                format!("\\overline{{{e}}}")
            } else {
                format!("\\underline{{{e}}}")
            }
        }
        "groupChr" => {
            let e = part(n, "e", depth);
            if prop(n, "groupChrPr", "pos") == Some("top") {
                format!("\\overbrace{{{e}}}")
            } else {
                format!("\\underbrace{{{e}}}")
            }
        }
        "borderBox" => format!("\\boxed{{{}}}", part(n, "e", depth)),
        "eqArr" => {
            let rows: Vec<String> = n
                .children()
                .filter(|c| is(*c, "e"))
                .map(|e| seq(e, depth))
                .collect();
            format!("\\begin{{aligned}}{}\\end{{aligned}}", rows.join(r"\\"))
        }
        "m" => {
            let rows: Vec<String> = n
                .children()
                .filter(|c| is(*c, "mr"))
                .map(|r| {
                    r.children()
                        .filter(|c| is(*c, "e"))
                        .map(|e| seq(e, depth))
                        .collect::<Vec<_>>()
                        .join(" & ")
                })
                .collect();
            format!("\\begin{{matrix}}{}\\end{{matrix}}", rows.join(r"\\"))
        }
        "phant" => {
            if on(prop(n, "phantPr", "show")) {
                part(n, "e", depth)
            } else {
                String::new()
            }
        }
        _ => seq(n, depth),
    }
}

/// The base `m:e` of a script, braced when it is more than one token.
fn base(n: Node<'_, '_>, depth: usize) -> String {
    let e = part(n, "e", depth);
    let simple = e.chars().count() == 1
        || (e.starts_with('\\') && e[1..].chars().all(|c| c.is_ascii_alphabetic()));
    if simple { e } else { format!("{{{e}}}") }
}
