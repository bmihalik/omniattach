// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Rebuild a math layout tree from positioned glyphs and horizontal rules.
//!
//! Order of work: upright letters become words; rules become roots
//! (after a `√`), fractions (text above and below) or overlines, innermost
//! first; then each row resolves accents, stacked limits, separate rows and
//! finally sub/superscripts by size and baseline.
use super::latex::{self, Style};

/// One positioned character.
#[derive(Clone, Debug)]
pub(super) struct Glyph {
    /// The character.
    pub text: String,
    /// Its font style.
    pub style: Style,
    /// `[left, bottom, right, top]`.
    pub bounds: [f64; 4],
    /// Baseline position.
    pub base: f64,
    /// Font size.
    pub size: f64,
    /// The box is a guess (TeX extension glyphs hang from their origin), so
    /// it does not vote on the row baseline.
    pub neutral: bool,
}

/// Horizontal rule at `y` from `from` to `to`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bar {
    /// Vertical position.
    pub y: f64,
    /// Left end.
    pub from: f64,
    /// Right end.
    pub to: f64,
}

/// One piece of a rebuilt formula.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Node {
    /// One symbol in a style.
    Sym(String, Style),
    /// Several upright letters: a function name or `\mathrm` text.
    Word(String, Style),
    /// A fraction: numerator and denominator.
    Frac(Vec<Node>, Vec<Node>),
    /// A square root.
    Sqrt(Vec<Node>),
    /// A bar over the content.
    Over(Vec<Node>),
    /// An accent command and the content it is on.
    Accent(&'static str, Vec<Node>),
    /// A base with subscript and superscript.
    Scripts {
        /// The base.
        base: Box<Node>,
        /// The subscript, empty if none.
        sub: Vec<Node>,
        /// The superscript, empty if none.
        sup: Vec<Node>,
    },
    /// A large operator with limits below and above, as in a sum.
    Limits {
        /// The operator.
        op: Box<Node>,
        /// The lower limit, empty if none.
        lower: Vec<Node>,
        /// The upper limit, empty if none.
        upper: Vec<Node>,
    },
    /// Several rows, as in an aligned display.
    Rows(Vec<Vec<Node>>),
    /// `cases` rows: value and condition.
    Cases(Vec<(Vec<Node>, Vec<Node>)>),
    /// Content with a brace and a label below.
    Underbrace(Vec<Node>, Vec<Node>),
    /// Content with a brace and a label above.
    Overbrace(Vec<Node>, Vec<Node>),
    /// Wide horizontal gap.
    Space,
    /// Nothing.
    Empty,
}

/// A node with its box, while a formula is rebuilt.
#[derive(Clone, Debug)]
struct Item {
    /// The node.
    node: Node,
    /// Left edge.
    l: f64,
    /// Bottom edge.
    b: f64,
    /// Right edge.
    r: f64,
    /// Top edge.
    t: f64,
    /// Baseline position.
    base: f64,
    /// Font size.
    size: f64,
    /// The box is a guess and does not vote on the baseline.
    neutral: bool,
}

impl Item {
    /// Horizontal centre.
    fn cx(&self) -> f64 {
        (self.l + self.r) / 2.0
    }

    /// Vertical centre.
    fn cy(&self) -> f64 {
        (self.b + self.t) / 2.0
    }

    /// The text of a symbol or word item.
    fn text(&self) -> Option<&str> {
        match &self.node {
            Node::Sym(s, _) | Node::Word(s, _) => Some(s),
            _ => None,
        }
    }
}

/// Lay out the glyphs of one equation.
pub(super) fn build(glyphs: Vec<Glyph>, bars: &[Bar]) -> Vec<Node> {
    let mut items = words(glyphs);
    accents(&mut items);
    let all: Vec<Bar> = bars.to_vec();
    let mut shapes = braces(bars);
    shapes.sort_by(|a, b| a.span().total_cmp(&b.span()));
    for shape in shapes {
        match shape {
            Shape::Bar(bar) => structure(&mut items, bar, &all),
            Shape::Brace(bar, pieces) => {
                if !brace(&mut items, bar) {
                    for piece in pieces {
                        structure(&mut items, piece, &all);
                    }
                }
            }
        }
    }
    row(items)
}

/// A drawn rule that belongs to a formula.
enum Shape {
    /// A single rule, such as a fraction bar.
    Bar(Bar),
    /// Collinear rules with small gaps: TeX's brace fill (the brace tips
    /// are glyph pieces without text).
    Brace(Bar, Vec<Bar>),
}

