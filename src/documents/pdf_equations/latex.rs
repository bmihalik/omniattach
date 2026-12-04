// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! LaTeX output for the PDF equation reader: renders layout nodes (rows, scripts,
//! fractions, radicals, delimiters, stacks) and Unicode math characters as LaTeX, with
//! several top-level rows becoming an `aligned` block.

use super::layout::Node;
pub(super) use crate::documents::math::chars::*;

/// Render nodes.
pub(super) fn render(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        node_into(node, &mut out);
    }
    out.trim().to_string()
}

/// Appends a LaTeX token, with a space after a command that would run into a letter.
fn push(out: &mut String, token: &str) {
    if token.is_empty() {
        return;
    }
    // `\alpha` followed by a letter needs a space.
    let tail_is_command = {
        let letters = out.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        letters.len() < out.len() && letters.ends_with('\\')
    };
    if tail_is_command && token.starts_with(|c: char| c.is_ascii_alphabetic()) {
        out.push(' ');
    }
    out.push_str(token);
}

/// The LaTeX of nodes as a script or argument: a single letter or digit as is, anything else in
/// braces.
fn group(nodes: &[Node]) -> String {
    let body = render(nodes);
    let single = {
        let mut chars = body.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii_alphanumeric())
    };
    if single { body } else { format!("{{{body}}}") }
}

/// Writes the LaTeX of one layout node: symbols, words, scripts, fractions, roots, accents,
/// delimiters, braces and row stacks.
fn node_into(node: &Node, out: &mut String) {
    match node {
        Node::Sym(text, style) => {
            for c in text.chars() {
                push(out, &symbol(c, *style));
            }
        }
        Node::Word(word, _) => {
            if FUNCTIONS.contains(&word.as_str()) {
                push(out, &format!("\\{word}"));
            } else if matches!(word.as_str(), "argmax" | "argmin") {
                push(out, &format!("\\operatorname*{{{word}}}"));
            } else {
                push(out, &format!("\\mathrm{{{word}}}"));
            }
        }
        Node::Frac(top, bottom) => push(
            out,
            &format!("\\frac{{{}}}{{{}}}", render(top), render(bottom)),
        ),
        Node::Sqrt(body) => push(out, &format!("\\sqrt{{{}}}", render(body))),
        Node::Over(body) => push(out, &format!("\\overline{{{}}}", render(body))),
        Node::Accent(command, body) => push(out, &format!("{command}{{{}}}", render(body))),
        Node::Scripts { base, sub, sup } => {
            node_into(base, out);
            if !sub.is_empty() {
                out.push('_');
                out.push_str(&group(sub));
            }
            if !sup.is_empty() {
                // Primes render as `'`, not `^{'}`.
                let s = render(sup);
                if !s.is_empty() && s.chars().all(|c| c == '\'') {
                    out.push_str(&s);
                } else {
                    out.push('^');
                    out.push_str(&group(sup));
                }
            }
        }
        Node::Limits { op, lower, upper } => {
            node_into(op, out);
            if !lower.is_empty() {
                out.push('_');
                out.push_str(&group(lower));
            }
            if !upper.is_empty() {
                out.push('^');
                out.push_str(&group(upper));
            }
        }
        Node::Rows(rows) => {
            let body: Vec<String> = rows.iter().map(|r| render(r)).collect();
            push(
                out,
                &format!("\\begin{{matrix}}{}\\end{{matrix}}", body.join(r" \\ ")),
            );
        }
        Node::Cases(rows) => {
            let body: Vec<String> = rows
                .iter()
                .map(|(value, condition)| {
                    let c = render(condition);
                    if c.is_empty() {
                        render(value)
                    } else {
                        format!("{} & {c}", render(value))
                    }
                })
                .collect();
            push(
                out,
                &format!("\\begin{{cases}}{}\\end{{cases}}", body.join(r" \\ ")),
            );
        }
        Node::Underbrace(content, label) => push(
            out,
            &format!("\\underbrace{{{}}}_{{{}}}", render(content), render(label)),
        ),
        Node::Overbrace(content, label) => push(
            out,
            &format!("\\overbrace{{{}}}^{{{}}}", render(content), render(label)),
        ),
        Node::Space => push(out, r"\qquad"),
        Node::Empty => push(out, "{}"),
    }
}

/// A whole equation: several top-level rows become `aligned`.
pub(super) fn equation(nodes: &[Node]) -> String {
    match nodes {
        [Node::Rows(rows)] => aligned(rows),
        _ => render(nodes),
    }
}

/// `\begin{aligned}` with `&` before the first relation of each row.
pub(super) fn aligned(rows: &[Vec<Node>]) -> String {
    let body: Vec<String> = rows
        .iter()
        .map(|row| {
            let at = row.iter().position(|n| {
                matches!(n, Node::Sym(s, _) if s.chars().count() == 1 && s.chars().all(relation))
            });
            match at {
                Some(k) => format!("{}&{}", render(&row[..k]), render(&row[k..])),
                None => render(row),
            }
        })
        .collect();
    format!("\\begin{{aligned}}{}\\end{{aligned}}", body.join(r" \\ "))
}

/// LaTeX for one character in a font style.
#[cfg(test)]
mod tests {
    use super::*;

    /// Letters, digits and Greek letters map to LaTeX in each style.
    #[test]
    fn maps_alphanumerics_greek_and_styles() {
        assert_eq!(symbol('𝑥', Style::Italic), "x");
        assert_eq!(symbol('𝒩', Style::Italic), r"\mathcal{N}");
        assert_eq!(symbol('𝔼', Style::Upright), r"\mathbb{E}");
        assert_eq!(symbol('𝛼', Style::Italic), r"\alpha");
        assert_eq!(symbol('x', Style::Bold), r"\mathbf{x}");
        assert_eq!(symbol('μ', Style::BoldItalic), r"\boldsymbol{\mu}");
        assert_eq!(symbol('≤', Style::Upright), r"\leq");
        assert_eq!(symbol('−', Style::Upright), "-");
    }

    /// A command followed by a letter gets a space.
    #[test]
    fn commands_are_separated_from_letters() {
        let nodes = [
            Node::Sym("α".into(), Style::Italic),
            Node::Sym("x".into(), Style::Italic),
            Node::Word("softmax".into(), Style::Upright),
            Node::Word("log".into(), Style::Upright),
            Node::Sym("p".into(), Style::Italic),
        ];
        assert_eq!(render(&nodes), r"\alpha x\mathrm{softmax}\log p");
    }
}
