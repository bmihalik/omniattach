// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Local document and media conversion for LLM ingestion.
//!
//! - [`documents`] (feature `documents`): in-process parsers for Office, ODF, ebooks, PDF
//!   (with tables and equations), HTML, CSV, JSON and XML. It never starts a process.
//! - [`backends`] (feature `backends`): adapters for installed tools (Poppler, Tesseract,
//!   LibreOffice, FFmpeg, whisper.cpp, MinerU, Marker, formula workers).
//! - [`model_store`] (feature `models`): model downloads from Hugging Face.
//! - The crate root: explicit routes, policy, staging, bundles and export. Fallback is opt-in.
#[cfg(feature = "backends")]
pub mod backends;

mod bundle;

mod context;

#[cfg(feature = "documents")]
pub mod documents;

mod engine;

mod error;

mod fallback;

mod format;

mod limits;

#[cfg(feature = "models")]
pub mod model_store;

mod pipeline;

mod request;

mod routes;

pub use bundle::*;
pub use context::*;
pub use engine::*;
pub use error::*;
pub use fallback::*;
pub use format::*;
pub use limits::Limits;
pub use pipeline::*;
pub use request::*;
#[cfg(feature = "backends")]
pub use routes::ExternalAdapter;

// The Rust examples in the Markdown guides compile as doctests, so they stay in step with the API.
#[cfg(all(
    doctest,
    feature = "documents",
    feature = "backends",
    feature = "models"
))]
mod guide_examples {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../docs/FORMATS.md")]
    struct Formats;
    #[doc = include_str!("../docs/EXTERNAL-TOOLS.md")]
    struct ExternalTools;
    #[doc = include_str!("../docs/PDF-ELEMENTS.md")]
    struct PdfElements;
    #[doc = include_str!("../docs/ARCHITECTURE.md")]
    struct Architecture;
}