impl Shape {
    /// The width of the bar or brace.
    fn span(&self) -> f64 {
        match self {
            Shape::Bar(b) | Shape::Brace(b, _) => b.to - b.from,
        }
    }
}

/// Finds horizontal braces: chains of short rules forming the left half, tip and right half of
/// a brace; other rules stay bars.
fn braces(bars: &[Bar]) -> Vec<Shape> {
    let mut sorted = bars.to_vec();
    sorted.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.from.total_cmp(&b.from)));
    let mut out = Vec::new();
    let mut chain: Vec<Bar> = Vec::new();
    // TeX's brace fill draws two rules per brace (left and right of the
    // tip), so longer chains are adjacent braces.
    let flush = |chain: &mut Vec<Bar>, out: &mut Vec<Shape>| {
        if chain.len() == 1 || chain.len() % 2 == 1 {
            out.extend(chain.drain(..).map(Shape::Bar));
            return;
        }
        for pair in chain.chunks(2) {
            let whole = Bar {
                y: pair[0].y,
                from: pair[0].from - 4.0,
                to: pair[1].to + 4.0,
            };
            out.push(Shape::Brace(whole, pair.to_vec()));
        }
        chain.clear();
    };
    for bar in sorted {
        let joins = chain.last().is_some_and(|p| {
            (p.y - bar.y).abs() < 0.3 && bar.from - p.to > 1.0 && bar.from - p.to < 15.0
        });
        if !joins {
            flush(&mut chain, &mut out);
        }
        chain.push(bar);
    }
    flush(&mut chain, &mut out);
    out
}

/// `\underbrace{content}_{label}` or `\overbrace{content}^{label}`; false
/// when the text around the rules does not look like a brace.
type Side<'a> = &'a dyn Fn(&Item) -> bool;

/// Turns a brace and the items just above or below it into an over- or underbrace with its
/// label; returns false when nothing fits.
fn brace(items: &mut Vec<Item>, bar: Bar) -> bool {
    let inside = |i: &Item| i.cx() > bar.from && i.cx() < bar.to;
    let above = |i: &Item| inside(i) && i.b >= bar.y - 0.3 * i.size && i.b <= bar.y + 1.5 * i.size;
    let below = |i: &Item| inside(i) && i.t <= bar.y + 0.3 * i.size && i.t >= bar.y - 1.5 * i.size;
    let size_of = |f: &dyn Fn(&Item) -> bool| {
        items
            .iter()
            .filter(|i| f(i) && !i.neutral)
            .map(|i| i.size)
            .fold(0.0, f64::max)
    };
    let (up, down) = (size_of(&above), size_of(&below));
    if up == 0.0 || down == 0.0 {
        return false;
    }
    let under = down <= 0.85 * up;
    if !under && up > 0.85 * down {
        return false;
    }
    let (content_side, label_side): (Side, Side) = if under {
        (&above, &below)
    } else {
        (&below, &above)
    };
    let mut content = take(items, |_, i| content_side(i));
    let mut label = take(items, |_, i| label_side(i));
    if under {
        attach(items, &mut content, |i| {
            inside(i) && i.b >= bar.y - 0.3 * i.size
        });
        attach(items, &mut label, |i| {
            inside(i) && i.t <= bar.y + 0.3 * i.size
        });
    } else {
        attach(items, &mut content, |i| {
            inside(i) && i.t <= bar.y + 0.3 * i.size
        });
        attach(items, &mut label, |i| {
            inside(i) && i.b >= bar.y - 0.3 * i.size
        });
    }
    let (size, base) = main(&content).unwrap_or((up.max(down), bar.y));
    let [l, b, r, t] = extent(&content);
    let [_, lb, _, lt] = extent(&label);
    let (content, label) = (row(content), row(label));
    items.push(Item {
        node: if under {
            Node::Underbrace(content, label)
        } else {
            Node::Overbrace(content, label)
        },
        l: l.min(bar.from),
        b: if under { bar.y } else { b.min(lb) },
        r: r.max(bar.to),
        t: if under { t } else { t.max(lt) },
        base,
        size,
        neutral: false,
    });
    true
}

/// True for an upright word of ASCII letters (a function name or text).
fn upright_letters(item: &Item) -> bool {
    matches!(&item.node, Node::Sym(s, Style::Upright) | Node::Word(s, Style::Upright)
        if s.chars().all(|c| c.is_ascii_alphabetic()))
}

