// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Size and work limits shared by the conversion policy, the document parsers and the external
//! tool adapters.

use crate::{Error, Result};

/// Size and work bounds for one conversion. Every field has a default; JSON input
/// (`{"pdf_form_invocations": 50000}`) may set any subset. These bound declared sizes and parser
/// work, not process memory or live disk use.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Largest accepted input file.
    pub input_bytes: u64,
    /// Largest total size of output files (artifacts). Checked after a tool ran, not a live
    /// disk quota.
    pub artifact_bytes: u64,
    /// Most output files (artifacts).
    pub artifact_count: usize,
    /// Decompressed/archive bytes, PDF image bytes, table text bytes.
    pub archive_bytes: u64,
    /// Archive members, exported assets (images), EPUB spine items.
    pub archive_entries: usize,
    /// XML nodes; also PDF content operations per page.
    pub xml_nodes: u32,
    /// Most document blocks.
    pub blocks: usize,
    /// Most table cells.
    pub cells: usize,
    /// Form XObject calls per PDF (plots are often thousands of Forms).
    pub pdf_form_invocations: usize,
    /// Path segments and rules per PDF page (tables, equation rules).
    pub pdf_path_segments: usize,
}

impl Default for Limits {
    /// 512 MiB input and output, 256 MiB unpacked, 10,000 files and archive entries, and work
    /// bounds sized for ordinary documents.
    fn default() -> Self {
        Self {
            input_bytes: 512 * 1024 * 1024,
            artifact_bytes: 512 * 1024 * 1024,
            artifact_count: 10_000,
            archive_bytes: 256 * 1024 * 1024,
            archive_entries: 10_000,
            xml_nodes: 1_000_000,
            blocks: 100_000,
            cells: 1_000_000,
            pdf_form_invocations: 10_000,
            pdf_path_segments: 10_000,
        }
    }
}

impl Limits {
    /// These limits with the fields of a `limits` request option replaced. The option is a JSON
    /// object of positive integers; the input and output sizes belong to the job policy and are
    /// rejected here.
    pub fn with_overrides(&self, value: &serde_json::Value) -> Result<Limits> {
        let map = value
            .as_object()
            .ok_or_else(|| Error::Configuration("limits option must be an object".into()))?;
        if let Some(key) = ["input_bytes", "artifact_bytes", "artifact_count"]
            .into_iter()
            .find(|k| map.contains_key(*k))
        {
            return Err(Error::Configuration(format!(
                "limits.{key} is set by the job policy, not the limits option"
            )));
        }
        if map.values().any(|v| v.as_u64().is_none_or(|n| n == 0)) {
            return Err(Error::Configuration(
                "limits values must be positive integers".into(),
            ));
        }
        let mut merged = serde_json::to_value(self)?;
        let fields = merged
            .as_object_mut()
            .expect("Limits serializes to an object");
        for (key, value) in map {
            fields.insert(key.clone(), value.clone());
        }
        serde_json::from_value(merged)
            .map_err(|e| Error::Configuration(format!("limits option: {e}")))
    }
}
