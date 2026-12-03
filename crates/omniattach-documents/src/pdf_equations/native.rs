//! Display equations typeset as native PDF text (TeX, Word, browsers).
//!
//! Lines that are not prose and carry math evidence (math fonts, math
//! symbols) are grouped into blocks with nearby math lines and the rules
//! between them; an equation number such as `(3)` at the right margin is
//! attached. Each block is rebuilt as LaTeX by [`super::layout`].
use super::latex::{self, Style};
use super::layout::{self, Bar, Glyph};
use crate::pdf_tables::rules::Rule;
use crate::{Error, Options, PdfBounds, PdfElementKind, Result, inspect_pdf_bytes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Output schema of [`PdfEquationScan`].
pub const NATIVE_EQUATION_SCHEMA: &str = "omniattach/pdf-native-equations/0.1";

/// Display equations found in a PDF.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfEquationScan {
    pub schema_version: String,
    pub source: String,
    pub source_sha256: String,
    pub equations: Vec<PdfEquation>,
    pub warnings: Vec<String>,
}

/// One display equation rebuilt from positioned text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfEquation {
    pub page: u32,
    /// Equation number without parentheses, e.g. `3` or `2.1a`.
    pub number: Option<String>,
    pub bounds: PdfBounds,
    /// Best-effort LaTeX reconstruction.
    pub latex: String,
    /// Plain text of the runs in content order.
    pub text: String,
    /// Inspection element sequences the equation was built from.
    pub source_sequences: Vec<usize>,
    pub warnings: Vec<String>,
}

/// Find display equations in `page` (all pages when `None`) of a PDF file.
pub fn find_pdf_equations(
    path: &Path,
    page: Option<u32>,
    options: &Options,
) -> Result<PdfEquationScan> {
    let length = std::fs::metadata(path)?.len();
    if length > options.limits.input_bytes as u64 {
        return Err(Error::LimitExceeded("input bytes".into()));
    }
    let bytes = std::fs::read(path)?;
    let name = path
        .file_name()
        .map_or_else(|| "input.pdf".into(), |n| n.to_string_lossy().into_owned());
    find_pdf_equations_bytes(&name, &bytes, page, options)
}

/// Find display equations in `page` (all pages when `None`) of PDF bytes.
pub fn find_pdf_equations_bytes(
    name: &str,
    bytes: &[u8],
    page: Option<u32>,
    options: &Options,
) -> Result<PdfEquationScan> {
    let report = inspect_pdf_bytes(name, bytes, options)?;
    if let Some(p) = page
        && (p == 0 || p as usize > report.page_count)
    {
        return Err(Error::InvalidInput(
            "page not found; pages are one-based".into(),
        ));
    }
    let mut pages: BTreeMap<u32, Vec<Run>> = BTreeMap::new();
    for e in &report.elements {
        if e.kind != PdfElementKind::Text
            || e.text_rotation.is_some()
            || page.is_some_and(|p| p != e.anchor.page)
        {
            continue;
        }
        let (Some(b), Some(text)) = (&e.bounds, &e.text) else {
            continue;
        };
        if text.trim().is_empty() || b.top <= b.bottom {
            continue;
        }
        pages.entry(e.anchor.page).or_default().push(Run::new(
            e.sequence,
            text,
            e.font.as_deref(),
            b,
        ));
    }
    let wanted: Vec<u32> = pages.keys().copied().collect();
    let mut rules = if wanted.is_empty() {
        BTreeMap::new()
    } else {
        crate::pdf_tables::page_rules(bytes, &wanted, options)?
    };
    let mut scan = PdfEquationScan {
        schema_version: NATIVE_EQUATION_SCHEMA.into(),
        source: report.source.name.clone(),
        source_sha256: report.source.sha256.clone(),
        equations: Vec::new(),
        warnings: Vec::new(),
    };
    for (number, runs) in pages {
        let rules = rules.remove(&number).unwrap_or_default();
        for equation in page_equations(number, runs, &rules) {
            if scan.equations.len() >= options.limits.blocks {
                scan.warnings.push("equation limit reached".into());
                return Ok(scan);
            }
            scan.equations.push(equation);
        }
    }
    Ok(scan)
}