/// Merge adjacent upright letters on one baseline into words.
fn words(mut glyphs: Vec<Glyph>) -> Vec<Item> {
    glyphs.sort_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]));
    let mut items: Vec<Item> = Vec::with_capacity(glyphs.len());
    for g in glyphs {
        let [l, b, r, t] = g.bounds;
        let item = Item {
            node: Node::Sym(g.text, g.style),
            l,
            b,
            r,
            t,
            base: g.base,
            size: g.size,
            neutral: g.neutral,
        };
        // Extensible delimiters arrive as stacked pieces of one glyph.
        if item.neutral
            && let Some(p) = items.iter_mut().rev().take(4).find(|p| {
                p.neutral
                    && p.text() == item.text()
                    && p.r.min(item.r) - p.l.max(item.l) > 0.5 * (item.r - item.l)
            })
        {
            p.b = p.b.min(item.b);
            p.t = p.t.max(item.t);
            continue;
        }
        if upright_letters(&item) && !item.neutral {
            let found = items.iter_mut().rev().take(8).find(|p| {
                upright_letters(p)
                    && !p.neutral
                    && (p.size - item.size).abs() < 0.05 * item.size
                    && (p.base - item.base).abs() < 0.1 * item.size
                    && item.l - p.r < 0.25 * item.size
                    && item.l - p.r > -0.3 * item.size
            });
            if let Some(p) = found {
                let (Node::Sym(prev, _) | Node::Word(prev, _)) = &p.node else {
                    unreachable!()
                };
                let mut word = prev.clone();
                if let Node::Sym(s, _) = &item.node {
                    word.push_str(s);
                }
                p.node = Node::Word(word, Style::Upright);
                p.r = p.r.max(item.r);
                p.t = p.t.max(item.t);
                continue;
            }
        }
        items.push(item);
    }
    items
}

/// Removes the items `keep` selects and returns them.
fn take(items: &mut Vec<Item>, keep: impl Fn(usize, &Item) -> bool) -> Vec<Item> {
    let mut taken = Vec::new();
    let mut i = 0;
    let mut index = 0;
    while i < items.len() {
        if keep(index, &items[i]) {
            taken.push(items.remove(i));
        } else {
            i += 1;
        }
        index += 1;
    }
    taken
}

/// The bounding box of items as [left, bottom, right, top].
fn extent(items: &[Item]) -> [f64; 4] {
    items.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |[l, b, r, t], i| [l.min(i.l), b.min(i.b), r.max(i.r), t.max(i.t)],
    )
}

/// Turn one rule into a root, fraction or overline when text fits.
fn structure(items: &mut Vec<Item>, bar: Bar, bars: &[Bar]) {
    let radical = items.iter().position(|i| {
        i.text() == Some("√")
            && (i.r - bar.from).abs() < 0.5 * i.size.max(4.0)
            && bar.y >= i.t - 0.4 * i.size - 0.3 * (i.t - i.b)
            && bar.y <= i.t + 0.5 * i.size
    });
    if let Some(index) = radical {
        let root = items.remove(index);
        // Large radicals reach far below their estimated box.
        // ... but never past another rule underneath (a fraction bar).
        let below = bars
            .iter()
            .filter(|b| b.y < bar.y - 0.5 && b.to > bar.from && b.from < bar.to)
            .map(|b| b.y)
            .fold(f64::NEG_INFINITY, f64::max);
        let floor = (root.b - 0.3 * root.size)
            .min(bar.y - 3.0 * root.size)
            .max(below);
        let body = take(items, |_, i| {
            i.cx() > bar.from - 0.5
                && i.cx() < bar.to + 0.5
                && i.t <= bar.y + 0.35 * i.size
                && i.b >= floor
        });
        let (size, base) = main(&body).unwrap_or((root.size, root.b));
        let [_, b, _, _] = extent(&body);
        items.push(Item {
            node: Node::Sqrt(row(body)),
            l: root.l,
            b: b.min(root.b),
            r: bar.to,
            t: bar.y.max(root.t),
            base,
            size,
            neutral: false,
        });
        return;
    }
    let inside = |i: &Item| {
        i.cx() > bar.from - 0.1 * i.size
            && i.cx() < bar.to + 0.1 * i.size
            && i.r - i.l <= bar.to - bar.from + i.size
    };
    // Seeds sit right at the bar; scripts and stacked parts join through
    // contact, so a following row is not swallowed.
    let above = |i: &Item| inside(i) && i.b >= bar.y - 0.2 * i.size && i.b <= bar.y + 1.0 * i.size;
    let below = |i: &Item| inside(i) && i.t <= bar.y + 0.5 * i.size && i.t >= bar.y - 1.0 * i.size;
    let has_above = items.iter().any(above);
    let has_below = items.iter().any(below);
    if !has_below {
        return;
    }
    let mut top = if has_above {
        take(items, |_, i| above(i))
    } else {
        Vec::new()
    };
    let mut bottom = take(items, |_, i| below(i));
    attach(items, &mut top, |i| {
        inside(i) && i.b >= bar.y - 0.2 * i.size
    });
    attach(items, &mut bottom, |i| {
        inside(i) && i.t <= bar.y + 0.5 * i.size
    });
    let size = [main(&top), main(&bottom)]
        .into_iter()
        .flatten()
        .map(|(s, _)| s)
        .fold(0.0, f64::max);
    let [_, b, _, _] = extent(&bottom);
    if has_above {
        let [_, _, _, t] = extent(&top);
        items.push(Item {
            node: Node::Frac(row(top), row(bottom)),
            l: bar.from,
            b,
            r: bar.to,
            t,
            base: bar.y - 0.25 * size,
            size,
            neutral: false,
        });
    } else {
        let (size, base) = main(&bottom).unwrap_or((size, bar.y));
        items.push(Item {
            node: Node::Over(row(bottom)),
            l: bar.from,
            b,
            r: bar.to,
            t: bar.y,
            base,
            size,
            neutral: false,
        });
    }
}

