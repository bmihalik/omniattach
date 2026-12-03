//! Tables and display equations inside ordinary PDF extraction.
//!
//! The document is inspected once; [`crate::pdf_tables`] and
//! [`crate::pdf_equations`] report which text runs (inspection sequences)
//! each table and equation was built from. The line builder records the
//! runs of every text line, so a line made (mostly) of such runs is
//! replaced: the first one by the table or equation block, the others are
//! dropped. Everything else is extracted as before.
use crate::pdf_equations::PdfEquation;
use crate::pdf_tables::PdfTable;
use crate::{Cell, Document, Options, PdfElementKind, SourceSpan, Table};
use std::collections::BTreeMap;

pub(super) enum Element {
    Table(PdfTable),
    Equation(PdfEquation),
}

/// Tables and equations of a PDF with the runs they cover.
pub(super) struct Elements {
    pub items: Vec<Element>,
    /// Per page: inspection sequence of each text run, in content order.
    page_runs: BTreeMap<u32, Vec<usize>>,
    /// Inspection sequence -> index into `items`.
    owner: BTreeMap<usize, usize>,
}

impl Elements {
    /// Find tables and equations as `options` asks. Failures leave the
    /// ordinary text untouched and are reported as diagnostics.
    pub fn find(doc: &mut Document, bytes: &[u8], options: &Options) -> Option<Self> {
        if !options.pdf_tables && !options.pdf_equations {
            return None;
        }
        let report = match crate::inspect_pdf_bytes(&doc.source.name, bytes, options) {
            Ok(r) => r,
            Err(e) => {
                doc.warn(
                    "PDF_ELEMENTS_SKIPPED",
                    format!("Tables and equations not extracted: {e}"),
                );
                return None;
            }
        };
        let mut page_runs: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for e in &report.elements {
            if e.kind == PdfElementKind::Text && e.text.as_deref().is_some_and(|t| !t.is_empty()) {
                page_runs.entry(e.anchor.page).or_default().push(e.sequence);
            }
        }
        let mut found = Self {
            items: Vec::new(),
            page_runs,
            owner: BTreeMap::new(),
        };
        if options.pdf_tables {
            match crate::pdf_tables::tables_from_report(
                &doc.source.name,
                bytes,
                &report,
                None,
                &options.pdf_table_join,
                options,
            ) {
                // One-column or one-row candidates are mostly boxes and
                // frames around prose; they stay text.
                Ok(set) => {
                    for table in set.tables {
                        if table.columns >= 2 && table.rows >= 2 {
                            let sequences = table.source_sequences.clone();
                            found.claim(Element::Table(table), &sequences, false);
                        }
                    }
                }
                Err(e) => doc.warn("PDF_TABLES_SKIPPED", format!("Tables not extracted: {e}")),
            }
        }
        if options.pdf_equations {
            match crate::pdf_equations::equations_from_report(bytes, &report, None, options) {
                Ok(scan) => {
                    for eq in scan.equations {
                        if eq.display && eq.image_sequence.is_none() && !eq.latex.trim().is_empty()
                        {
                            let sequences = eq.source_sequences.clone();
                            found.claim(Element::Equation(eq), &sequences, true);
                        }
                    }
                }
                Err(e) => doc.warn(
                    "PDF_EQUATIONS_SKIPPED",
                    format!("Equations not extracted: {e}"),
                ),
            }
        }
        let (tables, equations) = found.items.iter().fold((0, 0), |(t, q), item| match item {
            Element::Table(_) => (t + 1, q),
            Element::Equation(_) => (t, q + 1),
        });
        if tables + equations > 0 {
            doc.warn(
                "PDF_ELEMENTS",
                format!(
                    "{tables} table(s) and {equations} display equation(s) replace the text \
                     lines they were built from (see pdf-tables-all and pdf-equations)"
                ),
            );
        }
        Some(found)
    }

