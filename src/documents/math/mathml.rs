// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Presentation MathML to LaTeX. Works on [`MathNode`], a small owned
//! tree that both the XML reader (ODF formula objects) and the HTML reader
//! (EPUB) can build. A TeX annotation, when present, is used as is.
use super::{MAX_DEPTH, Out, accent, fence, group, token};

/// MathML element or text, namespace-free (local names).
#[derive(Debug, Clone)]
pub(crate) enum MathNode {
    /// An element with its attributes and children.
    Element {
        /// Local name, such as `mfrac`.
        name: String,
        /// Attributes as name and value pairs.
        attrs: Vec<(String, String)>,
        /// Child nodes.
        children: Vec<MathNode>,
    },
    /// Text content.
    Text(String),
}

impl MathNode {
    /// From an XML element (any namespace; local names are used).
    pub(crate) fn from_xml(node: roxmltree::Node<'_, '_>) -> Self {
        Self::from_xml_depth(node, 0)
    }

    /// Copies an XML element and its children, stopping below the depth limit.
    fn from_xml_depth(node: roxmltree::Node<'_, '_>, depth: usize) -> Self {
        if node.is_text() {
            return Self::Text(node.text().unwrap_or("").to_owned());
        }
        let children = if depth > MAX_DEPTH {
            Vec::new()
        } else {
            node.children()
                .filter(|c| c.is_element() || c.is_text())
                .map(|c| Self::from_xml_depth(c, depth + 1))
                .collect()
        };
        Self::Element {
            name: node.tag_name().name().to_owned(),
            attrs: node
                .attributes()
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect(),
            children,
        }
    }

    /// The local element name, without prefix.
    fn name(&self) -> &str {
        match self {
            Self::Element { name, .. } => name.rsplit(':').next().unwrap_or(name),
            Self::Text(_) => "",
        }
    }

    /// An attribute value by name, with or without prefix.
    fn attr(&self, key: &str) -> Option<&str> {
        match self {
            Self::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key || k.rsplit(':').next() == Some(key))
                .map(|(_, v)| v.as_str()),
            Self::Text(_) => None,
        }
    }

    /// The child elements, text nodes skipped.
    fn elements(&self) -> Vec<&MathNode> {
        match self {
            Self::Element { children, .. } => children
                .iter()
                .filter(|c| matches!(c, Self::Element { .. }))
                .collect(),
            Self::Text(_) => Vec::new(),
        }
    }

    /// All text inside the node.
    fn text(&self) -> String {
        match self {
            Self::Text(t) => t.clone(),
            Self::Element { children, .. } => children.iter().map(Self::text).collect(),
        }
    }

    /// `display="block"` on the `math` element.
    pub(crate) fn is_block(&self) -> bool {
        self.attr("display") == Some("block") || self.attr("mode") == Some("display")
    }
}

/// Plain text of the formula without annotations.
pub(crate) fn mathml_text(node: &MathNode) -> String {
    match node {
        MathNode::Text(t) => t.trim().to_owned(),
        MathNode::Element { children, .. } => {
            if matches!(node.name(), "annotation" | "annotation-xml") {
                return String::new();
            }
            children.iter().map(mathml_text).collect()
        }
    }
}

/// LaTeX of a `math` (or any MathML) element.
pub(crate) fn mathml_latex(node: &MathNode) -> String {
    if let Some(tex) = tex_annotation(node, 0) {
        return tex;
    }
    convert(node, 0)
}

/// The TeX annotation (`application/x-tex`) inside a formula, if any.
fn tex_annotation(node: &MathNode, depth: usize) -> Option<String> {
    if depth > MAX_DEPTH {
        return None;
    }
    if node.name() == "annotation"
        && node
            .attr("encoding")
            .is_some_and(|e| matches!(e, "application/x-tex" | "TeX" | "LaTeX" | "text/x-latex"))
    {
        let tex = node.text().trim().to_owned();
        return (!tex.is_empty()).then_some(tex);
    }
    node.elements()
        .into_iter()
        .find_map(|c| tex_annotation(c, depth + 1))
}

/// The LaTeX of several nodes in a row.
fn seq(nodes: &[&MathNode], depth: usize) -> String {
    let mut out = Out::default();
    for n in nodes {
        out.push(&convert(n, depth + 1));
    }
    out.finish()
}

/// The LaTeX of the child element at `index`.
fn arg(node: &MathNode, index: usize, depth: usize) -> String {
    node.elements()
        .get(index)
        .map_or_else(String::new, |c| convert(c, depth + 1))
}

/// Base of a script, braced when more than one token.
fn base(node: &MathNode, depth: usize) -> String {
    let e = arg(node, 0, depth);
    let simple = e.chars().count() == 1
        || (e.starts_with('\\') && e[1..].chars().all(|c| c.is_ascii_alphabetic()));
    if simple { e } else { format!("{{{e}}}") }
}

/// True when the node is a large operator (sum, integral, ...) or a limit word, whose scripts
/// go under and over it.
fn big_operator(node: Option<&&MathNode>) -> bool {
    node.is_some_and(|n| {
        n.name() == "mo" && super::chars::big_operator(n.text().trim())
            || matches!(n.text().trim(), "lim" | "max" | "min" | "sup" | "inf")
    })
}