/// Move items touching `group` (and allowed by `region`) into it.
fn attach(items: &mut Vec<Item>, group: &mut Vec<Item>, region: impl Fn(&Item) -> bool) {
    loop {
        let next = items.iter().position(|it| {
            region(it)
                && group.iter().any(|g| {
                    let pad = 0.25 * g.size.min(it.size);
                    it.l < g.r + pad && g.l < it.r + pad && it.b < g.t + pad && g.b < it.t + pad
                })
        });
        match next {
            Some(k) => group.push(items.remove(k)),
            None => return,
        }
    }
}

/// Main font size (width-weighted mode) and baseline of a row.
fn main(items: &[Item]) -> Option<(f64, f64)> {
    // Big operators are often set larger than the row.
    let votes = |i: &Item| !i.neutral && !is_operator(i) && !matches!(i.node, Node::Limits { .. });
    let voters: Vec<&Item> = if items.iter().any(votes) {
        items.iter().filter(|i| votes(i)).collect()
    } else {
        items.iter().collect()
    };
    if voters.is_empty() {
        return None;
    }
    let mut sizes: Vec<(f64, f64)> = Vec::new();
    for i in &voters {
        let s = (i.size * 4.0).round() / 4.0;
        let w = (i.r - i.l).max(0.1);
        match sizes.iter_mut().find(|(k, _)| (*k - s).abs() < 1e-6) {
            Some(e) => e.1 += w,
            None => sizes.push((s, w)),
        }
    }
    // The largest size with a real share of the row; scripts often
    // outweigh their bases.
    let total: f64 = sizes.iter().map(|(_, w)| w).sum();
    sizes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let size = sizes.iter().find(|(_, w)| *w >= 0.1 * total)?.0;
    let mut bases: Vec<f64> = voters
        .iter()
        .filter(|i| (i.size - size).abs() <= 0.15 * size)
        .map(|i| i.base)
        .collect();
    bases.sort_by(f64::total_cmp);
    let base = bases
        .get(bases.len() / 2)
        .copied()
        .unwrap_or(voters[0].base);
    Some((size, base))
}

/// Builds the layout of one row: accents, limits, stretched delimiters and cases, then stacked
/// rows or a sequence.
fn row(mut items: Vec<Item>) -> Vec<Node> {
    if items.is_empty() {
        return Vec::new();
    }
    accents(&mut items);
    limits(&mut items);
    if let Some((size, base)) = main(&items) {
        stretch_delimiters(&mut items, size, base);
        cases(&mut items, size, base);
    }
    match split_rows(items) {
        Ok(rows) => vec![Node::Rows(rows.into_iter().map(sequence).collect())],
        Err(items) => sequence(items),
    }
}