#[derive(Clone, Debug)]
struct Run {
    sequence: usize,
    text: String,
    font: String,
    l: f64,
    b: f64,
    r: f64,
    t: f64,
    base: f64,
    size: f64,
    math_font: bool,
    neutral: bool,
}

impl Run {
    fn new(sequence: usize, text: &str, font: Option<&str>, b: &PdfBounds) -> Self {
        let font = font.unwrap_or("").to_string();
        let size = b.top - b.bottom;
        let upper = font.to_ascii_uppercase();
        let extension = ["CMEX", "LMEX", "TXEX", "PXEX", "EUEX", "MSAM10EX"]
            .iter()
            .any(|f| upper.starts_with(f))
            && latex::accent(text.trim()).is_none();
        let radical =
            text.trim() == "√" && (upper.starts_with("CMSY") || upper.starts_with("LMSY"));
        // TeX extension glyphs and radicals hang below their origin.
        let (bottom, top) = if extension {
            let depth = if text.chars().any(|c| latex::big_operator(&c.to_string())) {
                1.35
            } else {
                1.2
            };
            (b.bottom - depth * size, b.bottom + 0.1 * size)
        } else if radical {
            (b.bottom - 1.0 * size, b.bottom + 0.05 * size)
        } else {
            (b.bottom, b.top)
        };
        Self {
            sequence,
            text: text.to_string(),
            math_font: math_font(&upper),
            neutral: extension || radical,
            font,
            l: b.left,
            b: bottom,
            r: b.right,
            t: top,
            base: b.bottom,
            size,
        }
    }

    fn height(&self) -> f64 {
        self.t - self.b
    }
}

fn math_font(upper: &str) -> bool {
    const MARKERS: &[&str] = &[
        "CMMI", "CMSY", "CMEX", "CMBSY", "MSAM", "MSBM", "EUFM", "EUFB", "EUSM", "EUEX", "RSFS",
        "MATH", "SYMBOL", "MTEXTRA", "MT-EXTRA", "ESINT", "TXSY", "TXEX", "TXMI", "PXSY", "PXEX",
        "PXMI", "LMMI", "LMSY", "LMEX", "STIX", "BBM", "DSROM",
    ];
    MARKERS.iter().any(|m| upper.contains(m))
}

fn style(font: &str, c: char) -> Style {
    let upper = font.to_ascii_uppercase();
    if upper.starts_with("MSBM") || upper.starts_with("BBM") || upper.starts_with("DSROM") {
        return Style::DoubleStruck;
    }
    if upper.starts_with("EUFM") || upper.starts_with("EUFB") {
        return Style::Fraktur;
    }
    if upper.starts_with("RSFS") {
        return Style::Script;
    }
    let bold = upper.contains("BOLD") || upper.contains("CMBX") || upper.contains("-BD");
    if upper.starts_with("CMMIB") || upper.starts_with("CMBSY") || (bold && upper.contains("ITAL"))
    {
        return Style::BoldItalic;
    }
    if bold {
        return Style::Bold;
    }
    let italic = upper.starts_with("CMMI")
        || upper.starts_with("LMMI")
        || upper.contains("TXMI")
        || upper.contains("ITAL")
        || upper.contains("OBLIQUE")
        || upper.starts_with("CMTI");
    if italic && c.is_alphabetic() {
        Style::Italic
    } else {
        Style::Upright
    }
}

