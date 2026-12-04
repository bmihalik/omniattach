// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The PDF content-stream interpreter shared by text extraction and element inspection.
//! It tracks the graphics and text state, decodes text runs with their fonts and
//! positions, follows Form XObjects within limits, and groups runs into lines. With an
//! element collector it also records LFE candidates (images, paths, text boxes).

use crate::documents::{Error, Options, Result};
use lopdf::{Dictionary, Document, Encoding, Object, ObjectId, content::Content};
use std::{collections::BTreeMap, ops::Range, rc::Rc};

mod candidates;

mod tex_encoding;

use candidates::{Collector, PathTrace, TextRun, bounds};
pub use candidates::{PdfBounds, PdfElement, PdfElementAnchor, PdfElementKind};

/// A PDF transformation matrix `[a b c d e f]`.
#[derive(Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    /// The identity matrix.
    const ID: Self = Self([1., 0., 0., 1., 0., 0.]);

    /// A translation matrix.
    fn translate(x: f64, y: f64) -> Self {
        Self([1., 0., 0., 1., x, y])
    }

    /// This transformation followed by `other`.
    fn then(self, other: Self) -> Self {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i, j, k, l] = other.0;
        Self([
            a * g + b * i,
            a * h + b * j,
            c * g + d * i,
            c * h + d * j,
            e * g + f * i + k,
            e * h + f * j + l,
        ])
    }

    /// Where the matrix maps the origin.
    fn origin(self) -> (f64, f64) {
        (self.0[4], self.0[5])
    }

    /// Transforms a point.
    fn point(self, x: f64, y: f64) -> [f64; 2] {
        let (x, y) = Self::translate(x, y).then(self).origin();
        [x, y]
    }

    /// The vertical scale factor (used for the font size on the page).
    fn y_scale(self) -> f64 {
        self.0[2].hypot(self.0[3])
    }
}

/// Baseline angle in degrees (counter-clockwise), when at least 0.5 degrees.
fn text_angle(device: Matrix) -> Option<f64> {
    let angle = device.0[1].atan2(device.0[0]).to_degrees();
    (angle.is_finite() && angle.abs() >= 0.5).then_some(angle)
}

/// A PDF number as f64.
fn number(o: &Object) -> Option<f64> {
    let n = match o {
        Object::Integer(n) => *n as f64,
        Object::Real(n) => *n as f64,
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// Follows a reference to its object.
fn resolve<'a>(pdf: &'a Document, o: &'a Object) -> &'a Object {
    match o {
        Object::Reference(id) => pdf.get_object(*id).unwrap_or(o),
        _ => o,
    }
}

/// The dictionary an object is or refers to.
fn dict<'a>(pdf: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    resolve(pdf, o).as_dict().ok()
}

/// A matrix from six PDF numbers.
fn matrix(items: &[Object]) -> Option<Matrix> {
    if items.len() != 6 {
        return None;
    }
    let v: Vec<_> = items.iter().map(number).collect::<Option<_>>()?;
    Some(Matrix([v[0], v[1], v[2], v[3], v[4], v[5]]))
}

/// Two numbers at `index` as a point.
fn xy(items: &[Object], index: usize) -> Option<[f64; 2]> {
    Some([number(items.get(index)?)?, number(items.get(index + 1)?)?])
}

/// The resource dictionary of a page, inherited from its parents when missing.
fn resources(pdf: &Document, page: ObjectId) -> Option<&Dictionary> {
    let mut current = pdf.get_dictionary(page).ok()?;
    for _ in 0..32 {
        if let Ok(r) = current.get(b"Resources") {
            return dict(pdf, r);
        }
        current = dict(pdf, current.get(b"Parent").ok()?)?;
    }
    None
}

/// A named resource of a category (`Font`, `XObject`, ...).
fn resource<'a>(
    pdf: &'a Document,
    r: Option<&'a Dictionary>,
    category: &[u8],
    name: &[u8],
) -> Option<&'a Object> {
    dict(pdf, r?.get(category).ok()?)?.get(name).ok()
}

/// What the text reader needs to know about one font.
struct Font<'a> {
    /// BaseFont without a subset prefix (`ABCDEF+CMMI10` -> `CMMI10`).
    name: Option<String>,
    /// Computer Modern built-in encoding, for CM fonts without ToUnicode.
    tex: Option<&'static [&'static str; 128]>,
    /// TeX table for codes a ToUnicode map leaves as U+FFFD (CMEX pieces).
    tex_fallback: Option<&'static [&'static str; 128]>,
    /// How character codes map to text.
    encoding: Option<Encoding<'a>>,
    /// True for a two-byte CID font.
    cid: bool,
    /// Glyph widths by character code.
    widths: BTreeMap<u32, f64>,
    /// CID width ranges: first code mapped to the last code and the width.
    ranges: BTreeMap<u32, (u32, f64)>,
    /// Width of glyphs not listed.
    default_width: f64,
}

