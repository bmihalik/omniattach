// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Conversion requests and routes: what to convert (path, goal, optional format and route) and
//! which formats and goals a route serves.

use crate::Format;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What the caller wants from a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    /// Text and structure.
    Extract,
    /// A Markdown document.
    Markdown,
    /// Tables.
    Tables,
    /// PDF layout conversion.
    PdfLayout,
    /// PDF with equations.
    PdfScientific,
    /// Text recognized in images.
    Ocr,
    /// A transcript of speech.
    Transcribe,
    /// Frames from a video.
    VideoFrames,
    /// Details of a media file.
    MediaProbe,
    /// The file converted to a standard format.
    Normalize,
    /// A goal defined by a custom route.
    Custom(String),
}

/// Parses a goal name as written in JSON (`pdf_layout`); `-` may replace `_`, and
/// `custom:NAME` is a custom goal.
impl std::str::FromStr for Goal {
    /// An unknown name is a configuration error.
    type Err = crate::Error;

    /// The goal named `name`.
    fn from_str(name: &str) -> crate::Result<Self> {
        if let Some(custom) = name.strip_prefix("custom:") {
            if custom.trim().is_empty() {
                return Err(crate::Error::Configuration(
                    "custom goal needs a name".into(),
                ));
            }
            return Ok(Self::Custom(custom.into()));
        }
        serde_json::from_value(serde_json::Value::String(name.replace('-', "_")))
            .ok()
            .filter(|goal| !matches!(goal, Self::Custom(_)))
            .ok_or_else(|| crate::Error::Configuration(format!("unknown goal {name}")))
    }
}

/// Where a route runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionKind {
    /// In this process.
    InProcess,
    /// In an external program.
    External,
}

/// A request to convert one file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionRequest {
    /// Path of the input file.
    pub path: PathBuf,
    /// What the caller wants.
    pub goal: Goal,
    /// Input format, when detection should be skipped.
    pub format: Option<Format>,
    /// Route to use, when automatic selection should be skipped.
    pub route: Option<String>,
    /// Converter-defined options, forwarded unchanged. Not interpreted as executable configuration.
    pub options: serde_json::Value,
}

impl ConversionRequest {
    /// A request to convert `path` for `goal`, with format detection and automatic route
    /// choice.
    pub fn new(path: impl Into<PathBuf>, goal: Goal) -> Self {
        Self {
            path: path.into(),
            goal,
            format: None,
            route: None,
            options: serde_json::json!({}),
        }
    }

    /// Overrides the detected format.
    pub fn with_format(mut self, format: Format) -> Self {
        self.format = Some(format);
        self
    }

    /// Uses this route instead of choosing one.
    pub fn with_route(mut self, route: impl Into<String>) -> Self {
        self.route = Some(route.into());
        self
    }

    /// Sets the route options (a JSON object).
    pub fn with_options(mut self, options: serde_json::Value) -> Self {
        self.options = options;
        self
    }
}

/// A registered way to convert some formats for some goals.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Route {
    /// Unique route id.
    pub id: String,
    /// Input formats it accepts.
    pub formats: Vec<Format>,
    /// Goals it serves.
    pub goals: Vec<Goal>,
    /// Where it runs.
    pub execution: ExecutionKind,
    /// Human-readable description.
    pub description: String,
}

impl Route {
    /// A route serving `formats` for `goals`, run in process or as an external tool.
    pub fn new(
        id: impl Into<String>,
        formats: Vec<Format>,
        goals: Vec<Goal>,
        execution: ExecutionKind,
    ) -> Self {
        Self {
            id: id.into(),
            formats,
            goals,
            execution,
            description: String::new(),
        }
    }

    /// Sets the human description shown by `capabilities`.
    pub fn with_description(mut self, text: impl Into<String>) -> Self {
        self.description = text.into();
        self
    }

    /// True when the route serves this format and goal.
    pub fn accepts(&self, format: Format, goal: &Goal) -> bool {
        self.formats.contains(&format) && self.goals.contains(goal)
    }
}