/// `\left`/`\right` delimiters are centred on the math axis; only their
/// top is known for hanging TeX glyphs, so mirror it.
fn stretch_delimiters(items: &mut [Item], size: f64, base: f64) {
    let axis = base + 0.25 * size;
    for i in items.iter_mut().filter(|i| i.neutral) {
        let delimiter = i.text().is_some_and(|t| {
            matches!(
                t,
                "(" | ")"
                    | "["
                    | "]"
                    | "{"
                    | "}"
                    | "|"
                    | "‖"
                    | "∥"
                    | "⟨"
                    | "⟩"
                    | "⌊"
                    | "⌋"
                    | "⌈"
                    | "⌉"
            )
        });
        if delimiter && i.t > axis {
            i.b = i.b.min(2.0 * axis - i.t);
        }
    }
}

/// A tall `{` followed by stacked rows: `\begin{cases}`.
fn cases(items: &mut Vec<Item>, size: f64, base: f64) {
    let mut start = 0;
    while let Some(k) = items
        .iter()
        .skip(start)
        .position(|i| i.neutral && i.text() == Some("{"))
        .map(|k| k + start)
    {
        start = k + 1;
        let mut brace = items[k].clone();
        // A hanging TeX brace only gives its top; centre it on the axis of
        // what stands left of it (usually `=`).
        let left = items
            .iter()
            .filter(|i| !i.neutral && i.size >= 0.85 * size && i.r <= brace.l + 0.5)
            .filter(|i| i.base > brace.b - 1.5 * size && i.base < brace.t)
            .max_by(|a, b| a.r.total_cmp(&b.r))
            .map_or(base, |i| i.base);
        let axis = left + 0.25 * size;
        if brace.t > axis {
            brace.b = brace.b.min(2.0 * axis - brace.t);
        }
        if brace.t - brace.b <= 1.6 * size {
            continue;
        }
        let mut order: Vec<usize> = (0..items.len())
            .filter(|&j| {
                j != k
                    && items[j].l >= brace.r - 0.5 * size
                    && items[j].cy() > brace.b
                    && items[j].cy() < brace.t
            })
            .collect();
        order.sort_by(|&a, &b| items[a].l.total_cmp(&items[b].l));
        let mut right = brace.r;
        let mut region = Vec::new();
        for j in order {
            if items[j].l - right > 1.8 * size || (items[j].neutral && items[j].text() == Some("}"))
            {
                break;
            }
            right = right.max(items[j].r);
            region.push(j);
        }
        let mut lines: Vec<f64> = region
            .iter()
            .map(|&j| &items[j])
            .filter(|i| !i.neutral && i.size >= 0.85 * size)
            .map(|i| i.base)
            .collect();
        lines.sort_by(|a, b| b.total_cmp(a));
        lines.dedup_by(|a, b| (*b - *a).abs() < 0.9 * size);
        if lines.len() < 2 {
            continue;
        }
        let mut rows: Vec<Vec<Item>> = vec![Vec::new(); lines.len()];
        let mut taken = region.clone();
        taken.push(k);
        taken.sort_unstable();
        for &j in taken.iter().rev() {
            let item = items.remove(j);
            if j == k {
                continue;
            }
            let y = if item.neutral {
                item.cy() - 0.25 * size
            } else {
                item.base
            };
            let n = (0..lines.len())
                .min_by(|&a, &b| (lines[a] - y).abs().total_cmp(&(lines[b] - y).abs()))
                .unwrap_or(0);
            rows[n].push(item);
        }
        let rows = rows
            .into_iter()
            .map(|mut cells| {
                cells.sort_by(|a, b| a.l.total_cmp(&b.l));
                // Value and condition are split at the widest gap.
                let mut best: Option<(f64, usize)> = None;
                let mut edge = f64::NEG_INFINITY;
                for (n, c) in cells.iter().enumerate() {
                    if n > 0 && c.l - edge > 0.8 * size && best.is_none_or(|(g, _)| c.l - edge > g)
                    {
                        best = Some((c.l - edge, n));
                    }
                    edge = edge.max(c.r);
                }
                let condition = best.map_or_else(Vec::new, |(_, n)| cells.split_off(n));
                (row(cells), row(condition))
            })
            .collect();
        let at = k.min(items.len());
        items.insert(
            at,
            Item {
                node: Node::Cases(rows),
                l: brace.l,
                b: brace.b,
                r: right,
                t: brace.t,
                base: left,
                size,
                neutral: false,
            },
        );
        start = at + 1;
    }
}

