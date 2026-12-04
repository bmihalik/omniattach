// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Machine-friendly command-line boundary for the omniattach workspace.
//!
//! Converts through the `omniattach` library. Without default features only the portable
//! text/Markdown route and the inspection commands are available.
//!
//! ```
//! use clap::Parser;
//! use omniattach_cli::args::{Cli,Command};
//! let cli=Cli::try_parse_from(["omniattach","probe","input.pdf"]).unwrap();
//! assert!(matches!(cli.command,Command::Probe(_)));
//! ```
pub mod args;

pub mod error;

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