impl<'a> Font<'a> {
    /// Reads what text extraction needs from a font: name without subset prefix, encoding and
    /// ToUnicode map, widths, and whether it uses two-byte codes.
    fn new(pdf: &'a Document, d: &'a Dictionary) -> Self {
        let cid = d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Type0".as_slice());
        let name = d
            .get(b"BaseFont")
            .ok()
            .map(|o| resolve(pdf, o))
            .and_then(|o| o.as_name().ok())
            // Subset fonts are named `ABCDEF+Name`; the six-letter tag is dropped.
            .map(|n| {
                let n = String::from_utf8_lossy(n);
                match n.split_once('+') {
                    Some((prefix, rest)) if prefix.len() == 6 => rest.to_owned(),
                    _ => n.into_owned(),
                }
            });
        // Computer Modern fonts without a ToUnicode map use the built-in TeX encodings.
        let table = (!cid)
            .then(|| name.as_deref().and_then(tex_encoding::table))
            .flatten();
        let tex = table.filter(|_| d.get(b"ToUnicode").is_err());
        let mut font = Self {
            name,
            tex,
            tex_fallback: table,
            encoding: d.get_font_encoding(pdf).ok(),
            cid,
            widths: BTreeMap::new(),
            ranges: BTreeMap::new(),
            // Composite (Type0) fonts take their widths from the descendant CID font: `DW` is the
            // default and `W` lists either `start [w1 w2 ...]` or `start end w` entries.
            default_width: if cid { 1000. } else { 500. },
        };
        if cid {
            let descendant = d
                .get(b"DescendantFonts")
                .ok()
                .map(|o| resolve(pdf, o))
                .and_then(|o| o.as_array().ok())
                .and_then(|a| a.first())
                .and_then(|o| dict(pdf, o));
            if let Some(d) = descendant {
                font.default_width = d
                    .get(b"DW")
                    .ok()
                    .map(|o| resolve(pdf, o))
                    .and_then(number)
                    .unwrap_or(1000.);
                if let Some(w) = d
                    .get(b"W")
                    .ok()
                    .map(|o| resolve(pdf, o))
                    .and_then(|o| o.as_array().ok())
                {
                    let mut i = 0;
                    while i < w.len() {
                        let Some(start) = number(resolve(pdf, &w[i]))
                            .filter(|n| *n >= 0. && *n <= u32::MAX as f64)
                        else {
                            break;
                        };
                        let start = start as u32;
                        match w.get(i + 1).map(|o| resolve(pdf, o)) {
                            Some(Object::Array(run)) => {
                                for (k, n) in run.iter().enumerate() {
                                    if let (Some(code), Some(n)) = (
                                        u32::try_from(k).ok().and_then(|k| start.checked_add(k)),
                                        number(resolve(pdf, n)),
                                    ) {
                                        font.widths.insert(code, n);
                                    }
                                }
                                i += 2;
                            }
                            Some(last) => {
                                let (Some(end), Some(width)) = (
                                    number(last),
                                    w.get(i + 2).and_then(|o| number(resolve(pdf, o))),
                                ) else {
                                    break;
                                };
                                if end >= start as f64 && end <= u32::MAX as f64 {
                                    font.ranges.insert(start, (end as u32, width));
                                }
                                i += 3;
                            }
                            None => break,
                        }
                    }
                }
            }
        // Simple fonts list one width per code from `FirstChar`.
        } else {
            let first = d
                .get(b"FirstChar")
                .ok()
                .map(|o| resolve(pdf, o))
                .and_then(number)
                .unwrap_or(0.) as u32;
            if let Some(w) = d
                .get(b"Widths")
                .ok()
                .map(|o| resolve(pdf, o))
                .and_then(|o| o.as_array().ok())
            {
                for (k, n) in w.iter().enumerate() {
                    if let (Some(code), Some(n)) = (
                        u32::try_from(k).ok().and_then(|k| first.checked_add(k)),
                        number(resolve(pdf, n)),
                    ) {
                        font.widths.insert(code, n);
                    }
                }
            }
        }
        font
    }

    /// The advance width of a character code in text space units.
    fn width(&self, code: u32) -> f64 {
        self.widths
            .get(&code)
            .copied()
            .or_else(|| {
                self.ranges
                    .range(..=code)
                    .next_back()
                    .and_then(|(_, (end, w))| (code <= *end).then_some(*w))
            })
            .unwrap_or(self.default_width)
    }