/// Attach accent glyphs to the item they sit on.
fn accents(items: &mut Vec<Item>) {
    let mut i = 0;
    while i < items.len() {
        let Some(command) = items[i].text().and_then(latex::accent) else {
            i += 1;
            continue;
        };
        let a = items[i].clone();
        let target = items
            .iter()
            .enumerate()
            .filter(|(j, b)| {
                *j != i
                    && b.text().and_then(latex::accent).is_none()
                    && (a.cx() - b.cx()).abs() < 0.5 * (b.r - b.l).max(a.r - a.l).max(0.3 * b.size)
                    && a.cy() >= b.cy() - 0.1 * b.size
                    && a.b - b.t < 0.8 * b.size
            })
            .min_by(|(_, x), (_, y)| (a.cx() - x.cx()).abs().total_cmp(&(a.cx() - y.cx()).abs()))
            .map(|(j, _)| j);
        let Some(j) = target else {
            i += 1;
            continue;
        };
        let node = std::mem::replace(&mut items[j].node, Node::Empty);
        items[j].node = Node::Accent(command, vec![node]);
        items[j].t = items[j].t.max(a.t);
        items.remove(i);
        if j < i {
            i = j + 1;
        }
    }
}

/// True for a large operator or limit word, whose scripts become limits.
fn is_operator(item: &Item) -> bool {
    match &item.node {
        Node::Sym(s, _) => latex::big_operator(s),
        Node::Word(s, _) => latex::limit_word(s),
        _ => false,
    }
}

/// Stack items centred under/over big operators and `lim`-like words.
fn limits(items: &mut Vec<Item>) {
    let mut i = 0;
    while i < items.len() {
        if !is_operator(&items[i]) {
            i += 1;
            continue;
        }
        // A placeholder keeps the operator's place while its limits, which
        // may stand before it in `items`, are taken out; NaN geometry
        // keeps every predicate from taking it.
        let hole = Item {
            l: f64::NAN,
            b: f64::NAN,
            r: f64::NAN,
            t: f64::NAN,
            base: f64::NAN,
            size: f64::NAN,
            neutral: true,
            node: Node::Empty,
        };
        let op = std::mem::replace(&mut items[i], hole);
        let margin = 0.3 * (op.r - op.l).max(0.5 * op.size);
        let near = |it: &Item| it.cx() > op.l - margin && it.cx() < op.r + margin;
        let small = |it: &Item| !it.neutral && (op.neutral || it.size <= op.size * 1.05);
        let mut lower = take(items, |_, it| {
            near(it) && small(it) && it.t <= op.b + 0.4 * it.size && it.t >= op.b - 1.0 * it.size
        });
        let mut upper = take(items, |_, it| {
            near(it) && small(it) && it.b >= op.t - 0.4 * it.size && it.b <= op.t + 1.0 * it.size
        });
        grow(items, &mut lower);
        grow(items, &mut upper);
        let wide = |it: &Item| it.cx() > op.l - 3.0 * margin && it.cx() < op.r + 3.0 * margin;
        if !lower.is_empty() {
            attach(items, &mut lower, |it| {
                small(it) && wide(it) && it.t <= op.b + 0.4 * it.size
            });
        }
        if !upper.is_empty() {
            attach(items, &mut upper, |it| {
                small(it) && wide(it) && it.b >= op.t - 0.4 * it.size
            });
        }
        let at = items
            .iter()
            .position(|it| it.base.is_nan())
            .expect("operator placeholder");
        if lower.is_empty() && upper.is_empty() {
            items[at] = op;
            i = at + 1;
            continue;
        }
        let all: Vec<Item> = lower.iter().chain(&upper).cloned().collect();
        let [l, b, r, t] = extent(&all);
        let item = Item {
            l: l.min(op.l),
            b: b.min(op.b),
            r: r.max(op.r),
            t: t.max(op.t),
            base: op.base,
            size: op.size,
            neutral: op.neutral,
            node: Node::Limits {
                op: Box::new(op.node),
                lower: row(lower),
                upper: row(upper),
            },
        };
        items[at] = item;
        i = at + 1;
    }
}

/// Extend a limit with neighbours on its baseline (wide limits).
fn grow(items: &mut Vec<Item>, group: &mut Vec<Item>) {
    loop {
        let next = items.iter().position(|it| {
            group.iter().any(|g| {
                (g.base - it.base).abs() < 0.15 * g.size
                    && (it.size - g.size).abs() < 0.2 * g.size
                    && (it.l - g.r).abs().min((g.l - it.r).abs()) < 0.3 * g.size
            })
        });
        match next {
            Some(k) => group.push(items.remove(k)),
            None => return,
        }
    }
}

