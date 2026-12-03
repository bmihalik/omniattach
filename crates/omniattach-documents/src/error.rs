// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The error type of the documents crate.

use thiserror::Error;

/// Errors raised while reading documents.
#[derive(Debug, Error)]
pub enum Error {
    /// The format is not supported.
    #[error("unsupported document format: {0}")]
    UnsupportedFormat(String),
    /// The format needs a Cargo feature that is turned off.
    #[error("format {0} requires a Cargo feature that is disabled")]
    FeatureDisabled(String),
    /// The input is invalid.
    #[error("{0}")]
    InvalidInput(String),
    /// A size or count limit was exceeded.
    #[error("resource limit exceeded: {0}")]
    LimitExceeded(String),
    /// XML input needs a table mapping.
    #[error("XML table mapping required; use extract_xml_table or Options::xml_table")]
    MappingRequired,
    /// The file could not be read.
    #[error("conversion failed: {0}")]
    Parse(String),
    /// A file or I/O error.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A CSV error.
    #[error(transparent)]
    Csv(#[from] csv::Error),
    /// Invalid JSON.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// Result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;