    /// How far a string moves the text position, with character and word spacing.
    fn advance(&self, bytes: &[u8], state: &State<'_>) -> f64 {
        let codes: Vec<u32> = if self.cid {
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u32::from(u16::from_be_bytes(*c)))
                .collect()
        } else {
            bytes.iter().map(|c| u32::from(*c)).collect()
        };
        codes
            .into_iter()
            .map(|code| {
                self.width(code) / 1000. * state.size
                    + state.char_spacing
                    + if !self.cid && code == 32 {
                        state.word_spacing
                    } else {
                        0.
                    }
            })
            .sum::<f64>()
            * state.scale
    }
}

/// The graphics and text state while a content stream is read.
#[derive(Clone)]
struct State<'a> {
    /// The current transformation matrix.
    ctm: Matrix,
    /// The current font.
    font: Option<Rc<Font<'a>>>,
    /// Font size.
    size: f64,
    /// Extra space after each character.
    char_spacing: f64,
    /// Extra space after each space character.
    word_spacing: f64,
    /// Horizontal scaling, as a fraction.
    scale: f64,
    /// Line spacing.
    leading: f64,
    /// Text rise above the baseline.
    rise: f64,
}

impl Default for State<'_> {
    /// The initial graphics state: identity matrix, no font.
    fn default() -> Self {
        Self {
            ctm: Matrix::ID,
            font: None,
            size: 0.,
            char_spacing: 0.,
            word_spacing: 0.,
            scale: 1.,
            leading: 0.,
            rise: 0.,
        }
    }
}

/// One piece of text shown on a page.
struct Run {
    /// Start position.
    x: f64,
    /// End position.
    end: f64,
    /// Baseline position.
    y: f64,
    /// Text height.
    height: f64,
    /// The text.
    text: String,
    /// A word gap comes before it.
    space: bool,
}

/// The text read from one PDF page.
pub(super) struct Page {
    /// The text lines.
    pub lines: Vec<String>,
    /// Per line, the page's text runs (in content order) it holds.
    pub line_runs: Vec<Vec<usize>>,
    /// Per line, the byte range of each of `line_runs` in the line text.
    pub line_ranges: Vec<Vec<Range<usize>>>,
    /// Tables of an OCR page, each with the line it comes before.
    pub ocr_tables: Vec<(usize, crate::documents::pdf_tables::PdfTableConversion)>,
    /// Text runs on the page; equals the inspection's non-empty text
    /// elements of the page, in the same order.
    pub run_count: usize,
    /// Text runs that could not be decoded.
    pub undecoded: usize,
    /// Real-valued TJ adjustments read as word gaps.
    pub real_gaps: usize,
    /// Elements collected for inspection.
    pub elements: Vec<PdfElement>,
    /// Inline images that were skipped.
    pub unsupported_inline_images: usize,
}

/// Reads one page's content streams and collects text runs, within limits.
struct Reader {
    /// Text runs so far.
    runs: Vec<Run>,
    /// Text runs that could not be decoded.
    undecoded: usize,
    /// Real-valued TJ adjustments read as word gaps.
    real_gaps: usize,
    /// A word gap comes before the next run.
    pending_space: bool,
    /// Content stream bytes still allowed.
    content_left: usize,
    /// Operations still allowed.
    ops_left: usize,
    /// Form uses still allowed.
    forms_left: usize,
    /// Output text bytes still allowed.
    output_left: usize,
    /// Collects inspection elements, when requested.
    collector: Option<Collector>,
    /// Number of operations read so far.
    operation: usize,
    /// Most path segments kept per path.
    max_segments: usize,
    /// Inline images that were skipped.
    unsupported_inline_images: usize,
}

