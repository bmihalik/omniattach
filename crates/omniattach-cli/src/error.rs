use serde::Serialize;
pub type Result<T> = std::result::Result<T, CliError>;
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct CliError {
    pub code: &'static str,
    pub message: String,
    pub exit: u8,
}
impl CliError {
    pub fn new(code: &'static str, message: impl Into<String>, exit: u8) -> Self {
        Self {
            code,
            message: message.into(),
            exit,
        }
    }
    pub fn usage(message: impl Into<String>) -> Self {
        Self::new("INVALID_ARGUMENT", message, 2)
    }
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new("UNSUPPORTED", message, 4)
    }
    pub fn input(message: impl Into<String>) -> Self {
        Self::new("INVALID_INPUT", message, 3)
    }
    /// LIMIT_EXCEEDED; names the `--max-*` flag when the message names a
    /// configurable limit, e.g. `PDF Form invocations (pdf_form_invocations)`.
    pub fn limit(message: impl Into<String>) -> Self {
        Self::new("LIMIT_EXCEEDED", limit_hint(message.into()), 6)
    }
    pub fn as_json(&self) -> serde_json::Value {
        serde_json::json!({"schema":"omniattach-cli/error/0.1","error":{"code":self.code,"message":self.message},"exit_code":self.exit})
    }
}
impl From<std::io::Error> for CliError {
    fn from(error: std::io::Error) -> Self {
        Self::new("IO_ERROR", error.to_string(), 3)
    }
}
impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> Self {
        Self::usage(error.to_string())
    }
}
#[derive(Debug, Serialize)]
pub struct BuildSupport {
    pub facade: bool,
    /// In-process document routes (Office, ODF, ebooks, PDF, HTML, XML).
    pub documents: bool,
    /// `pdf-tables --ocr` (pdftoppm and tesseract from PATH).
    pub table_ocr: bool,
    /// `pdf-equations --recognize-images` and `--pdf-image-equations`.
    pub equation_worker: bool,
    /// External backend routes (`--external-backends`; PDF `ocr` option).
    pub external_adapter: bool,
    pub version: &'static str,
}
impl Default for BuildSupport {
    fn default() -> Self {
        Self {
            facade: cfg!(feature = "facade"),
            documents: cfg!(feature = "documents"),
            table_ocr: cfg!(feature = "table-ocr"),
            equation_worker: cfg!(feature = "equation-worker"),
            external_adapter: cfg!(feature = "backends"),
            version: env!("CARGO_PKG_VERSION"),
        }
    }
}

/// Append the CLI flag for a limit named in `message`.
pub fn limit_hint(message: String) -> String {
    const FLAGS: [(&str, &str); 2] = [
        ("(pdf_form_invocations)", "--max-pdf-forms"),
        ("(pdf_path_segments)", "--max-pdf-path-segments"),
    ];
    match FLAGS.iter().find(|(name, _)| message.contains(name)) {
        Some((_, flag)) => format!("{message}; raise it with {flag}"),
        None => message,
    }
}
