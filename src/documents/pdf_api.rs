// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! [`Pdf`]: one entry point for everything the parsers can read from a PDF file:
//! the document, element inspection, table candidates and tables (joined over pages),
//! native and image equations, and the image projection.

use crate::Format;
use crate::documents::pdf_equations::{
    EquationDocument, EquationLimits, EquationRecognizer, PdfEquationScan,
};
use crate::documents::pdf_tables::{
    PdfTableConversion, PdfTableDiscovery, PdfTableJoin, PdfTableSet, ocr::PdfTableOcrPage,
};
use crate::documents::{Document, Options, PdfInspection, Result};

/// A PDF file in memory with the options used to read it.
///
/// `name` identifies the file in reports; it is never opened. Read a file with
/// [`crate::documents::read_file`] first.
///
/// ```no_run
/// use omniattach::documents::{Options, Pdf, read_file};
/// let options = Options::default();
/// let bytes = read_file("paper.pdf", &options)?;
/// let pdf = Pdf::new("paper.pdf", &bytes, &options);
/// let tables = pdf.tables(None, &Default::default())?;
/// let equations = pdf.equations(Some(1))?;
/// # Ok::<(), omniattach::Error>(())
/// ```
#[derive(Clone, Copy)]
pub struct Pdf<'a> {
    /// Name used in reports, such as the file name.
    name: &'a str,
    /// The PDF bytes.
    bytes: &'a [u8],
    /// Limits and reading options.
    options: &'a Options,
}

impl<'a> Pdf<'a> {
    /// A PDF named `name` with the content `bytes`, read with `options`.
    pub fn new(name: &'a str, bytes: &'a [u8], options: &'a Options) -> Self {
        Self {
            name,
            bytes,
            options,
        }
    }

    /// The text document, with tables and equations placed in the text as the options allow.
    pub fn document(&self) -> Result<Document> {
        crate::documents::extract_as(self.name, self.bytes, Format::Pdf, self.options)
    }

    /// The text document with the page images exported as assets.
    pub fn document_with_images(&self) -> Result<Document> {
        crate::documents::pdf_images::extract_pdf_with_images(self.name, self.bytes, self.options)
    }

    /// The document with the selected equation images recognized as LaTeX by `recognizer`.
    pub fn document_with_equations(
        &self,
        selected_block_ids: &[String],
        recognizer: &mut dyn EquationRecognizer,
        limits: &EquationLimits,
    ) -> Result<EquationDocument> {
        crate::documents::pdf_equations::extract_pdf_with_equations(
            self.name,
            self.bytes,
            self.options,
            selected_block_ids,
            recognizer,
            limits,
        )
    }

    /// The raw elements of every page: text runs, images, and table and equation hints.
    pub fn inspect(&self) -> Result<PdfInspection> {
        crate::documents::pdf::inspect_pdf_bytes(self.name, self.bytes, self.options)
    }

    /// The table candidates found on `page` (one-based).
    pub fn table_candidates(&self, page: u32) -> Result<PdfTableDiscovery> {
        crate::documents::pdf_tables::discover_pdf_tables_bytes(
            self.name,
            self.bytes,
            page,
            self.options,
        )
    }

    /// Candidate `candidate` (one-based) of `page`, converted to a table.
    pub fn table(&self, page: u32, candidate: usize) -> Result<PdfTableConversion> {
        crate::documents::pdf_tables::convert_pdf_table_bytes(
            self.name,
            self.bytes,
            page,
            candidate,
            self.options,
        )
    }

    /// Every table of `pages` (inclusive, one-based; all pages when `None`), with tables that
    /// continue on the next page joined as `join` allows.
    pub fn tables(&self, pages: Option<(u32, u32)>, join: &PdfTableJoin) -> Result<PdfTableSet> {
        crate::documents::pdf_tables::extract_pdf_tables_bytes(
            self.name,
            self.bytes,
            pages,
            join,
            self.options,
        )
    }

    /// The table candidates found in the OCR words of a scanned page.
    pub fn ocr_table_candidates(&self, page: &PdfTableOcrPage) -> Result<PdfTableDiscovery> {
        crate::documents::pdf_tables::ocr::discover_ocr_tables(
            self.name,
            self.bytes,
            page,
            self.options,
        )
    }

    /// Candidate `candidate` (one-based) of a scanned page, converted to a table.
    pub fn ocr_table(
        &self,
        page: &PdfTableOcrPage,
        candidate: usize,
    ) -> Result<PdfTableConversion> {
        crate::documents::pdf_tables::ocr::convert_ocr_table(
            self.name,
            self.bytes,
            page,
            candidate,
            self.options,
        )
    }

    /// The equations of `page` (all pages when `None`), rebuilt as LaTeX.
    pub fn equations(&self, page: Option<u32>) -> Result<PdfEquationScan> {
        crate::documents::pdf_equations::find_pdf_equations_bytes(
            self.name,
            self.bytes,
            page,
            self.options,
        )
    }
}