impl Reader {
    /// Decodes a shown string to text, records its position and gap, and moves the text matrix.
    fn show(
        &mut self,
        bytes: &[u8],
        state: &State<'_>,
        tm: &mut Matrix,
        active: &[ObjectId],
    ) -> Result<()> {
        let Some(font) = &state.font else {
            self.undecoded += 1;
            if let Some(c) = &mut self.collector {
                c.text(
                    self.operation,
                    active,
                    TextRun {
                        text: None,
                        area: None,
                        gap: self.pending_space,
                        rotation: None,
                        font: None,
                    },
                )?;
            }
            return Ok(());
        };
        let text = match font.tex {
            Some(table) => Some(tex_encoding::decode(table, bytes)),
            None => font
                .encoding
                .as_ref()
                .and_then(|e| Document::decode_text(e, bytes).ok())
                .map(|text| match font.tex_fallback {
                    Some(table)
                        if text.contains('\u{FFFD}') && text.chars().count() == bytes.len() =>
                    {
                        text.chars()
                            .zip(bytes)
                            .map(|(c, b)| {
                                if c == '\u{FFFD}' {
                                    tex_encoding::decode(table, &[*b])
                                } else {
                                    c.to_string()
                                }
                            })
                            .collect()
                    }
                    _ => text,
                }),
        };
        let device = Matrix::translate(0., state.rise).then(*tm).then(state.ctm);
        let (x, y) = device.origin();
        let height = (state.size * device.y_scale()).abs();
        *tm = Matrix::translate(font.advance(bytes, state), 0.).then(*tm);
        let (end, end_y) = Matrix::translate(0., state.rise)
            .then(*tm)
            .then(state.ctm)
            .origin();
        if ![x, y, height, end, end_y].iter().all(|n| n.is_finite()) {
            return Err(Error::Parse("non-finite PDF text geometry".into()));
        }
        // Rotated runs: enclose the transformed baseline-to-cap quad.
        let rotation = text_angle(device);
        let area = |estimated| match rotation {
            None => bounds([[x, y], [end, y + height.max(1.)]], estimated),
            Some(_) => {
                let up = [device.0[2] * state.size, device.0[3] * state.size];
                bounds(
                    [
                        [x, y],
                        [end, end_y],
                        [x + up[0], y + up[1]],
                        [end + up[0], end_y + up[1]],
                    ],
                    estimated,
                )
            }
        };
        if font.cid && !bytes.len().is_multiple_of(2) {
            self.undecoded += 1;
        }
        if let Some(text) = text {
            self.output_left = self
                .output_left
                .checked_sub(text.len())
                .ok_or_else(|| Error::Limit("PDF decoded text bytes".into()))?;
            if !text.is_empty() {
                if let Some(c) = &mut self.collector {
                    c.text(
                        self.operation,
                        active,
                        TextRun {
                            text: Some(&text),
                            area: area(true)?,
                            gap: self.pending_space,
                            rotation,
                            font: font.name.as_deref(),
                        },
                    )?;
                } else {
                    self.runs.push(Run {
                        x,
                        end,
                        y,
                        height: height.max(1.),
                        text,
                        space: self.pending_space,
                    });
                }
                self.pending_space = false;
            }
        } else {
            self.undecoded += 1;
            if let Some(c) = &mut self.collector {
                c.text(
                    self.operation,
                    active,
                    TextRun {
                        text: None,
                        area: area(true)?,
                        gap: self.pending_space,
                        rotation,
                        font: font.name.as_deref(),
                    },
                )?;
            }
        }
        Ok(())
    }

