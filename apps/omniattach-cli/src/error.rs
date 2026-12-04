// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! CLI errors with stable codes and exit codes, printed as JSON, and the build facts reported
//! by `capabilities`.

use serde::Serialize;
/// Result type of the CLI.
pub type Result<T> = std::result::Result<T, CliError>;

/// A CLI error with a code and an exit status.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct CliError {
    /// Short machine-readable code.
    pub code: &'static str,
    /// Human-readable description.
    pub message: String,
    /// Process exit status.
    pub exit: u8,
}

impl CliError {
    /// An error with a code, message and exit code.
    pub fn new(code: &'static str, message: impl Into<String>, exit: u8) -> Self {
        Self {
            code,
            message: message.into(),
            exit,
        }
    }

    /// INVALID_ARGUMENT, exit 2.
    pub fn usage(message: impl Into<String>) -> Self {
        Self::new("INVALID_ARGUMENT", message, 2)
    }

    /// UNSUPPORTED, exit 4.
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new("UNSUPPORTED", message, 4)
    }

    /// INVALID_INPUT, exit 3.
    pub fn input(message: impl Into<String>) -> Self {
        Self::new("INVALID_INPUT", message, 3)
    }

    /// LIMIT_EXCEEDED; names the `--max-*` flag when the message names a
    /// configurable limit, e.g. `PDF Form invocations (pdf_form_invocations)`.
    pub fn limit(message: impl Into<String>) -> Self {
        Self::new("LIMIT_EXCEEDED", limit_hint(message.into()), 6)
    }

    /// The error as the JSON object printed on stderr.
    pub fn as_json(&self) -> serde_json::Value {
        serde_json::json!({"schema":"omniattach-cli/error/0.1","error":{"code":self.code,"message":self.message},"exit_code":self.exit})
    }
}

impl From<std::io::Error> for CliError {
    /// I/O errors are IO_ERROR, exit 3.
    fn from(error: std::io::Error) -> Self {
        Self::new("IO_ERROR", error.to_string(), 3)
    }
}

impl From<serde_json::Error> for CliError {
    /// JSON errors are usage errors.
    fn from(error: serde_json::Error) -> Self {
        Self::usage(error.to_string())
    }
}

/// Which optional features this binary was built with.
#[derive(Debug, Serialize)]
pub struct BuildSupport {
    /// In-process document routes (Office, ODF, ebooks, PDF, HTML, XML).
    pub documents: bool,
    /// `pdf-tables --ocr` (pdftoppm and tesseract from PATH).
    pub table_ocr: bool,
    /// `pdf-equations --recognize-images` and `--pdf-image-equations`.
    pub equation_worker: bool,
    /// External backend routes (`--external-backends`; PDF `ocr` option).
    pub external_adapter: bool,
    /// `--whisper-hub` (whisper.cpp models from the Hugging Face cache).
    pub models: bool,
    /// Program version.
    pub version: &'static str,
}

impl Default for BuildSupport {
    /// The features this binary was built with.
    fn default() -> Self {
        Self {
            documents: cfg!(feature = "documents"),
            table_ocr: cfg!(feature = "table-ocr"),
            equation_worker: cfg!(feature = "equation-worker"),
            external_adapter: cfg!(feature = "backends"),
            models: cfg!(feature = "models"),
            version: env!("CARGO_PKG_VERSION"),
        }
    }
}

/// Append the CLI flag for a limit named in `message`.
pub fn limit_hint(message: String) -> String {
    /// Limit names in parser messages and the CLI flags that raise them.
    const FLAGS: [(&str, &str); 2] = [
        ("(pdf_form_invocations)", "--max-pdf-forms"),
        ("(pdf_path_segments)", "--max-pdf-path-segments"),
    ];
    match FLAGS.iter().find(|(name, _)| message.contains(name)) {
        Some((_, flag)) => format!("{message}; raise it with {flag}"),
        None => message,
    }
}