/// The LaTeX of one MathML element: tokens, scripts, fractions, roots, accents, fences, tables
/// and enclosures.
fn convert(node: &MathNode, depth: usize) -> String {
    if depth > MAX_DEPTH {
        return String::new();
    }
    let kids = node.elements();
    match node.name() {
        "" => String::new(),
        "annotation" | "annotation-xml" | "none" | "mprescripts" | "mphantom" => String::new(),
        "semantics" => kids
            .first()
            .map_or_else(String::new, |c| convert(c, depth + 1)),
        "mi" => {
            let text = node.text();
            let upright =
                node.attr("mathvariant") == Some("normal") || text.trim().chars().count() > 1;
            let t = token(&text, upright);
            match node.attr("mathvariant") {
                Some("bold") => format!("\\mathbf{{{t}}}"),
                Some("double-struck") => format!("\\mathbb{{{t}}}"),
                Some("script") => format!("\\mathcal{{{t}}}"),
                Some("fraktur") => format!("\\mathfrak{{{t}}}"),
                _ => t,
            }
        }
        "mn" => token(&node.text(), true),
        "mo" => {
            let text = node.text();
            let t = text.trim();
            if t.chars().count() > 1 && t.chars().all(|c| c.is_ascii_alphabetic()) {
                return token(t, true);
            }
            token(t, true)
        }
        "mtext" | "ms" => {
            let t = node.text().trim().replace(['{', '}', '\\'], "");
            if t.is_empty() {
                String::new()
            } else {
                format!("\\text{{{t}}}")
            }
        }
        "mspace" => String::new(),
        "msup" => format!("{}^{}", base(node, depth), group(&arg(node, 1, depth))),
        "msub" => format!("{}_{}", base(node, depth), group(&arg(node, 1, depth))),
        "msubsup" => format!(
            "{}_{}^{}",
            base(node, depth),
            group(&arg(node, 1, depth)),
            group(&arg(node, 2, depth))
        ),
        "mfrac" => {
            let (num, den) = (arg(node, 0, depth), arg(node, 1, depth));
            if node
                .attr("linethickness")
                .is_some_and(|t| t.trim_start_matches('0').is_empty() || t == "0px" || t == "0pt")
            {
                format!("\\genfrac{{}}{{}}{{0pt}}{{}}{{{num}}}{{{den}}}")
            } else {
                format!("\\frac{{{num}}}{{{den}}}")
            }
        }
        "msqrt" => format!("\\sqrt{{{}}}", seq(&kids, depth)),
        "mroot" => format!("\\sqrt[{}]{{{}}}", arg(node, 1, depth), arg(node, 0, depth)),
        "mover" | "munder" | "munderover" => {
            let e = arg(node, 0, depth);
            let first = kids.first();
            let (under, over) = match node.name() {
                "mover" => (None, Some(1)),
                "munder" => (Some(1), None),
                _ => (Some(1), Some(2)),
            };
            if big_operator(first) {
                let mut out = e;
                if let Some(i) = under {
                    out.push_str(&format!("_{}", group(&arg(node, i, depth))));
                }
                if let Some(i) = over {
                    out.push_str(&format!("^{}", group(&arg(node, i, depth))));
                }
                return out;
            }
            if node.name() == "mover" {
                let mark = kids.get(1).map(|k| k.text()).unwrap_or_default();
                let mut chars = mark.trim().chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    if c == '⏞' {
                        return format!("\\overbrace{{{e}}}");
                    }
                    if let Some(cmd) = accent(c) {
                        return format!("{cmd}{{{e}}}");
                    }
                }
                return format!("\\overset{{{}}}{{{e}}}", arg(node, 1, depth));
            }
            if node.name() == "munder" {
                if kids.get(1).is_some_and(|k| k.text().trim() == "⏟") {
                    return format!("\\underbrace{{{e}}}");
                }
                return format!("\\underset{{{}}}{{{e}}}", arg(node, 1, depth));
            }
            format!(
                "\\underset{{{}}}{{\\overset{{{}}}{{{e}}}}}",
                arg(node, 1, depth),
                arg(node, 2, depth)
            )
        }
        "mfenced" => {
            let open = node.attr("open").unwrap_or("(").chars().next();
            let close = node.attr("close").unwrap_or(")").chars().next();
            let sep = node.attr("separators").unwrap_or(",").trim().to_owned();
            let sep = sep.chars().next().map(String::from).unwrap_or_default();
            let items: Vec<String> = kids.iter().map(|k| convert(k, depth + 1)).collect();
            format!(
                "\\left{}{}\\right{}",
                fence(open),
                items.join(&sep),
                fence(close)
            )
        }
        "mtable" => {
            let rows: Vec<String> = kids
                .iter()
                .filter(|r| matches!(r.name(), "mtr" | "mlabeledtr"))
                .map(|r| {
                    r.elements()
                        .iter()
                        .filter(|c| c.name() == "mtd")
                        .map(|c| seq(&c.elements(), depth))
                        .collect::<Vec<_>>()
                        .join(" & ")
                })
                .collect();
            format!("\\begin{{matrix}}{}\\end{{matrix}}", rows.join(r"\\"))
        }
        "menclose" => {
            let inner = seq(&kids, depth);
            match node.attr("notation") {
                Some(n) if n.contains("box") => format!("\\boxed{{{inner}}}"),
                Some(n) if n.contains("top") => format!("\\overline{{{inner}}}"),
                _ => inner,
            }
        }
        // math, mrow, mstyle, mpadded, merror, and unknown elements.
        _ => seq(&kids, depth),
    }
}
