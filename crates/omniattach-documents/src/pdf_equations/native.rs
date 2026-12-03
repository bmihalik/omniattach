// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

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
pub const NATIVE_EQUATION_SCHEMA: &str = "omniattach/pdf-native-equations/0.2";

/// Equations found in a PDF: displays (with `display: true`) and inline
/// math in prose lines (`display: false`), in page and reading order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfEquationScan {
    /// Version of the result format.
    pub schema_version: String,
    /// Name of the PDF file.
    pub source: String,
    /// SHA-256 hash of the PDF.
    pub source_sha256: String,
    /// The equations found.
    pub equations: Vec<PdfEquation>,
    /// Notes about the scan.
    pub warnings: Vec<String>,
}

/// One equation rebuilt from positioned text.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfEquation {
    /// Page where the equation starts.
    pub page: u32,
    /// Equation number without parentheses, e.g. `3` or `2.1a`.
    pub number: Option<String>,
    /// Its area on the page.
    pub bounds: PdfBounds,
    /// Best-effort LaTeX reconstruction.
    pub latex: String,
    /// Plain text of the runs in content order.
    pub text: String,
    /// Inspection element sequences the equation was built from.
    pub source_sequences: Vec<usize>,
    /// Display equation (own line) or inline math inside a sentence.
    #[serde(default = "display_default")]
    pub display: bool,
    /// For inline math: the text of the line around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// Set when the equation is an image: its inspection element sequence.
    /// `latex` stays empty until a formula worker recognizes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_sequence: Option<usize>,
    /// Set when the display continues across a page break: the last page.
    /// `page` and `bounds` describe the part on the first page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_page: Option<u32>,
    /// Notes about this equation.
    pub warnings: Vec<String>,
}

/// Equations are display equations unless the JSON says otherwise.
fn display_default() -> bool {
    true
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
    equations_from_report(bytes, &report, page, options)
}

