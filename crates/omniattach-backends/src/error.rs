// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The error type of the backends crate.

use std::path::PathBuf;

/// Result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors raised by backends and process runs.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file or I/O error.
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    /// Invalid JSON.
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The program could not be started.
    #[error("cannot execute {program}: {source}")]
    Spawn {
        /// The program that failed to start.
        program: PathBuf,
        /// Why it failed.
        source: std::io::Error,
    },
    /// The process ran too long; the limit in milliseconds.
    #[error("process timed out after {0} ms")]
    Timeout(u64),
    /// The run was cancelled.
    #[error("operation cancelled")]
    Cancelled,
    /// A size or count limit was exceeded.
    #[error("output limit exceeded: {0}")]
    Limit(String),
    /// The process ended with an error; its exit code and standard error.
    #[error("process failed ({code:?}): {stderr}")]
    ProcessFailed { code: Option<i32>, stderr: String },
    /// The backend settings are invalid.
    #[error("invalid configuration: {0}")]
    Configuration(String),
    /// The backend's output is invalid.
    #[error("invalid backend output: {0}")]
    InvalidOutput(String),
    /// The input file is invalid.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// No backend has this name.
    #[error("backend not registered: {0}")]
    UnknownBackend(String),
    /// The operation is not supported.
    #[error("unsupported: {0}")]
    Unsupported(String),
}
