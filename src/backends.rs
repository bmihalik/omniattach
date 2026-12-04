// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Adapters for installed command-line tools (feature `backends`): Poppler, Tesseract, LibreOffice,
//! FFmpeg, whisper.cpp, MinerU, Marker, formula workers and custom commands. Each run stages the
//! input in a private workspace, runs literal argv under limits and returns an owned bundle.
//! Registration never starts a tool.

mod backend;

mod custom;

mod documents;

pub mod formula_worker;

mod layout;

mod media;

mod model;

mod parsers;

mod pdf_ocr;

mod process;

mod transcription;

mod workspace;

pub use backend::*;
pub use custom::*;
pub use documents::*;
pub use formula_worker::{
    FORMULA_WORKER_SCHEMA, FormulaImage, FormulaWorkerArtifact, FormulaWorkerConfig,
    FormulaWorkerOutput, run_formula_worker,
};
pub use layout::{LayoutOutputConfig, Marker, MarkerMode, MinerU, MinerUProfile};
pub use media::*;
pub use model::*;
pub use parsers::*;
pub use pdf_ocr::*;
pub use process::*;
pub use transcription::*;
pub use workspace::{ArtifactBundle, JobWorkspace};
// The crate-wide error and limits, imported for the adapter modules.
use crate::{Error, Limits, Result};