/// [`find_pdf_equations_bytes`] on an existing inspection of `bytes`.
pub(crate) fn equations_from_report(
    bytes: &[u8],
    report: &crate::PdfInspection,
    page: Option<u32>,
    options: &Options,
) -> Result<PdfEquationScan> {
    if let Some(p) = page
        && (p == 0 || p as usize > report.page_count)
    {
        return Err(Error::InvalidInput(
            "page not found; pages are one-based".into(),
        ));
    }
    let mut pages: BTreeMap<u32, Vec<Run>> = BTreeMap::new();
    let mut images: BTreeMap<u32, Vec<(usize, PdfBounds)>> = BTreeMap::new();
    for e in &report.elements {
        if e.kind == PdfElementKind::Image
            && page.is_none_or(|p| p == e.anchor.page)
            && let Some(b) = &e.bounds
        {
            images
                .entry(e.anchor.page)
                .or_default()
                .push((e.sequence, *b));
            pages.entry(e.anchor.page).or_default();
            continue;
        }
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
    let mut scans: Vec<PageScan> = Vec::new();
    for (number, runs) in pages {
        let rules = match rules.remove(&number) {
            Some(Some(rules)) => rules,
            Some(None) => {
                scan.warnings.push(format!(
                    "page {number}: too many drawn rules; fractions and roots are read without them"
                ));
                Vec::new()
            }
            None => Vec::new(),
        };
        let images = images.remove(&number).unwrap_or_default();
        scans.push(page_equations(number, runs, &rules, &images));
    }
    join_page_breaks(&mut scans);
    for page in scans {
        for Found { equation, .. } in page.found {
            if scan.equations.len() >= options.limits.blocks {
                scan.warnings.push("equation limit reached".into());
                return Ok(scan);
            }
            scan.equations.push(equation);
        }
    }
    Ok(scan)
}

/// Equations of one page with the layout rows of each display, and the
/// top and bottom of the page body (running headers and page numbers
/// left out).
struct PageScan {
    /// Page number.
    page: u32,
    /// The equations found.
    found: Vec<Found>,
    /// Top of the page body.
    top: f64,
    /// Bottom of the page body.
    bottom: f64,
    /// Typical font size on the page.
    h: f64,
}

/// An equation with, for displays, its layout rows and the x of the first
/// relation in its first and last row.
struct Found {
    /// The equation.
    equation: PdfEquation,
    /// Layout rows of a display.
    rows: Vec<Vec<layout::Node>>,
    /// x of the first relation in the first row.
    first_x: Option<f64>,
    /// x of the first relation in the last row.
    last_x: Option<f64>,
}

impl Found {
    /// A found equation without layout rows (inline math or an image).
    fn other(equation: PdfEquation) -> Self {
        Self {
            equation,
            rows: Vec::new(),
            first_x: None,
            last_x: None,
        }
    }
}

/// A display that ends one page body and one that starts the next become
/// one equation when at most one of them is numbered and either the break
/// falls at a relation or operator (a row starting with `=`, or ending
/// with `+`) or their relations share one column (a page-broken `align`).
/// A display that fills a whole page carries the chain on, so an equation
/// can run over any number of pages.
fn join_page_breaks(scans: &mut [PageScan]) {
    // The equation the chain would extend: (page index, equation index).
    let mut open: Option<(usize, usize)> = None;
    for k in 0..scans.len() {
        let first = (0..scans[k].found.len())
            .filter(|&i| !scans[k].found[i].rows.is_empty())
            .max_by(|&x, &y| {
                let (x, y) = (&scans[k].found[x].equation, &scans[k].found[y].equation);
                x.bounds.top.total_cmp(&y.bounds.top)
            });
        let mut joined_into = None;
        if let (Some((p, i)), Some(j)) = (open, first) {
            let (before, after) = scans.split_at_mut(k);
            let (a, b) = (&mut before[p], &mut after[0]);
            let last_page = a.found[i].equation.end_page.unwrap_or(a.page);
            let (upper, lower) = (&a.found[i], &b.found[j]);
            let aligned = matches!((upper.last_x, lower.first_x),
                (Some(x), Some(y)) if (x - y).abs() < 2.0);
            let joins = b.page == last_page + 1
                && lower.equation.bounds.top + 0.5 * b.h >= b.top
                && !(upper.equation.number.is_some() && lower.equation.number.is_some())
                && (aligned || continues(upper.rows.last(), lower.rows.first()));
            if joins {
                let lower = b.found.remove(j);
                let upper = &mut a.found[i];
                upper.rows.extend(lower.rows);
                upper.last_x = lower.last_x;
                let target = &mut upper.equation;
                target.latex = latex::aligned(&upper.rows);
                target.number = target.number.take().or(lower.equation.number);
                target.end_page = Some(b.page);
                target.text = format!("{} {}", target.text, lower.equation.text);
                target
                    .source_sequences
                    .extend(lower.equation.source_sequences);
                target.source_sequences.sort_unstable();
                target.warnings = warnings_for(&target.latex);
                target.warnings.push(format!(
                    "continues to page {}; bounds cover page {} only",
                    b.page, a.page
                ));
                // Still open when the part on this page also ends its body;
                // otherwise another display may end this page.
                let reaches_bottom = lower.equation.bounds.bottom - 0.5 * b.h <= b.bottom;
                joined_into = Some(reaches_bottom.then_some((p, i)));
            }
        }
        open = match joined_into {
            Some(Some(still_open)) => Some(still_open),
            _ => {
                let page = &scans[k];
                (0..page.found.len())
                    .filter(|&i| !page.found[i].rows.is_empty())
                    .min_by(|&x, &y| {
                        let (x, y) = (&page.found[x].equation, &page.found[y].equation);
                        x.bounds.bottom.total_cmp(&y.bounds.bottom)
                    })
                    .filter(|&i| page.found[i].equation.bounds.bottom - 0.5 * page.h <= page.bottom)
                    .map(|i| (k, i))
            }
        };
    }
}

/// A row that starts with a relation or operator continues the previous
/// row, as does a row after one that ends with one.
fn continues(previous: Option<&Vec<layout::Node>>, next: Option<&Vec<layout::Node>>) -> bool {
    let joint = |node: Option<&layout::Node>| {
        matches!(node, Some(layout::Node::Sym(s, _))
            if s.chars().count() == 1
                && s.chars().all(|c| latex::relation(c) || "+−-±∓×·⋅∗".contains(c)))
    };
    joint(next.and_then(|r| r.first())) || joint(previous.and_then(|r| r.last()))
}

/// Top and bottom of the page body: up to two outermost lines separated
/// from the rest by more than two line heights (running headers, page
/// numbers) are left out.
fn body_extent(mut boxes: Vec<(f64, f64)>, h: f64) -> (f64, f64) {
    if boxes.is_empty() {
        return (0.0, 0.0);
    }
    boxes.sort_by(|x, y| y.1.total_cmp(&x.1));
    let mut k = 0;
    while k < 2 && k + 1 < boxes.len() && boxes[k].0 - boxes[k + 1].1 > 2.0 * h {
        k += 1;
    }
    let top = boxes[k].1;
    boxes.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut k = 0;
    while k < 2 && k + 1 < boxes.len() && boxes[k + 1].0 - boxes[k].1 > 2.0 * h {
        k += 1;
    }
    (top, boxes[k].0)
}

/// One text run, as the equation reader sees it.
#[derive(Clone, Debug)]
struct Run {
    /// The inspection element it comes from.
    sequence: usize,
    /// The text.
    text: String,
    /// Font name.
    font: String,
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
    /// True for a math font.
    math_font: bool,
    /// The box is a guess and does not vote on the baseline.
    neutral: bool,
}

impl Run {
    /// A text run with its font facts: size, math or extension font, and whether it is neutral
    /// punctuation.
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

    /// Height of the run's box.
    fn height(&self) -> f64 {
        self.t - self.b
    }
}

/// True for the font names of TeX, Word and other math fonts.
fn math_font(upper: &str) -> bool {
    const MARKERS: &[&str] = &[
        "CMMI", "CMSY", "CMEX", "CMBSY", "MSAM", "MSBM", "EUFM", "EUFB", "EUSM", "EUEX", "RSFS",
        "MATH", "SYMBOL", "MTEXTRA", "MT-EXTRA", "ESINT", "TXSY", "TXEX", "TXMI", "PXSY", "PXEX",
        "PXMI", "LMMI", "LMSY", "LMEX", "STIX", "BBM", "DSROM",
    ];
    MARKERS.iter().any(|m| upper.contains(m))
}

/// The math style a font gives a character: double-struck, script, fraktur, bold, italic or
/// upright.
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

/// A group of runs on one line that may form an equation.
#[derive(Clone, Debug, Default)]
struct Segment {
    /// Indexes of the runs.
    runs: Vec<usize>,
    /// Left edge.
    l: f64,
    /// Bottom edge.
    b: f64,
    /// Right edge.
    r: f64,
    /// Top edge.
    t: f64,
    /// Largest font size.
    max_size: f64,
    /// The equation number and the run it comes from, if any.
    number: Option<(String, usize)>,
    /// Has math fonts or symbols (blocks need at least one such segment).
    evidence: bool,
}

impl Segment {
    /// Adds a run to the segment and grows its box.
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

    /// Merges another segment into this one, keeping its equation number if this has none.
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

/// The median of the values (10 when empty).
fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 10.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Finds the equations of a page: groups runs into lines and segments, separates display
/// equations from prose by fonts, gaps and centering, finds equation numbers and inline math,
/// and records the page body's top and bottom.
fn page_equations(
    page: u32,
    runs: Vec<Run>,
    rules: &[Rule],
    images: &[(usize, PdfBounds)],
) -> PageScan {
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
    let mut extents: Vec<(f64, f64)> = lines.iter().map(|(b, t, _)| (*b, *t)).collect();
    extents.extend(images.iter().map(|(_, b)| (b.bottom, b.top)));
    let (body_top, body_bottom) = body_extent(extents, h);
    let mut math: Vec<Segment> = Vec::new();
    let mut prose_lines: Vec<Segment> = Vec::new();
    // Equation numbers and whether they stand alone on their line.
    let mut numbers: Vec<(Segment, bool)> = Vec::new();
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
        let alone = members.is_empty();
        numbers.extend(trailing.map(|n| (n, alone)));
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
                prose_lines.push(s);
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
    let mut orphans: Vec<Segment> = Vec::new();
    for (n, alone) in numbers {
        let target = math
            .iter_mut()
            .filter(|s| s.l < n.l && s.number.is_none() && s.t.min(n.t) - s.b.max(n.b) > 0.0)
            .min_by(|a, b| (n.l - a.r).abs().total_cmp(&(n.l - b.r).abs()));
        let target = match target {
            Some(s) => Some(s),
            // TeX sets the number of a row too long for it on the next line
            // at the right margin.
            None if alone => math
                .iter_mut()
                .filter(|s| {
                    s.number.is_none()
                        && s.l < n.l
                        && s.r > n.l - 3.0 * h
                        && n.t <= s.b + 0.3 * h
                        && s.b - n.t < 1.0 * h
                })
                .max_by(|a, b| a.b.total_cmp(&b.b)),
            None => None,
        };
        match target {
            Some(s) => s.number = n.number,
            None => orphans.push(n),
        }
    }

    // Group math segments into blocks.
    let mut parent: Vec<usize> = (0..math.len()).collect();
    /// The representative of `i` in a union-find forest, with path halving.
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
    let blocks: Vec<Segment> = blocks
        .into_iter()
        .filter(|block| block.evidence)
        .filter(|block| block.number.is_some() || !continues_paragraph(block, &prose_lines, h))
        .filter(|block| displayed(block, &runs))
        .collect();
    let groups = environments(blocks, &runs, h);
    let mut used = vec![false; runs.len()];
    let mut out: Vec<Found> = Vec::new();
    for group in groups {
        for s in &group {
            for &i in &s.runs {
                used[i] = true;
            }
        }
        out.push(display(page, group, &runs, &bars, h));
    }
    for s in &prose_lines {
        for &i in &s.runs {
            used[i] = true;
        }
    }
    for line in &prose_lines {
        let found = inline(page, line, &runs, &mut used, &bars, h, &textual);
        out.extend(found.into_iter().map(Found::other));
    }
    let found = image_equations(page, images, &prose_lines, &orphans, &runs, h);
    out.extend(found.into_iter().map(Found::other));
    out.sort_by(|Found { equation: a, .. }, Found { equation: b, .. }| {
        b.bounds
            .top
            .total_cmp(&a.bounds.top)
            .then(a.bounds.left.total_cmp(&b.bounds.left))
    });
    PageScan {
        page,
        found: out,
        top: body_top,
        bottom: body_bottom,
        h,
    }
}

/// Images that sit on their own line like a display equation: 0.6 to 8
/// text lines tall, wider than tall and no prose beside them. A `(n)` to
/// the right on the same line becomes the number. Figures taller than
/// eight lines are skipped; small standalone figures can still match.
fn image_equations(
    page: u32,
    images: &[(usize, PdfBounds)],
    prose: &[Segment],
    numbers: &[Segment],
    runs: &[Run],
    h: f64,
) -> Vec<PdfEquation> {
    let mut out = Vec::new();
    for (sequence, b) in images {
        let (width, height) = (b.right - b.left, b.top - b.bottom);
        if height < 0.6 * h || height > 8.0 * h || width < 1.5 * h || width < 1.2 * height {
            continue;
        }
        let beside = |s: &Segment| {
            s.t.min(b.top) - s.b.max(b.bottom) > 0.3 * h.min(height)
                && s.l < b.right + 3.0 * h
                && s.r > b.left - 3.0 * h
        };
        if prose.iter().any(beside) {
            continue;
        }
        let centre = 0.5 * (b.top + b.bottom);
        let number = numbers
            .iter()
            .filter(|n| {
                n.l >= b.right - 0.5 * h && n.b <= centre + 0.5 * h && n.t >= centre - 0.5 * h
            })
            .min_by(|x, y| x.l.total_cmp(&y.l));
        let mut sequences = vec![*sequence];
        if let Some(n) = number {
            sequences.extend(n.runs.iter().map(|&i| runs[i].sequence));
        }
        out.push(PdfEquation {
            page,
            number: number.and_then(|n| n.number.as_ref().map(|(text, _)| text.clone())),
            bounds: *b,
            latex: String::new(),
            text: String::new(),
            source_sequences: sequences,
            display: true,
            context: None,
            image_sequence: Some(*sequence),
            end_page: None,
            warnings: vec![
                "equation image: LaTeX needs a formula worker (pdf-equations --recognize-images)"
                    .into(),
            ],
        });
    }
    out
}

/// Display blocks need a relation or a number and are not number tables.
fn displayed(block: &Segment, runs: &[Run]) -> bool {
    let members: Vec<&Run> = block.runs.iter().map(|&i| &runs[i]).collect();
    let text: String = members.iter().map(|r| r.text.as_str()).collect();
    let relation = text.chars().any(latex::relation) || text.contains(":=");
    let evidence = members
        .iter()
        .flat_map(|r| r.text.chars().map(move |c| (r, c)))
        .filter(|(r, c)| !c.is_whitespace() && (r.math_font || latex::math_char(*c)))
        .count();
    if !(relation || block.number.is_some()) || evidence < 2 {
        return false;
    }
    // Table rows of figures (`8.87±0.12  25.32`).
    let visible = text.chars().filter(|c| !c.is_whitespace()).count();
    let digits = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .count();
    block.number.is_some() || 5 * digits < 3 * visible
}

/// Glyphs of a block (without its number), split from runs.
fn glyphs_of(block: &Segment, runs: &[Run]) -> Vec<Glyph> {
    let mut glyphs = Vec::new();
    for &i in &block.runs {
        split(&runs[i], &mut glyphs);
    }
    glyphs
}

/// The x of the first full-size relation symbol (`=`, `<`, ...) in a block, used to align rows.
fn first_relation_x(block: &Segment, runs: &[Run], h: f64) -> Option<f64> {
    glyphs_of(block, runs)
        .into_iter()
        .filter(|g| g.size >= 0.85 * h && g.text.chars().all(latex::relation))
        .map(|g| g.bounds[0])
        .min_by(f64::total_cmp)
}

/// Rows of one `align`/`split`/`eqnarray`: a row that starts with a
/// relation or operator, follows a row ending in one, or shares the
/// column of the first relation continues the equation above. Each group
/// keeps at most one number.
fn environments(blocks: Vec<Segment>, runs: &[Run], h: f64) -> Vec<Vec<Segment>> {
    let operator = |c: char| latex::relation(c) || matches!(c, '+' | '−' | '-' | '×' | '⋅' | '·');
    let edge = |block: &Segment, first: bool| -> Option<char> {
        let glyphs = glyphs_of(block, runs);
        let main = glyphs.iter().filter(|g| g.size >= 0.85 * h);
        let pick = if first {
            main.min_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]))
        } else {
            main.max_by(|a, b| a.bounds[2].total_cmp(&b.bounds[2]))
        };
        pick.and_then(|g| g.text.chars().next())
    };
    let mut groups: Vec<Vec<Segment>> = Vec::new();
    for block in blocks {
        if let Some(group) = groups.last_mut() {
            let upper = &group[group.len() - 1];
            let gap = upper.b - block.t;
            let overlap = block.l < upper.r && upper.l < block.r;
            let numbered = group.iter().any(|s| s.number.is_some()) && block.number.is_some();
            let aligned = match (
                first_relation_x(upper, runs, h),
                first_relation_x(&block, runs, h),
            ) {
                (Some(a), Some(b)) => (a - b).abs() < 2.0,
                _ => false,
            };
            let continues = edge(&block, true).is_some_and(operator)
                || edge(upper, false).is_some_and(operator)
                || aligned;
            if (-0.3 * h..1.0 * h).contains(&gap) && overlap && !numbered && continues {
                group.push(block);
                continue;
            }
        }
        groups.push(vec![block]);
    }
    groups
}