    /// Record `item` as the owner of `sequences`; with `yield_to_others`,
    /// nothing is claimed when any of them already has an owner (a table
    /// wins over an equation inside it).
    fn claim(&mut self, item: Element, sequences: &[usize], yield_to_others: bool) {
        if sequences.is_empty()
            || (yield_to_others && sequences.iter().any(|s| self.owner.contains_key(s)))
        {
            return;
        }
        let index = self.items.len();
        self.items.push(item);
        for s in sequences {
            self.owner.entry(*s).or_insert(index);
        }
    }

    /// Per line of `page`, the element that owns at least half of its runs.
    /// `None` for every line when the page's runs do not match the
    /// inspection (then the page is left as text).
    pub fn line_owners(
        &self,
        page: u32,
        run_count: usize,
        line_runs: &[Vec<usize>],
    ) -> Vec<Option<usize>> {
        let none = vec![None; line_runs.len()];
        let Some(sequences) = self.page_runs.get(&page) else {
            return none;
        };
        if sequences.len() != run_count {
            return none;
        }
        line_runs
            .iter()
            .map(|runs| {
                let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
                for r in runs {
                    if let Some(owner) = sequences.get(*r).and_then(|s| self.owner.get(s)) {
                        *counts.entry(*owner).or_default() += 1;
                    }
                }
                counts
                    .into_iter()
                    .max_by_key(|(_, n)| *n)
                    .filter(|(_, n)| !runs.is_empty() && 2 * n >= runs.len())
                    .map(|(owner, _)| owner)
            })
            .collect()
    }

    /// Add element `index` to the document at the current position.
    pub fn emit(&self, doc: &mut Document, index: usize, options: &Options) -> crate::Result<()> {
        if doc.blocks.len() >= options.limits.blocks {
            return Err(crate::Error::LimitExceeded("PDF blocks".into()));
        }
        match &self.items[index] {
            Element::Table(table) => {
                let mut cells = table.plain_cells();
                let header = if table.first_row_is_header && !cells.is_empty() {
                    Some(cells.remove(0))
                } else {
                    None
                };
                let width = table.columns;
                if (cells.len() + 1).saturating_mul(width) > options.limits.cells {
                    return Err(crate::Error::LimitExceeded("PDF table cells".into()));
                }
                let source = SourceSpan {
                    page: Some(table.page),
                    ..Default::default()
                };
                let columns = match header {
                    Some(h) => h,
                    None => (1..=width).map(|i| format!("column_{i}")).collect(),
                };
                let rows = cells
                    .into_iter()
                    .map(|row| {
                        let mut row: Vec<Cell> = row.into_iter().map(Cell::text).collect();
                        row.resize(width, Cell::default());
                        row
                    })
                    .collect();
                doc.add_table(Table {
                    id: String::new(),
                    name: None,
                    columns,
                    has_header: table.first_row_is_header,
                    rows,
                    source,
                });
            }
            Element::Equation(eq) => doc.paragraph(
                crate::BlockKind::Equation {
                    number: eq.number.clone(),
                },
                eq.latex.trim().to_owned(),
                SourceSpan {
                    page: Some(eq.page),
                    ..Default::default()
                },
            ),
        }
        Ok(())
    }

    /// Whether `page` holds part of a table that spans several pages (its
    /// "(continued)" captions are dropped).
    pub fn continued_on(&self, page: u32) -> bool {
        self.items.iter().any(|item| {
            matches!(item, Element::Table(t)
                if t.page != t.end_page && t.parts.iter().any(|p| p.page == page))
        })
    }
}

/// A caption that only says a table continues: `(continued)`, `Table 1.1
/// (continued)`, `Table 3.1 Continued` (a marker, plus at most the word
/// "table", numbers and punctuation).
pub(super) fn continuation_marker(text: &str, options: &Options) -> bool {
    if text.contains('\n') || text.chars().count() > 80 {
        return false;
    }
    let mut rest = text.to_lowercase();
    let mut found = false;
    for marker in &options.pdf_table_join.markers {
        let marker = marker.to_lowercase();
        if rest.contains(&marker) {
            found = true;
            rest = rest.replace(&marker, " ");
        }
    }
    found
        && rest
            .replace("table", " ")
            .chars()
            .all(|c| c.is_whitespace() || c.is_ascii_digit() || c.is_ascii_punctuation())
}
