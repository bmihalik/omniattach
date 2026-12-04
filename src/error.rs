// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The error type of the whole crate, shared by the facade, the document parsers, the
//! external tools and the model store. Each variant maps to a stable error code and exit
//! code, which the CLI reports.

use crate::{FallbackReport, Format, Goal};
use std::path::PathBuf;

/// Result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors of the whole crate: routing, document parsing, external tools and fallback.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file or I/O error.
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid JSON.
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A CSV error.
    #[cfg(feature = "documents")]
    #[error("CSV: {0}")]
    Csv(#[from] csv::Error),
    /// Invalid settings or options.
    #[error("invalid configuration: {0}")]
    Configuration(String),
    /// The input format could not be detected.
    #[error("input format is unknown; specify request.format or use an explicit route")]
    UnknownFormat,
    /// The document readers do not support this format.
    #[error("unsupported document format: {0}")]
    UnsupportedFormat(String),
    /// No route converts this format for this goal.
    #[error("no route for {format:?} -> {goal:?}")]
    NoRoute { format: Format, goal: Goal },
    /// Several routes fit; the caller must choose one.
    #[error("multiple eligible routes: {0:?}; select request.route explicitly")]
    AmbiguousRoute(Vec<String>),
    /// No route has this id.
    #[error("unknown route: {0}")]
    UnknownRoute(String),
    /// The chosen route does not accept this format or goal.
    #[error("route {route} does not accept {format:?} -> {goal:?}")]
    RouteMismatch {
        /// The chosen route.
        route: String,
        /// The input format.
        format: Format,
        /// The requested goal.
        goal: Goal,
    },
    /// The route needs external programs, which the policy forbids.
    #[error("external execution is disabled by policy")]
    ExternalDisabled,
    /// The conversion was cancelled.
    #[error("operation cancelled")]
    Cancelled,
    /// The conversion ran out of time.
    #[error("conversion deadline exceeded")]
    Deadline,
    /// One external process ran too long; the limit in milliseconds.
    #[error("process timed out after {0} ms")]
    Timeout(u64),
    /// A size or count limit was exceeded.
    #[error("resource limit exceeded: {0}")]
    Limit(String),
    /// The input is invalid.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// XML input needs a table mapping.
    #[error("XML table mapping required; set Options::xml_table")]
    MappingRequired,
    /// A document could not be read.
    #[error("conversion failed: {0}")]
    Parse(String),
    /// A converter's or tool's output is invalid.
    #[error("invalid output: {0}")]
    InvalidOutput(String),
    /// An external program could not be started.
    #[error("cannot execute {program}: {source}")]
    Spawn {
        /// The program that failed to start.
        program: PathBuf,
        /// Why it failed.
        source: std::io::Error,
    },
    /// An external process ended with an error; its exit code and standard error.
    #[error("process failed ({code:?}): {stderr}")]
    ProcessFailed { code: Option<i32>, stderr: String },
    /// The operation is not supported on this platform or build.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// A converter failed.
    #[error("converter {route}: {message}")]
    Converter { route: String, message: String },
    /// No fallback candidate gave an acceptable result.
    #[error("fallback candidates exhausted without an accepted result")]
    FallbackExhausted,
    /// A fallback chain failed; the report and the last error.
    #[error("fallback failed: {source}")]
    Fallback {
        /// What was tried.
        report: Box<FallbackReport>,
        /// The error that ended the chain.
        #[source]
        source: Box<Error>,
    },
}