/// The rules inside a box (fraction bars, overlines).
fn bars_in(bars: &[Bar], [l, b, r, t]: [f64; 4], h: f64) -> Vec<Bar> {
    bars.iter()
        .filter(|bar| {
            bar.y > b - 0.5 * h && bar.y < t + 0.5 * h && bar.from >= l - 2.0 && bar.to <= r + 2.0
        })
        .copied()
        .collect()
}

/// The runs' text in content order, with spaces at gaps.
fn plain_text(members: &[&Run]) -> String {
    let mut ordered = members.to_vec();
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
    plain.trim().to_string()
}

/// A warning when the LaTeX still contains characters without a LaTeX mapping.
fn warnings_for(latex: &str) -> Vec<String> {
    if latex.is_ascii() {
        Vec::new()
    } else {
        vec!["LaTeX contains characters without a LaTeX mapping".into()]
    }
}

/// Rebuilds a display equation from its segments: glyph layout per row, LaTeX, alignment points
/// and number.
fn display(page: u32, group: Vec<Segment>, runs: &[Run], bars: &[Bar], h: f64) -> Found {
    let mut rows: Vec<Vec<layout::Node>> = Vec::new();
    for block in &group {
        let glyphs = glyphs_of(block, runs);
        let bars = bars_in(bars, [block.l, block.b, block.r, block.t], h);
        for (glyphs, bars) in split_alignment(glyphs, bars, h) {
            let nodes = layout::build(glyphs, &bars);
            match nodes.as_slice() {
                [layout::Node::Rows(inner)] => rows.extend(inner.iter().cloned()),
                _ => rows.push(nodes),
            }
        }
    }
    let latex = if rows.len() == 1 {
        latex::equation(&rows[0])
    } else {
        latex::aligned(&rows)
    };
    let mut sequences = Vec::new();
    let mut number = None;
    let mut members: Vec<&Run> = Vec::new();
    for block in &group {
        if let Some((n, run)) = &block.number {
            number = Some(n.clone());
            sequences.push(runs[*run].sequence);
        }
        members.extend(block.runs.iter().map(|&i| &runs[i]));
    }
    sequences.extend(members.iter().map(|r| r.sequence));
    sequences.sort_unstable();
    let fold = |f: fn(&Segment) -> f64, min: bool| {
        group
            .iter()
            .map(f)
            .reduce(|a, b| if min { a.min(b) } else { a.max(b) })
            .unwrap_or(0.0)
    };
    let equation = PdfEquation {
        page,
        number,
        bounds: PdfBounds {
            left: fold(|s| s.l, true),
            bottom: fold(|s| s.b, true),
            right: fold(|s| s.r, false),
            top: fold(|s| s.t, false),
            estimated: true,
        },
        warnings: warnings_for(&latex),
        latex,
        text: plain_text(&members),
        source_sequences: sequences,
        display: true,
        image_sequence: None,
        end_page: None,
        context: None,
    };
    Found {
        equation,
        rows,
        first_x: group.first().and_then(|s| first_relation_x(s, runs, h)),
        last_x: group.last().and_then(|s| first_relation_x(s, runs, h)),
    }
}