    /// Interprets a content stream: graphics and text state, text showing, paths, marked
    /// content and Form XObjects (recursively, within the limits).
    fn content<'a>(
        &mut self,
        pdf: &'a Document,
        bytes: &[u8],
        r: Option<&'a Dictionary>,
        mut state: State<'a>,
        depth: usize,
        active: &mut Vec<ObjectId>,
    ) -> Result<()> {
        self.content_left = self
            .content_left
            .checked_sub(bytes.len())
            .ok_or_else(|| Error::Limit("PDF page and Form content bytes".into()))?;
        let content =
            Content::decode(bytes).map_err(|e| Error::Parse(format!("PDF content: {e}")))?;
        // Graphics states saved by `q`, the text and line matrices, and the current path (only
        // traced when elements are collected).
        let mut stack = Vec::new();
        let (mut tm, mut tlm) = (Matrix::ID, Matrix::ID);
        let mut path = self
            .collector
            .as_ref()
            .map(|_| PathTrace::new(self.max_segments));
        for op in content.operations {
            // Every operator counts against the content operation budget.
            self.ops_left = self
                .ops_left
                .checked_sub(1)
                .ok_or_else(|| Error::Limit("PDF content operations".into()))?;
            if self.collector.is_some() {
                self.operation += 1;
            }
            let a = &op.operands;
            let first = a.first().and_then(number);
            match op.operator.as_str() {
                // Graphics state: save, restore and transform the coordinate system.
                "q" => {
                    if stack.len() >= 128 {
                        return Err(Error::Limit("PDF graphics stack".into()));
                    }
                    stack.push(state.clone());
                }
                "Q" => {
                    if let Some(s) = stack.pop() {
                        state = s;
                    }
                }
                "cm" => {
                    if let Some(m) = matrix(a) {
                        state.ctm = m.then(state.ctm);
                    }
                }
                // Text objects and the text state (font, spacing, scale, leading, rise).
                "BT" => {
                    tm = Matrix::ID;
                    tlm = Matrix::ID;
                }
                "Tf" => {
                    state.font = a
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .and_then(|n| resource(pdf, r, b"Font", n))
                        .and_then(|o| dict(pdf, o))
                        .map(|d| Rc::new(Font::new(pdf, d)));
                    state.size = a.get(1).and_then(number).unwrap_or(state.size);
                }
                "Tc" => state.char_spacing = first.unwrap_or(0.),
                "Tw" => state.word_spacing = first.unwrap_or(0.),
                "Tz" => state.scale = first.unwrap_or(100.) / 100.,
                "TL" => state.leading = first.unwrap_or(0.),
                "Ts" => state.rise = first.unwrap_or(0.),
                // Text positioning: move to the next line or set the text matrix.
                "Td" | "TD" => {
                    if let (Some(x), Some(y)) = (first, a.get(1).and_then(number)) {
                        if op.operator == "TD" {
                            state.leading = -y;
                        }
                        tlm = Matrix::translate(x, y).then(tlm);
                        tm = tlm;
                    }
                }
                "Tm" => {
                    if let Some(m) = matrix(a) {
                        tlm = m;
                        tm = m;
                    }
                }
                "T*" => {
                    tlm = Matrix::translate(0., -state.leading).then(tlm);
                    tm = tlm;
                }
                // Text showing. `'` and `"` first move to the next line (`"` also sets the spacing).
                "Tj" | "TJ" | "'" | "\"" => {
                    if op.operator == "'" || op.operator == "\"" {
                        if op.operator == "\"" {
                            state.word_spacing = first.unwrap_or(0.);
                            state.char_spacing = a.get(1).and_then(number).unwrap_or(0.);
                        }
                        tlm = Matrix::translate(0., -state.leading).then(tlm);
                        tm = tlm;
                    }
                    let items: Vec<&Object> = match op.operator.as_str() {
                        "TJ" => a
                            .first()
                            .and_then(|o| o.as_array().ok())
                            .map(|v| v.iter().collect())
                            .unwrap_or_default(),
                        "\"" => a.get(2).into_iter().collect(),
                        _ => a.first().into_iter().collect(),
                    };
                    for item in items {
                        self.ops_left = self
                            .ops_left
                            .checked_sub(1)
                            .ok_or_else(|| Error::Limit("PDF text operations".into()))?;
                        match item {
                            // Strings are shown; a number in a TJ array shifts the next glyphs by thousandths of the
                            // font size (negative values move right). A gap wider than 0.18 em is a word space.
                            Object::String(b, _) => self.show(b, &state, &mut tm, active)?,
                            _ => {
                                if let Some(n) = number(item) {
                                    tm = Matrix::translate(
                                        -n / 1000. * state.size * state.scale,
                                        0.,
                                    )
                                    .then(tm);
                                    if n < -180. {
                                        self.pending_space = true;
                                        if matches!(item, Object::Real(_)) {
                                            self.real_gaps += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // Marked content and inline images are only of interest to the element collector.
                "BMC" | "BDC" => {
                    if let Some(c) = &mut self.collector
                        && let Some(tag) = a.first().and_then(|o| o.as_name().ok())
                    {
                        c.tag(self.operation, active, tag)?;
                    }
                }
                "BI" => {
                    if self.collector.is_some() {
                        self.unsupported_inline_images += 1;
                    }
                }
                // Path construction, traced for table rulings and other drawn elements.
                "m" | "l" => {
                    if let Some(path) = &mut path {
                        if let Some([x, y]) = xy(a, 0) {
                            let p = state.ctm.point(x, y);
                            if op.operator == "m" {
                                path.move_to(p)?;
                            } else {
                                path.line_to(p)?;
                            }
                        } else {
                            path.clear();
                        }
                    }
                }
                "re" => {
                    if let Some(path) = &mut path {
                        if let (Some([x, y]), Some([w, h])) = (xy(a, 0), xy(a, 2)) {
                            path.rectangle([
                                state.ctm.point(x, y),
                                state.ctm.point(x + w, y),
                                state.ctm.point(x + w, y + h),
                                state.ctm.point(x, y + h),
                            ])?;
                        } else {
                            path.clear();
                        }
                    }
                }
                "h" => {
                    if let Some(path) = &mut path {
                        path.close()?;
                    }
                }
                "c" | "v" | "y" => {
                    if let Some(path) = &mut path {
                        if let Some([x, y]) = xy(a, if op.operator == "c" { 4 } else { 2 }) {
                            path.curve_end(state.ctm.point(x, y))?;
                        } else {
                            path.clear();
                        }
                    }
                }
                // Path painting ends the path: stroked and filled paths become candidates.
                "S" | "s" | "B" | "B*" | "b" | "b*" | "f" | "F" | "f*" | "n" => {
                    if let Some(path) = &mut path {
                        if matches!(op.operator.as_str(), "s" | "b" | "b*") {
                            path.close()?;
                        }
                        if matches!(op.operator.as_str(), "S" | "s" | "B" | "B*" | "b" | "b*")
                            && let Some(area) = path.grid()?
                            && let Some(c) = &mut self.collector
                        {
                            c.grid(self.operation, active, area)?;
                        }
                        path.clear();
                    }
                }
                // XObjects: images are recorded as candidates; forms are read recursively with their
                // own matrix and resources, within the depth and invocation limits and without cycles.
                "Do" => {
                    let Some(name) = a.first().and_then(|o| o.as_name().ok()) else {
                        continue;
                    };
                    let Some(o) = resource(pdf, r, b"XObject", name) else {
                        continue;
                    };
                    let Object::Stream(s) = resolve(pdf, o) else {
                        continue;
                    };
                    let subtype = s
                        .dict
                        .get(b"Subtype")
                        .and_then(Object::as_name)
                        .unwrap_or(b"");
                    if subtype == b"Image" {
                        if let Some(c) = &mut self.collector {
                            let object = if let Object::Reference(id) = o {
                                Some(*id)
                            } else {
                                None
                            };
                            let size = |key: &[u8]| {
                                s.dict
                                    .get(key)
                                    .ok()
                                    .map(|o| resolve(pdf, o))
                                    .and_then(|o| o.as_i64().ok())
                                    .and_then(|n| u32::try_from(n).ok())
                                    .filter(|n| *n > 0)
                            };
                            let pixels = size(b"Width").zip(size(b"Height")).map(|(w, h)| [w, h]);
                            c.image(
                                self.operation,
                                active,
                                object,
                                name,
                                bounds(
                                    [
                                        state.ctm.point(0., 0.),
                                        state.ctm.point(1., 0.),
                                        state.ctm.point(1., 1.),
                                        state.ctm.point(0., 1.),
                                    ],
                                    false,
                                )?,
                                pixels,
                            )?;
                        }
                        continue;
                    }
                    if subtype != b"Form" {
                        continue;
                    }
                    if depth >= 32 {
                        return Err(Error::Limit("PDF Form depth".into()));
                    }
                    self.forms_left = self.forms_left.checked_sub(1).ok_or_else(|| {
                        Error::Limit("PDF Form invocations (pdf_form_invocations)".into())
                    })?;
                    let id = if let Object::Reference(id) = o {
                        Some(*id)
                    } else {
                        None
                    };
                    if id.is_some_and(|id| active.contains(&id)) {
                        return Err(Error::InvalidInput("cyclic PDF Form invocation".into()));
                    }
                    let data = s
                        .get_plain_content_with_limit(self.content_left)
                        .map_err(|e| Error::Parse(format!("PDF Form content: {e}")))?;
                    let mut child = state.clone();
                    if let Some(m) = s
                        .dict
                        .get(b"Matrix")
                        .ok()
                        .map(|o| resolve(pdf, o))
                        .and_then(|o| o.as_array().ok())
                        .and_then(|a| matrix(a))
                    {
                        child.ctm = m.then(child.ctm);
                    }
                    let child_r = match s.dict.get(b"Resources") {
                        Ok(o) => dict(pdf, o),
                        Err(_) => r,
                    };
                    // A pending word space belongs to the text around the form, not inside it.
                    let pending = self.pending_space;
                    self.pending_space = false;
                    if let Some(id) = id {
                        active.push(id);
                    }
                    self.content(pdf, &data, child_r, child, depth + 1, active)?;
                    if id.is_some() {
                        active.pop();
                    }
                    self.pending_space = pending;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// The text lines of a page without element inspection.
pub(super) fn page(pdf: &Document, id: ObjectId, options: &Options) -> Result<Page> {
    let page = analyze_page(pdf, id, options, None)?;
    debug_assert!(page.elements.is_empty() && page.unsupported_inline_images == 0);
    Ok(page)
}

/// Reads one page: its text lines with runs and ranges, and with a page number its inspection
/// elements.
pub(super) fn analyze_page(
    pdf: &Document,
    id: ObjectId,
    options: &Options,
    page_number: Option<u32>,
) -> Result<Page> {
    if page_number == Some(0) {
        return Err(Error::InvalidInput(
            "PDF inspection pages are one-based".into(),
        ));
    }
    let limit = options.limits.archive_bytes.min(usize::MAX as u64) as usize;
    let data = pdf
        .get_page_content_with_limit(id, limit)
        .map_err(|e| Error::Parse(format!("PDF page content: {e}")))?;
    let mut reader = Reader {
        runs: Vec::new(),
        undecoded: 0,
        real_gaps: 0,
        pending_space: false,
        content_left: limit,
        ops_left: options.limits.xml_nodes as usize,
        forms_left: options.limits.pdf_form_invocations,
        output_left: limit,
        collector: page_number.map(|p| Collector::new(p, options.limits.blocks)),
        operation: 0,
        max_segments: options.limits.pdf_path_segments,
        unsupported_inline_images: 0,
    };
    reader.content(
        pdf,
        &data,
        resources(pdf, id),
        State::default(),
        0,
        &mut Vec::new(),
    )?;
    let IndexedLines {
        lines,
        runs: line_runs,
        ranges: line_ranges,
    } = build_lines_indexed(
        &reader
            .runs
            .iter()
            .map(|r| LineRun {
                x: r.x,
                end: r.end,
                y: r.y,
                height: r.height,
                text: &r.text,
                space: r.space,
            })
            .collect::<Vec<_>>(),
    );
    let run_count = reader.runs.len();
    Ok(Page {
        lines,
        line_runs,
        line_ranges,
        ocr_tables: Vec::new(),
        run_count,
        undecoded: reader.undecoded,
        real_gaps: reader.real_gaps,
        elements: reader.collector.map(Collector::finish).unwrap_or_default(),
        unsupported_inline_images: reader.unsupported_inline_images,
    })
}

/// Positioned text used by the line builder. Shared by ordinary extraction and
/// the image projection so both apply identical spacing and paragraph rules.
pub(crate) struct LineRun<'a> {
    /// Start position.
    pub x: f64,
    /// End position.
    pub end: f64,
    /// Baseline position.
    pub y: f64,
    /// Text height.
    pub height: f64,
    /// The text.
    pub text: &'a str,
    /// A word gap comes before it.
    pub space: bool,
}

/// Join runs into lines. Baseline changes above 0.5 x height start a line,
/// horizontal gaps above 0.18 x height insert a space, and gaps above 2.6 x
/// height or 1.45 x the modal line gap start a paragraph (empty line).
pub(crate) fn build_lines(runs: &[LineRun<'_>]) -> Vec<String> {
    build_lines_indexed(runs).lines
}

/// Lines with, per line, the indices of the runs in it and their byte
/// ranges in the line text.
pub(crate) struct IndexedLines {
    /// The text lines.
    pub lines: Vec<String>,
    /// The runs on each line.
    pub runs: Vec<Vec<usize>>,
    /// Where each run's text sits in its line.
    pub ranges: Vec<Vec<Range<usize>>>,
}

/// [`build_lines`] with the runs of every line.
pub(crate) fn build_lines_indexed(runs: &[LineRun<'_>]) -> IndexedLines {
    let mut gaps = BTreeMap::<i64, usize>::new();
    for pair in runs.windows(2) {
        let dy = (pair[1].y - pair[0].y).abs();
        let height = pair[0].height.max(pair[1].height);
        if dy > 0.5 * height && dy <= 2.6 * height {
            *gaps.entry((dy * 2.).round() as i64).or_default() += 1;
        }
    }
    let common = gaps
        .iter()
        .max_by(|(a, n), (b, m)| n.cmp(m).then_with(|| b.cmp(a)))
        .map(|(g, _)| *g as f64 / 2.);
    let mut out = String::new();
    // Line number (count of '\n' so far) at which each run starts.
    let mut run_line = Vec::with_capacity(runs.len());
    // Byte offset in `out` where each line starts.
    let mut line_starts = vec![0usize];
    let mut newlines = 0usize;
    let mut last: Option<&LineRun<'_>> = None;
    for run in runs {
        let mut new_line = false;
        if let Some(prev) = last {
            let dy = (run.y - prev.y).abs();
            let size = prev.height.max(run.height);
            if dy > 0.5 * size {
                let len = out.trim_end_matches([' ', '\t']).len();
                out.truncate(len);
                if !out.is_empty() {
                    out.push('\n');
                    newlines += 1;
                    line_starts.push(out.len());
                    if dy > 2.6 * size || common.is_some_and(|g| dy > 1.45 * g) {
                        out.push('\n');
                        newlines += 1;
                        line_starts.push(out.len());
                    }
                }
                new_line = true;
            } else if run.x - prev.end > 0.18 * size {
                push_space(&mut out);
            }
        }
        if run.space && !new_line {
            push_space(&mut out);
        }
        let start = out.len() - line_starts[newlines];
        for c in run.text.chars() {
            if c.is_whitespace() {
                push_space(&mut out);
            } else if !c.is_control() {
                out.push(c);
            }
        }
        run_line.push((newlines, start..out.len() - line_starts[newlines]));
        last = Some(run);
    }
    let lines: Vec<String> = out.lines().map(|l| l.trim_end().to_owned()).collect();
    let mut members = vec![Vec::new(); lines.len()];
    let mut ranges = vec![Vec::new(); lines.len()];
    for (index, (line, range)) in run_line.into_iter().enumerate() {
        if let (Some(m), Some(r)) = (members.get_mut(line), ranges.get_mut(line)) {
            let len = lines[line].len();
            m.push(index);
            r.push(range.start.min(len)..range.end.min(len));
        }
    }
    IndexedLines {
        lines,
        runs: members,
        ranges,
    }
}

/// Adds a space unless the text is empty or already ends with one.
fn push_space(out: &mut String) {
    if !out.is_empty() && !out.ends_with([' ', '\n']) {
        out.push(' ');
    }
}

/// The index of the first (or last) non-empty line.
fn edge(lines: &[String], first: bool) -> Option<usize> {
    if first {
        lines.iter().position(|l| !l.trim().is_empty())
    } else {
        lines.iter().rposition(|l| !l.trim().is_empty())
    }
}

/// True when a line is only a page number (digits or roman numerals, maybe between dashes).
fn page_number(line: &str) -> bool {
    let s = line.trim().trim_matches(['-', '–', '—', ' ']);
    !s.is_empty()
        && s.len() <= 8
        && (s.chars().all(|c| c.is_ascii_digit()) || s.chars().all(|c| "ivxlcdm".contains(c)))
}

/// A line without digits and with collapsed spaces, to recognize running headers and footers.
fn furniture_key(line: &str) -> String {
    line.chars()
        .filter(|c| !c.is_ascii_digit())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Removes page numbers and running headers and footers (the same first or last line on many
/// pages); returns how many lines were removed.
pub(super) fn remove_furniture(pages: &mut [Page]) -> usize {
    let mut removed = 0;
    // Page numbers at the top or bottom edge of a page. Two rounds, so a number under a
    // removed line is found too.
    for _ in 0..2 {
        for page in pages.iter_mut() {
            let mut drop = Vec::new();
            for first in [true, false] {
                if let Some(i) = edge(&page.lines, first)
                    && page_number(&page.lines[i])
                    && !drop.contains(&i)
                {
                    drop.push(i);
                }
            }
            drop.sort_unstable();
            for i in drop.into_iter().rev() {
                page.lines.remove(i);
                if i < page.line_runs.len() {
                    page.line_runs.remove(i);
                }
                if i < page.line_ranges.len() {
                    page.line_ranges.remove(i);
                }
                for (at, _) in &mut page.ocr_tables {
                    if *at > i {
                        *at -= 1;
                    }
                }
                removed += 1;
            }
        }
    }
    // Running headers and footers: edge lines that repeat (digits ignored) on at least a
    // quarter of the pages, and at least three.
    let threshold = (pages.len() / 4).max(3);
    for _ in 0..2 {
        let mut counts: [BTreeMap<String, usize>; 2] = Default::default();
        for page in pages.iter() {
            for (slot, first) in [true, false].into_iter().enumerate() {
                if let Some(i) = edge(&page.lines, first) {
                    let key = furniture_key(&page.lines[i]);
                    if !key.is_empty() && key.chars().count() <= 80 {
                        *counts[slot].entry(key).or_default() += 1;
                    }
                }
            }
        }
        for page in pages.iter_mut() {
            let mut drop = Vec::new();
            for (slot, first) in [true, false].into_iter().enumerate() {
                if let Some(i) = edge(&page.lines, first)
                    && counts[slot]
                        .get(&furniture_key(&page.lines[i]))
                        .is_some_and(|n| *n >= threshold)
                    && !drop.contains(&i)
                {
                    drop.push(i);
                }
            }
            // Never empty a page that has real text.
            let nonempty = page.lines.iter().filter(|l| !l.trim().is_empty()).count();
            if nonempty > 1 && drop.len() >= nonempty {
                continue;
            }
            drop.sort_unstable();
            for i in drop.into_iter().rev() {
                page.lines.remove(i);
                if i < page.line_runs.len() {
                    page.line_runs.remove(i);
                }
                if i < page.line_ranges.len() {
                    page.line_ranges.remove(i);
                }
                for (at, _) in &mut page.ocr_tables {
                    if *at > i {
                        *at -= 1;
                    }
                }
                removed += 1;
            }
        }
    }
    removed
}