/// Several full-size baselines (matrices, cases, stacked rows).
fn split_rows(items: Vec<Item>) -> std::result::Result<Vec<Vec<Item>>, Vec<Item>> {
    let Some((size, _)) = main(&items) else {
        return Err(items);
    };
    let mut bases: Vec<f64> = items
        .iter()
        .filter(|i| !i.neutral && i.size >= 0.85 * size)
        .map(|i| i.base)
        .collect();
    bases.sort_by(|a, b| b.total_cmp(a));
    let mut lines: Vec<f64> = Vec::new();
    for b in bases {
        if lines.last().is_none_or(|l| l - b > 0.9 * size) {
            lines.push(b);
        }
    }
    if lines.len() < 2 {
        return Err(items);
    }
    let mut rows = vec![Vec::new(); lines.len()];
    for item in items {
        let y = if item.neutral {
            item.cy() - 0.25 * size
        } else {
            item.base
        };
        let k = (0..lines.len())
            .min_by(|&a, &b| (lines[a] - y).abs().total_cmp(&(lines[b] - y).abs()))
            .unwrap_or(0);
        rows[k].push(item);
    }
    Ok(rows)
}

/// Left-to-right sequence with sub- and superscripts.
fn sequence(mut items: Vec<Item>) -> Vec<Node> {
    let Some((size, base)) = main(&items) else {
        return Vec::new();
    };
    items.sort_by(|a, b| a.l.total_cmp(&b.l).then(b.base.total_cmp(&a.base)));
    let small = |i: &Item| !i.neutral && i.size < 0.85 * size;
    let raised = |i: &Item| small(i) && (i.base > base + 0.2 * size || i.base < base - 0.08 * size);
    let mut out: Vec<Node> = Vec::new();
    let mut last: Option<(usize, f64)> = None;
    let mut right = f64::NEG_INFINITY;
    let mut i = 0;
    while i < items.len() {
        if !raised(&items[i]) {
            let item = &items[i];
            if right.is_finite() && item.l - right > 1.2 * size {
                out.push(Node::Space);
            }
            out.push(item.node.clone());
            last = Some((out.len() - 1, item.r));
            right = right.max(item.r);
            i += 1;
            continue;
        }
        let mut group = vec![items[i].clone()];
        let mut edge = items[i].r;
        i += 1;
        while i < items.len()
            && small(&items[i])
            && (raised(&items[i]) || items[i].l - edge < 0.3 * size)
            && items[i].l - edge < 0.6 * size
        {
            edge = edge.max(items[i].r);
            group.push(items[i].clone());
            i += 1;
        }
        let first = group[0].l;
        let (sup, sub): (Vec<Item>, Vec<Item>) = group.into_iter().partition(|g| g.base > base);
        let (sub, sup) = (row(sub), row(sup));
        match last {
            Some((k, r)) if first - r < size => {
                let node = std::mem::replace(&mut out[k], Node::Empty);
                out[k] = match node {
                    Node::Scripts {
                        base,
                        sub: s0,
                        sup: p0,
                    } if (s0.is_empty() || sub.is_empty()) && (p0.is_empty() || sup.is_empty()) => {
                        Node::Scripts {
                            base,
                            sub: if s0.is_empty() { sub } else { s0 },
                            sup: if p0.is_empty() { sup } else { p0 },
                        }
                    }
                    Node::Limits { op, lower, upper } if lower.is_empty() && upper.is_empty() => {
                        Node::Limits {
                            op,
                            lower: sub,
                            upper: sup,
                        }
                    }
                    node @ Node::Scripts { .. } => {
                        out.push(Node::Scripts {
                            base: Box::new(Node::Empty),
                            sub,
                            sup,
                        });
                        node
                    }
                    node => Node::Scripts {
                        base: Box::new(node),
                        sub,
                        sup,
                    },
                };
            }
            _ => out.push(Node::Scripts {
                base: Box::new(Node::Empty),
                sub,
                sup,
            }),
        }
        right = right.max(edge);
        last = Some((out.len() - 1, edge));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::pdf_equations::latex::render;

    /// A test glyph with a text, style, position and size.
    fn g(text: &str, style: Style, l: f64, base: f64, size: f64) -> Glyph {
        let w = 0.5 * size * text.chars().count() as f64;
        Glyph {
            text: text.into(),
            style,
            bounds: [l, base, l + w, base + size],
            base,
            size,
            neutral: false,
        }
    }

    /// Scripts, fractions and roots are rebuilt from glyph positions.
    #[test]
    fn scripts_fraction_and_root() {
        use Style::*;
        // \frac{QK^T}{\sqrt{d_k}} = x_t^2
        let mut glyphs = vec![
            g("Q", Italic, 10.0, 105.0, 10.0),
            g("K", Italic, 15.0, 105.0, 10.0),
            g("T", Italic, 20.0, 109.0, 7.0),
        ];
        let mut root = g("√", Upright, 9.0, 85.0, 10.0);
        root.bounds = [9.0, 85.0, 14.0, 99.0];
        glyphs.push(root);
        glyphs.push(g("d", Italic, 14.5, 90.0, 10.0));
        glyphs.push(g("k", Italic, 19.5, 88.0, 7.0));
        glyphs.push(g("=", Upright, 30.0, 97.0, 10.0));
        glyphs.push(g("x", Italic, 40.0, 97.0, 10.0));
        glyphs.push(g("t", Italic, 45.0, 95.0, 7.0));
        glyphs.push(g("2", Upright, 45.0, 101.0, 7.0));
        let bars = [
            Bar {
                y: 100.0,
                from: 9.0,
                to: 26.0,
            },
            Bar {
                y: 99.0,
                from: 14.0,
                to: 24.0,
            },
        ];
        let latex = render(&build(glyphs, &bars));
        assert_eq!(latex, r"\frac{QK^T}{\sqrt{d_k}}=x_t^2");
    }

    /// Function words, limits and accents are rebuilt.
    #[test]
    fn words_limits_and_accents() {
        use Style::*;
        let glyphs = vec![
            g("l", Upright, 0.0, 100.0, 10.0),
            g("o", Upright, 5.0, 100.0, 10.0),
            g("g", Upright, 10.0, 100.0, 10.0),
            g("∑", Upright, 20.0, 98.0, 12.0),
            g("i", Italic, 21.0, 91.0, 7.0),
            g("n", Italic, 21.0, 111.0, 7.0),
            g("α", Italic, 30.0, 100.0, 10.0),
            g("¯", Upright, 30.0, 100.0, 10.0),
            g("i", Italic, 35.0, 98.0, 7.0),
        ];
        assert_eq!(render(&build(glyphs, &[])), r"\log\sum_i^n\bar{\alpha}_i");
    }

    /// Two rules with a tip form an underbrace.
    #[test]
    fn underbrace_from_two_rules() {
        use Style::*;
        // TeX draws \underbrace{a+b}_{n} as two collinear rules under the content.
        let glyphs = vec![
            g("a", Italic, 10.0, 100.0, 10.0),
            g("+", Upright, 16.0, 100.0, 10.0),
            g("b", Italic, 23.0, 100.0, 10.0),
            g("n", Italic, 18.0, 88.0, 7.0),
        ];
        let bars = [
            Bar {
                y: 97.0,
                from: 10.0,
                to: 18.0,
            },
            Bar {
                y: 97.0,
                from: 22.0,
                to: 30.0,
            },
        ];
        assert_eq!(render(&build(glyphs, &bars)), r"\underbrace{a+b}_{n}");
    }

    /// A large left brace with stacked rows becomes a cases block.
    #[test]
    fn cases_block() {
        use Style::*;
        let mut brace = g("{", Upright, 22.0, 80.0, 10.0);
        brace.bounds = [22.0, 82.0, 27.0, 122.0];
        brace.neutral = true;
        // `{` then values, a one-em gap and conditions on two baselines.
        let glyphs = vec![
            g("f", Italic, 0.0, 100.0, 10.0),
            g("=", Upright, 8.0, 100.0, 10.0),
            brace,
            g("1", Upright, 30.0, 107.0, 10.0),
            g("i", Upright, 45.0, 107.0, 10.0),
            g("f", Upright, 50.0, 107.0, 10.0),
            g("0", Upright, 30.0, 92.0, 10.0),
            g("e", Upright, 45.0, 92.0, 10.0),
            g("l", Upright, 50.0, 92.0, 10.0),
            g("s", Upright, 55.0, 92.0, 10.0),
            g("e", Upright, 60.0, 92.0, 10.0),
        ];
        assert_eq!(
            render(&build(glyphs, &[])),
            r"f=\begin{cases}1 & \mathrm{if} \\ 0 & \mathrm{else}\end{cases}"
        );
    }
}