/// Tightly stacked `align` rows (tall fractions touching the next row)
/// are split at the baselines of relations that share one column, before
/// any structure is built across rows.
fn split_alignment(glyphs: Vec<Glyph>, bars: Vec<Bar>, h: f64) -> Vec<(Vec<Glyph>, Vec<Bar>)> {
    let relations: Vec<&Glyph> = glyphs
        .iter()
        .filter(|g| !g.neutral && g.size >= 0.85 * h && g.text.chars().all(latex::relation))
        .collect();
    let mut best: Vec<f64> = Vec::new();
    for r in &relations {
        let mut bases: Vec<f64> = relations
            .iter()
            .filter(|o| (o.bounds[0] - r.bounds[0]).abs() < 2.0)
            .map(|o| o.base)
            .collect();
        bases.sort_by(|a, b| b.total_cmp(a));
        bases.dedup_by(|a, b| (*b - *a).abs() < 1.2 * h);
        if bases.len() > best.len() {
            best = bases;
        }
    }
    if best.len() < 2 {
        return vec![(glyphs, bars)];
    }
    let nearest = |y: f64| {
        (0..best.len())
            .min_by(|&a, &b| (best[a] - y).abs().total_cmp(&(best[b] - y).abs()))
            .unwrap_or(0)
    };
    let mut rows: Vec<(Vec<Glyph>, Vec<Bar>)> = vec![(Vec::new(), Vec::new()); best.len()];
    for g in glyphs {
        let y = if g.neutral {
            (g.bounds[1] + g.bounds[3]) / 2.0 - 0.25 * g.size
        } else {
            g.base
        };
        rows[nearest(y)].0.push(g);
    }
    for bar in bars {
        rows[nearest(bar.y - 0.25 * h)].1.push(bar);
    }
    rows.retain(|(g, _)| !g.is_empty());
    rows
}

