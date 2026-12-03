// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The error type of the facade, with the stable error codes and exit codes the CLI reports.

use crate::{FallbackReport, Format, Goal};
/// Result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors raised by the conversion engine.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file or I/O error.
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid JSON.
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// Invalid settings or options.
    #[error("invalid configuration: {0}")]
    Configuration(String),
    /// The input format could not be detected.
    #[error("input format is unknown; specify request.format or use an explicit route")]
    UnknownFormat,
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
    /// A size or count limit was exceeded.
    #[error("size limit exceeded: {0}")]
    Limit(String),
    /// The input is invalid.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// The converter's output is invalid.
    #[error("invalid output: {0}")]
    InvalidOutput(String),
    /// A converter failed.
    #[error("converter {route}: {message}")]
    Converter { route: String, message: String },
    /// An error from an external backend.
    #[cfg(feature = "backends")]
    #[error(transparent)]
    Backend(#[from] omniattach_backends::Error),
    /// An error from the document readers.
    #[cfg(feature = "documents")]
    #[error(transparent)]
    Document(#[from] omniattach_documents::Error),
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
