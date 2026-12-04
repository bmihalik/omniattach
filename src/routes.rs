// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The built-in routes and the builder methods that register them: portable text and Markdown,
//! the document parsers, PDF images and equations, external tools and layout converters.

#[cfg(feature = "documents")]
pub(crate) mod documents;

#[cfg(feature = "backends")]
mod external;

#[cfg(feature = "backends")]
mod layout;

#[cfg(all(feature = "documents", feature = "backends"))]
mod pdf_equations;

#[cfg(feature = "documents")]
pub(crate) mod pdf_images;

pub(crate) mod portable;

#[cfg(feature = "backends")]
pub use external::ExternalAdapter;