/// Inline math of one prose line: runs in math fonts or with math symbols,
/// plus the scripts, numerators and denominators just above or below them.
fn inline(
    page: u32,
    line: &Segment,
    runs: &[Run],
    used: &mut [bool],
    bars: &[Bar],
    h: f64,
    textual: &dyn Fn(&Run) -> bool,
) -> Vec<PdfEquation> {
    let mut bases: Vec<f64> = line.runs.iter().map(|&i| runs[i].base).collect();
    bases.sort_by(f64::total_cmp);
    let baseline = bases.get(bases.len() / 2).copied().unwrap_or(line.b);
    // Text-font scripts (`d_{\text{model}}`) are math too.
    let script = |r: &Run| r.size < 0.85 * h && (r.base - baseline).abs() > 0.1 * h;
    let mathy =
        |r: &Run| r.math_font || !textual(r) || r.text.chars().any(latex::math_char) || script(r);
    // Scripts, numerators and denominators sit just above or below the line.
    let near = |k: usize, extra: &Run| {
        !used[k]
            && !line.runs.contains(&k)
            && (extra.size < 0.9 * h || extra.neutral)
            && extra.t > line.b - 0.8 * h
            && extra.b < line.t + 0.6 * h
            && extra.r > line.l - 0.5 * h
            && extra.l < line.r + 0.5 * h
    };
    let extras: Vec<usize> = (0..runs.len()).filter(|&k| near(k, &runs[k])).collect();
    let mut order: Vec<usize> = line
        .runs
        .iter()
        .copied()
        .chain(extras.iter().copied())
        .collect();
    order.sort_by(|&a, &b| runs[a].l.total_cmp(&runs[b].l));
    // Pieces in reading order: `None` breaks a group (a word, plain text).
    let mut pieces: Vec<Option<(usize, Run)>> = Vec::new();
    for i in order {
        let r = &runs[i];
        if r.text.trim().is_empty() {
            continue;
        }
        if extras.contains(&i) || (mathy(r) && (r.math_font || !textual(r) || script(r))) {
            pieces.push(Some((i, r.clone())));
        } else if mathy(r) {
            // A prose-font run such as ` = 3 be the value`: only the math
            // before the first word and after the last word counts.
            let (head, tail) = math_ends(r);
            pieces.extend(head.map(|p| Some((i, p))));
            if tail.is_some() || pieces.last().is_some_and(Option::is_some) {
                pieces.push(None);
            }
            pieces.extend(tail.map(|p| Some((i, p))));
        } else {
            pieces.push(None);
        }
    }
    let mut groups: Vec<Vec<(usize, Run)>> = Vec::new();
    let mut right: Option<f64> = None;
    for piece in pieces {
        let Some((i, r)) = piece else {
            right = None;
            continue;
        };
        let edge = r.r;
        match (right, groups.last_mut()) {
            // TeX puts thick spaces around relations.
            (Some(e), Some(g)) if r.l - e < 0.8 * h => g.push((i, r)),
            _ => groups.push(vec![(i, r)]),
        }
        right = Some(right.map_or(edge, |e: f64| e.max(edge)));
    }
    let context = plain_text(&line.runs.iter().map(|&i| &runs[i]).collect::<Vec<_>>());
    let mut out = Vec::new();
    // `=`, `&` and `_` in links are not math.
    if context.contains("://") || context.contains("www.") {
        return out;
    }
    for mut group in groups {
        // Punctuation after the math belongs to the sentence.
        while group
            .last()
            .is_some_and(|(_, r)| r.text.trim().chars().all(|c| ".,;:".contains(c)))
        {
            group.pop();
        }
        let marker = |c: char| "∗*†‡§¶‖•∙◦ .,;:".contains(c);
        let real = group.iter().any(|(_, r)| {
            (r.math_font && r.text.chars().any(|c| !marker(c)))
                || r.text.chars().any(|c| latex::math_char(c) && !marker(c))
        });
        // A lone operator between words (`GNMT + RL`) is prose.
        let operand = group
            .iter()
            .any(|(_, r)| r.text.chars().any(char::is_alphanumeric));
        if !real || !operand {
            continue;
        }
        let l = group.iter().map(|(_, r)| r.l).fold(f64::INFINITY, f64::min);
        let r = group
            .iter()
            .map(|(_, r)| r.r)
            .fold(f64::NEG_INFINITY, f64::max);
        for (i, _) in &group {
            used[*i] = true;
        }
        let mut glyphs = Vec::new();
        for (_, run) in &group {
            split(run, &mut glyphs);
        }
        // Drop a trailing sentence comma or full stop typeset in math.
        if let Some(last) = glyphs
            .iter()
            .enumerate()
            .filter(|(_, g)| g.size >= 0.9 * h)
            .max_by(|a, b| a.1.bounds[2].total_cmp(&b.1.bounds[2]))
            .map(|(k, _)| k)
            && matches!(glyphs[last].text.as_str(), "," | "." | ";" | ":")
        {
            glyphs.remove(last);
        }
        let bounds = group
            .iter()
            .fold([l, line.b, r, line.t], |[l, b, r, t], (_, x)| {
                [l.min(x.l), b.min(x.b), r.max(x.r), t.max(x.t)]
            });
        let latex = latex::equation(&layout::build(glyphs, &bars_in(bars, bounds, h)));
        if latex.is_empty() {
            continue;
        }
        let member_runs: Vec<&Run> = group.iter().map(|(_, r)| r).collect();
        let mut sequences: Vec<usize> = member_runs.iter().map(|r| r.sequence).collect();
        sequences.sort_unstable();
        sequences.dedup();
        out.push(PdfEquation {
            page,
            number: None,
            bounds: PdfBounds {
                left: bounds[0],
                bottom: bounds[1],
                right: bounds[2],
                top: bounds[3],
                estimated: true,
            },
            warnings: warnings_for(&latex),
            latex,
            text: plain_text(&member_runs),
            source_sequences: sequences,
            display: false,
            image_sequence: None,
            end_page: None,
            context: Some(context.clone()),
        });
    }
    out
}