/// `(12)`, `(2.3)`, `(A.1)`, `(4b)` without the parentheses.
fn equation_number(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix('(')?.strip_suffix(')')?.trim();
    let mut chars = inner.chars().peekable();
    if chars.peek().is_some_and(|c| c.is_ascii_uppercase()) {
        chars.next();
        if chars.peek() == Some(&'.') {
            chars.next();
        }
    }
    let rest: String = chars.collect();
    let rest = rest.trim_end_matches(|c: char| c.is_ascii_lowercase());
    let ok = !rest.is_empty()
        && rest.starts_with(|c: char| c.is_ascii_digit())
        && rest.ends_with(|c: char| c.is_ascii_digit())
        && rest
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-')
        && inner.len() <= 8;
    ok.then(|| inner.to_string())
}

#[derive(Clone, Debug, Default)]
struct Segment {
    runs: Vec<usize>,
    l: f64,
    b: f64,
    r: f64,
    t: f64,
    max_size: f64,
    number: Option<(String, usize)>,
    /// Has math fonts or symbols (blocks need at least one such segment).
    evidence: bool,
}

impl Segment {
    fn add(&mut self, index: usize, run: &Run) {
        if self.runs.is_empty() {
            (self.l, self.b, self.r, self.t) = (run.l, run.b, run.r, run.t);
        } else {
            self.l = self.l.min(run.l);
            self.b = self.b.min(run.b);
            self.r = self.r.max(run.r);
            self.t = self.t.max(run.t);
        }
        self.max_size = self.max_size.max(run.size);
        self.runs.push(index);
    }
    fn absorb(&mut self, other: Segment, runs: &[Run]) {
        for i in other.runs {
            self.add(i, &runs[i]);
        }
        if self.number.is_none() {
            self.number = other.number;
        }
        self.evidence |= other.evidence;
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 10.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn page_equations(page: u32, runs: Vec<Run>, rules: &[Rule]) -> Vec<PdfEquation> {
    let h = median(
        runs.iter()
            .filter(|r| !r.neutral)
            .flat_map(|r| std::iter::repeat_n(r.size, r.text.chars().count().min(50)))
            .collect(),
    );
    let mut chars_by_font: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &runs {
        *chars_by_font.entry(&r.font).or_default() +=
            r.text.chars().filter(|c| c.is_alphabetic()).count();
    }
    let body = chars_by_font
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(f, _)| f.to_string())
        .unwrap_or_default();
    let body_is_tex = body.starts_with("CM") || body.starts_with("LM");
    let textual = |r: &Run| {
        !r.math_font
            && (r.font == body
                || (!r.font.starts_with("CM") && !r.font.starts_with("LM"))
                || body_is_tex)
    };

    // Lines by vertical overlap, then segments split at wide gaps.
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by(|&a, &b| runs[b].t.total_cmp(&runs[a].t));
    let mut lines: Vec<(f64, f64, Vec<usize>)> = Vec::new();
    for i in order {
        let r = &runs[i];
        let found = lines.iter_mut().rev().take(6).find(|(b, t, _)| {
            let overlap = t.min(r.t) - b.max(r.b);
            overlap >= 0.5 * (t - b).min(r.height())
        });
        match found {
            Some((b, t, members)) => {
                *b = b.min(r.b);
                *t = t.max(r.t);
                members.push(i);
            }
            None => lines.push((r.b, r.t, vec![i])),
        }
    }
    let mut math: Vec<Segment> = Vec::new();
    let mut prose_lines: Vec<[f64; 4]> = Vec::new();
    let mut numbers: Vec<Segment> = Vec::new();
    for (_, _, mut members) in lines {
        members.sort_by(|&a, &b| runs[a].l.total_cmp(&runs[b].l));
        // A trailing `(n)` close to a long equation is still its number.
        let mut trailing = None;
        for k in 1..=members.len().min(8) {
            let start = members.len() - k;
            let text: String = members[start..]
                .iter()
                .map(|&i| runs[i].text.as_str())
                .collect();
            let first = &runs[members[start]];
            if !first.math_font
                && (start == 0 || first.l - runs[members[start - 1]].r > 0.4 * h)
                && let Some(n) = equation_number(&text)
            {
                let mut s = Segment::default();
                for &i in &members[start..] {
                    s.add(i, &runs[i]);
                }
                s.number = Some((n, members[start]));
                trailing = Some(s);
                members.truncate(start);
                break;
            }
        }
        numbers.extend(trailing);
        let mut segments: Vec<Segment> = Vec::new();
        for i in members {
            let r = &runs[i];
            match segments.last_mut() {
                Some(s) if r.l - s.r <= 1.5 * h => s.add(i, r),
                _ => {
                    let mut s = Segment::default();
                    s.add(i, r);
                    segments.push(s);
                }
            }
        }
        let mut kept: Vec<Segment> = Vec::new();
        for s in segments {
            let text: String = s.runs.iter().map(|&i| runs[i].text.as_str()).collect();
            let total: usize = s
                .runs
                .iter()
                .map(|&i| runs[i].text.chars().filter(|c| !c.is_whitespace()).count())
                .sum();
            let prose: usize = s
                .runs
                .iter()
                .filter(|&&i| textual(&runs[i]))
                .map(|&i| runs[i].text.chars().filter(|c| c.is_alphabetic()).count())
                .sum();
            let evidence = s
                .runs
                .iter()
                .any(|&i| runs[i].math_font || runs[i].text.chars().any(latex::math_char));
            if (prose >= 12 && 2 * prose >= total) || prose_words(&s, &runs, &textual) >= 4 {
                prose_lines.push([s.l, s.b, s.r, s.t]);
                continue;
            }
            if algorithm_step(&text) {
                continue;
            }
            let mut s = s;
            s.evidence = evidence;
            // Re-join math segments split by a wide gap (`\qquad`).
            match kept.last_mut() {
                Some(prev) if s.l - prev.r < 3.0 * h && (prev.evidence || s.evidence) => {
                    prev.absorb(s, &runs)
                }
                _ => kept.push(s),
            }
        }
        math.extend(kept);
    }
    // Numbers attach to the nearest math segment on their left that
    // overlaps vertically.
    for n in numbers {
        let target = math
            .iter_mut()
            .filter(|s| s.l < n.l && s.number.is_none() && s.t.min(n.t) - s.b.max(n.b) > 0.0)
            .min_by(|a, b| (n.l - a.r).abs().total_cmp(&(n.l - b.r).abs()));
        if let Some(s) = target {
            s.number = n.number;
        }
    }

    // Group math segments into blocks.
    let mut parent: Vec<usize> = (0..math.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut numbered: Vec<bool> = math.iter().map(|s| s.number.is_some()).collect();
    let mut union = |parent: &mut Vec<usize>, a: usize, b: usize| {
        let (ra, rb) = (root(parent, a), root(parent, b));
        if ra == rb || (numbered[ra] && numbered[rb]) {
            return;
        }
        parent[rb] = ra;
        numbered[ra] |= numbered[rb];
    };
    // Closest pairs first, so a limit or script joins its own equation.
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for a in 0..math.len() {
        for b in a + 1..math.len() {
            let (x, y) = (&math[a], &math[b]);
            if x.l > y.r + h || y.l > x.r + h {
                continue;
            }
            let gap = x.b.max(y.b) - x.t.min(y.t);
            let small = x.max_size < 0.85 * h || y.max_size < 0.85 * h;
            if gap < if small { 0.6 * h } else { 0.35 * h } {
                pairs.push((gap, a, b));
            }
        }
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    for (_, a, b) in pairs {
        union(&mut parent, a, b);
    }
    let bars: Vec<Bar> = rules
        .iter()
        .filter(|r| r.horizontal && r.len() >= 0.25 * h && !boxed(r, rules))
        .map(|r| Bar {
            y: r.at,
            from: r.from,
            to: r.to,
        })
        .collect();
    for bar in &bars {
        let touching: Vec<usize> = (0..math.len())
            .filter(|&i| {
                let s = &math[i];
                s.r > bar.from && s.l < bar.to && s.b < bar.y + 1.5 * h && s.t > bar.y - 1.5 * h
            })
            .collect();
        let above = touching.iter().any(|&i| math[i].b >= bar.y - 0.3 * h);
        let below = touching.iter().any(|&i| math[i].t <= bar.y + 0.3 * h);
        if above && below && bar.to - bar.from < 30.0 * h {
            for w in touching.windows(2) {
                union(&mut parent, w[0], w[1]);
            }
        }
    }
    let mut blocks: BTreeMap<usize, Segment> = BTreeMap::new();
    for (i, segment) in math.iter_mut().enumerate() {
        let r = root(&mut parent, i);
        let s = std::mem::take(segment);
        match blocks.get_mut(&r) {
            Some(block) => block.absorb(s, &runs),
            None => {
                blocks.insert(r, s);
            }
        }
    }
    let mut blocks: Vec<Segment> = blocks.into_values().collect();
    blocks.sort_by(|a, b| b.t.total_cmp(&a.t).then(a.l.total_cmp(&b.l)));
    blocks
        .into_iter()
        .filter(|block| block.evidence)
        .filter(|block| block.number.is_some() || !continues_paragraph(block, &prose_lines, h))
        .filter_map(|block| equation(page, block, &runs, &bars, h))
        .collect()
}

/// Words (adjacent text-font runs) with at least two letters.
fn prose_words(segment: &Segment, runs: &[Run], textual: &dyn Fn(&Run) -> bool) -> usize {
    let mut words = 0;
    let mut letters = 0;
    let mut previous: Option<&Run> = None;
    for &i in &segment.runs {
        let r = &runs[i];
        let joined = previous.is_some_and(|p| textual(p) && r.l - p.r < 0.15 * r.size);
        if !textual(r) || !joined {
            if letters >= 2 {
                words += 1;
            }
            letters = 0;
        }
        if textual(r) {
            letters += r.text.chars().filter(|c| c.is_alphabetic()).count();
        }
        previous = Some(r);
    }
    words + usize::from(letters >= 2)
}

/// Numbered pseudo-code lines (`3: x ← y`) of algorithm listings.
fn algorithm_step(text: &str) -> bool {
    let t = text.trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    (1..=3).contains(&digits) && t[digits..].starts_with(':')
}

/// Inline math ending a paragraph: flush with the prose line right above.
fn continues_paragraph(block: &Segment, prose: &[[f64; 4]], h: f64) -> bool {
    prose.iter().any(|&[l, b, r, _]| {
        let gap = b - block.t;
        (-0.2 * h..0.6 * h).contains(&gap) && (block.l - l).abs() < 2.0 && block.r <= r + 2.0
    })
}

/// Edges of a drawn box are not fraction bars.
fn boxed(rule: &Rule, rules: &[Rule]) -> bool {
    rules.iter().any(|v| {
        !v.horizontal
            && (v.at - rule.from).abs().min((v.at - rule.to).abs()) < 1.0
            && v.from <= rule.at + 1.0
            && v.to >= rule.at - 1.0
    })
}

fn equation(page: u32, block: Segment, runs: &[Run], bars: &[Bar], h: f64) -> Option<PdfEquation> {
    let members: Vec<&Run> = block.runs.iter().map(|&i| &runs[i]).collect();
    let bars: Vec<Bar> = bars
        .iter()
        .filter(|b| {
            b.y > block.b - 0.5 * h
                && b.y < block.t + 0.5 * h
                && b.from >= block.l - 2.0
                && b.to <= block.r + 2.0
        })
        .copied()
        .collect();
    let text: String = members.iter().map(|r| r.text.as_str()).collect();
    let relation = text.chars().any(latex::relation) || text.contains(":=");
    let evidence = members
        .iter()
        .flat_map(|r| r.text.chars().map(move |c| (r, c)))
        .filter(|(r, c)| !c.is_whitespace() && (r.math_font || latex::math_char(*c)))
        .count();
    if !(relation || block.number.is_some()) || evidence < 2 {
        return None;
    }
    // Table rows of figures (`8.87±0.12  25.32`).
    let visible = text.chars().filter(|c| !c.is_whitespace()).count();
    let digits = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .count();
    if block.number.is_none() && 5 * digits >= 3 * visible {
        return None;
    }
    let mut glyphs = Vec::new();
    for r in &members {
        split(r, &mut glyphs);
    }
    let latex = latex::render(&layout::build(glyphs, &bars));
    let mut warnings = Vec::new();
    if !latex.is_ascii() {
        warnings.push("LaTeX contains characters without a LaTeX mapping".into());
    }
    let mut ordered = members.clone();
    ordered.sort_by_key(|r| r.sequence);
    let mut plain = String::new();
    let mut last: Option<&Run> = None;
    for r in &ordered {
        if let Some(p) = last
            && (r.l - p.r > 0.2 * r.size || (r.base - p.base).abs() > 0.5 * r.size)
        {
            plain.push(' ');
        }
        plain.push_str(&r.text);
        last = Some(r);
    }
    let (number, mut sequences) = match block.number {
        Some((n, run)) => (Some(n), vec![runs[run].sequence]),
        None => (None, Vec::new()),
    };
    sequences.extend(members.iter().map(|r| r.sequence));
    sequences.sort_unstable();
    Some(PdfEquation {
        page,
        number,
        bounds: PdfBounds {
            left: block.l,
            bottom: block.b,
            right: block.r,
            top: block.t,
            estimated: true,
        },
        latex,
        text: plain.trim().to_string(),
        source_sequences: sequences,
        warnings,
    })
}

/// Width weight of a character, for splitting a run's box into glyphs.
fn weight(c: char) -> f64 {
    match c {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | '(' | ')' | '['
        | ']' | 'f' | 't' | 'r' | ' ' => 0.5,
        'm' | 'w' | 'M' | 'W' => 1.4,
        _ => 1.0,
    }
}

fn combining(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x20D0..=0x20FF)
}

fn split(run: &Run, out: &mut Vec<Glyph>) {
    let chars: Vec<char> = run.text.chars().collect();
    let total: f64 = chars
        .iter()
        .filter(|c| !combining(**c))
        .map(|c| weight(*c))
        .sum();
    if total <= 0.0 {
        return;
    }
    let scale = (run.r - run.l) / total;
    let mut x = run.l;
    let mut previous: Option<[f64; 4]> = None;
    for c in chars {
        if combining(c) {
            if let Some(bounds) = previous {
                out.push(Glyph {
                    text: c.to_string(),
                    style: Style::Upright,
                    bounds,
                    base: run.base,
                    size: run.size,
                    neutral: run.neutral,
                });
            }
            continue;
        }
        let w = weight(c) * scale;
        let bounds = [x, run.b, x + w, run.t];
        x += w;
        previous = Some(bounds);
        if c.is_whitespace() {
            continue;
        }
        out.push(Glyph {
            text: c.to_string(),
            style: style(&run.font, c),
            bounds,
            base: run.base,
            size: run.size,
            neutral: run.neutral,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equation_numbers() {
        assert_eq!(equation_number("(1)").as_deref(), Some("1"));
        assert_eq!(equation_number(" (2.3) ").as_deref(), Some("2.3"));
        assert_eq!(equation_number("(A.1)").as_deref(), Some("A.1"));
        assert_eq!(equation_number("(4b)").as_deref(), Some("4b"));
        assert_eq!(equation_number("(x)"), None);
        assert_eq!(equation_number("(see 3)"), None);
    }

    #[test]
    fn fonts_classify() {
        assert!(math_font("CMMI10"));
        assert!(math_font("CAMBRIAMATH"));
        assert!(!math_font("CMR10"));
        assert_eq!(style("CMMI10", 'x'), Style::Italic);
        assert_eq!(style("CMBX10", 'x'), Style::Bold);
        assert_eq!(style("CMMIB10", 'μ'), Style::BoldItalic);
        assert_eq!(style("CMR10", 'x'), Style::Upright);
    }
}
