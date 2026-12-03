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

#[cfg(feature = "backends")]
mod backend_adapter;

mod bundle;

mod context;

#[cfg(feature = "documents")]
pub mod documents;

mod documents_adapter;

#[cfg(feature = "documents")]
mod documents_defaults;

mod engine;

mod error;

mod fallback;

mod format;

mod limits;

#[cfg(feature = "backends")]
mod layout_adapter;

#[cfg(feature = "models")]
mod model_progress;

#[cfg(feature = "models")]
pub mod model_store;

#[cfg(all(feature = "documents", feature = "backends"))]
mod pdf_equations_adapter;

#[cfg(feature = "documents")]
mod pdf_images_adapter;

mod pipeline;

mod portable;

mod request;

#[cfg(feature = "backends")]
pub use backend_adapter::*;
pub use bundle::*;
pub use context::*;
pub use documents_adapter::*;
pub use engine::*;
pub use error::*;
pub use fallback::*;
pub use format::*;
pub use limits::Limits;
pub use pipeline::*;
pub use request::*;
