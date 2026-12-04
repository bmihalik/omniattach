// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for ebook format handling: case-insensitive extensions, malformed MOBI and EPUB
//! files, and the input limit checked before parsing.

#![cfg(feature = "documents")]

use omniattach::documents::{Options, extract_bytes};
use omniattach::{Error, Format};

/// Ebook extensions are matched in any case.
#[test]
fn ebook_extensions_are_case_insensitive() {
    assert_eq!(Format::from_name("BOOK.MOBI"), Format::Mobi);
    assert_eq!(Format::from_name("BOOK.EPUB"), Format::Epub);
    assert_eq!(Format::from_name("BOOK.AZW3"), Format::Azw3);
}

/// A broken MOBI is an error, not text.
#[test]
fn malformed_mobi_is_not_treated_as_text() {
    assert!(matches!(
        extract_bytes("book.mobi", b"plain text", &Options::default()),
        Err(Error::InvalidInput(_))
    ));
}

/// A broken EPUB is an error, not text.
#[test]
fn malformed_epub_is_not_treated_as_text() {
    assert!(extract_bytes("book.epub", b"not a ZIP", &Options::default()).is_err());
}

/// The input limit is checked before parsing.
#[test]
fn input_limit_applies_before_ebook_parsing() {
    let mut options = Options::default();
    options.limits.input_bytes = 1;
    assert!(matches!(
        extract_bytes("book.mobi", b"too big", &options),
        Err(Error::Limit(_))
    ));
}
