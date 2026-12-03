// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! XML inspect-then-convert contract (two-stage mapping).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const XML_SPEC_SCHEMA: &str = "omniattach.xml_spec.v1";

/// The result of probing an XML file for a table mapping.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XmlProbeReport {
    /// Version of this report format.
    pub schema_version: String,
    /// True when the proposed mapping needs no human choice.
    pub unambiguous: bool,
    /// The places where the structure allows more than one mapping.
    pub ambiguities: Vec<XmlAmbiguity>,
    /// The best mapping found; review it when the probe is ambiguous.
    pub proposed_spec: XmlTableSpec,
}

/// One place in an XML file where the table mapping is unclear.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XmlAmbiguity {
    /// Path of the element with the unclear structure.
    pub element_path: String,
    /// Why the mapping is unclear.
    pub reason: String,
    /// Child elements that repeat under this element.
    pub repeated_children: Vec<String>,
}

/// How to turn an XML file into a table: which elements are records and which values are
/// columns.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XmlTableSpec {
    /// Name of the resulting table.
    pub table_name: String,
    /// Namespace prefixes used in the selectors, mapped to their URIs.
    pub namespaces: BTreeMap<String, String>,
    /// Path of the elements that become table rows.
    pub record_path: String,
    /// Column that identifies a record, used to link child tables.
    pub primary_key: Option<String>,
    /// Text written for a missing value.
    pub null_repr: String,
    /// The columns of each row.
    pub columns: Vec<XmlColumnSpec>,
    /// Tables built from repeated elements inside each record.
    pub child_tables: Vec<XmlChildTableSpec>,
}

impl XmlTableSpec {
    /// Parses a mapping from its JSON form.
    pub fn from_json(text: &str) -> serde_json::Result<Self> {
        serde_json::from_str(text)
    }

    /// The mapping as indented JSON.
    pub fn to_json_pretty(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }
}

/// One table column read from an XML record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XmlColumnSpec {
    /// Column name.
    pub name: String,
    /// Path of the value, relative to the record element.
    pub selector: String,
    /// Declared type of the column values.
    pub data_type: String,
    /// What to do when the selector matches more than one value.
    pub on_repeat: RepeatPolicy,
}

/// What to do when a column selector matches several values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum RepeatPolicy {
    /// Keep the first value.
    #[default]
    First,
    /// Stop with an error.
    Error,
    /// Join the values with a delimiter.
    Join {
        /// Text placed between the joined values.
        delimiter: String,
    },
    /// Store all values as a JSON array.
    JsonArray,
}

/// A table built from repeated elements inside each record, linked to its parent row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct XmlChildTableSpec {
    /// Name of the child table.
    pub table_name: String,
    /// Path of the child rows, relative to the parent record.
    pub relative_record_path: String,
    /// Column that holds the parent's primary key.
    pub parent_key_column: String,
    /// The columns of each child row.
    pub columns: Vec<XmlColumnSpec>,
}
