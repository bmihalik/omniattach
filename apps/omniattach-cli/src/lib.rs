// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Machine-friendly command-line boundary for the omniattach workspace.
//!
//! `probe` and `xml-probe` work without the conversion facade. The default build converts
//! through the `omniattach` library; a build without the `facade` feature is inspection-only.
//!
//! ```
//! use clap::Parser;
//! use omniattach_cli::args::{Cli,Command};
//! let cli=Cli::try_parse_from(["omniattach","probe","input.pdf"]).unwrap();
//! assert!(matches!(cli.command,Command::Probe(_)));
//! ```
pub mod args;

pub mod error;

#[cfg(feature = "facade")]
pub mod facade;

pub mod probe;

pub mod runtime;

pub mod service;

pub mod xml;

pub use error::{CliError, Result};
pub use runtime::Runtime;

/// Library entry point with caller-provided engine and output writer.
/// Does not install signal handlers; process main owns that global operation.
pub use service::dispatch;