/// The math before the first and after the last word (two or more
/// letters) of a prose-font run, as runs with proportional bounds.
fn math_ends(run: &Run) -> (Option<Run>, Option<Run>) {
    let chars: Vec<char> = run.text.chars().collect();
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut k = 0;
    while k < chars.len() {
        if chars[k].is_alphabetic() {
            let start = k;
            while k < chars.len() && chars[k].is_alphabetic() {
                k += 1;
            }
            if k - start >= 2 {
                words.push((start, k));
            }
        } else {
            k += 1;
        }
    }
    let Some((&(first, _), &(_, last))) = words.first().zip(words.last()) else {
        return (Some(run.clone()), None);
    };
    let width = (run.r - run.l) / chars.len().max(1) as f64;
    let piece = |from: usize, to: usize| {
        let text: String = chars[from..to].iter().collect();
        (text.chars().any(latex::math_char)).then(|| Run {
            text,
            l: run.l + width * from as f64,
            r: run.l + width * to as f64,
            ..run.clone()
        })
    };
    (piece(0, first), piece(last, chars.len()))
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
fn continues_paragraph(block: &Segment, prose: &[Segment], h: f64) -> bool {
    prose.iter().any(|p| {
        let gap = p.b - block.t;
        (-0.2 * h..0.6 * h).contains(&gap) && (block.l - p.l).abs() < 2.0 && block.r <= p.r + 2.0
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

/// Width weight of a character, for splitting a run's box into glyphs.
fn weight(c: char) -> f64 {
    match c {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' | '(' | ')' | '['
        | ']' | 'f' | 't' | 'r' | ' ' => 0.5,
        'm' | 'w' | 'M' | 'W' => 1.4,
        _ => 1.0,
    }
}

/// True for combining diacritical marks.
fn combining(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x20D0..=0x20FF)
}

/// Splits a run into glyphs, sharing its width among its characters; combining marks stay with
/// their base.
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

    /// Equation numbers like (1), (2.3), (A.1) and (4b) are recognized; other parentheses are
    /// not.
    #[test]
    fn equation_numbers() {
        assert_eq!(equation_number("(1)").as_deref(), Some("1"));
        assert_eq!(equation_number(" (2.3) ").as_deref(), Some("2.3"));
        assert_eq!(equation_number("(A.1)").as_deref(), Some("A.1"));
        assert_eq!(equation_number("(4b)").as_deref(), Some("4b"));
        assert_eq!(equation_number("(x)"), None);
        assert_eq!(equation_number("(see 3)"), None);
    }

    /// Math fonts are recognized by name.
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
