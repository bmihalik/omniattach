// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Local formula-recognition worker (`omniattach/formula-worker/0.1`).
//!
//! One process call recognizes a batch of equation images. The worker is
//! started as `argv... --request-file PATH`, reads
//! `{"schema_version", "images": [{id, path}]}` and prints
//! `{"results": [{id, status: "ok"|"error", latex?, error?}], ...}`.
//! Every declared artifact (executable, model files) is hash-checked
//! before the call. `tools/lfe-formula-bobine` implements the protocol.
use crate::backends::{CommandSpec, Error, Result, RunOptions, Runner};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Request schema sent to the worker.
pub const FORMULA_WORKER_SCHEMA: &str = "omniattach/formula-worker/0.1";

/// How to start a formula worker, read from a JSON file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormulaWorkerConfig {
    /// Absolute executable followed by its fixed arguments.
    pub argv: Vec<String>,
    /// The only environment the worker gets.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Time limit for one worker run, in milliseconds.
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
    /// Files checked by SHA-256 before every call; must include `argv[0]`.
    pub artifacts: Vec<FormulaWorkerArtifact>,
}

/// A file the worker depends on and its expected SHA-256.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormulaWorkerArtifact {
    /// Absolute path of the file.
    pub path: String,
    /// Expected SHA-256 hash of the file.
    pub sha256: String,
}

/// Default worker timeout in milliseconds (10 minutes).
fn default_timeout() -> u64 {
    600_000
}

/// One image to recognize.
#[derive(Debug, Clone)]
pub struct FormulaImage {
    /// Id used to match the prediction to the image.
    pub id: String,
    /// Path of the image file.
    pub path: PathBuf,
}

/// Worker output: LaTeX or an error message per image ID, plus the raw response.
#[derive(Debug, Clone)]
pub struct FormulaWorkerOutput {
    /// The LaTeX or the error message for each image id.
    pub predictions: BTreeMap<String, std::result::Result<String, String>>,
    /// The worker's full JSON answer.
    pub response: Value,
}

impl FormulaWorkerConfig {
    /// Reads and validates a worker configuration from a JSON file of at most 1 MiB.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let mut data = Vec::new();
        fs::File::open(path)?
            .take(1_048_577)
            .read_to_end(&mut data)?;
        if data.len() > 1_048_576 {
            return Err(Error::Limit("equation worker config bytes".into()));
        }
        let config: Self = serde_json::from_slice(&data)?;
        config.validate()?;
        Ok(config)
    }

    /// Checks that the command is an absolute program path with sane arguments, and that the
    /// timeout and limits are within range.
    pub fn validate(&self) -> Result<()> {
        if self.argv.is_empty()
            || self.argv.len() > 128
            || !Path::new(&self.argv[0]).is_absolute()
            || self.argv.iter().any(|s| s.contains('\0'))
            || self.timeout_ms == 0
            || self.artifacts.is_empty()
            || self.artifacts.len() > 64
        {
            return Err(Error::Configuration("equation worker requires absolute executable, bounded argv, positive timeout and declared artifacts".into()));
        }
        if !self.artifacts.iter().any(|a| a.path == self.argv[0])
            || self.artifacts.iter().any(|a| {
                !Path::new(&a.path).is_absolute()
                    || a.sha256.len() != 64
                    || !a.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            })
            || self
                .env
                .iter()
                .any(|(k, v)| k.is_empty() || k.contains(['=', '\0']) || v.contains('\0'))
        {
            return Err(Error::Configuration(
                "invalid equation worker artifact/environment".into(),
            ));
        }
        Ok(())
    }
}

/// SHA-256 of a regular file; `check` runs between chunks (cancellation).
pub fn hash_file(path: &Path, check: &mut dyn FnMut() -> Result<()>) -> Result<String> {
    let mut file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(Error::Configuration(
            "worker inputs must be regular files".into(),
        ));
    }
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        check()?;
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Verify the artifacts, write the request into `work_dir` and run the
/// worker once for all `images`. `run.timeout` is capped by the config.
pub fn run_formula_worker(
    config: &FormulaWorkerConfig,
    runner: &dyn Runner,
    work_dir: &Path,
    images: &[FormulaImage],
    mut run: RunOptions,
    check: &mut dyn FnMut() -> Result<()>,
) -> Result<FormulaWorkerOutput> {
    config.validate()?;
    // The worker program, runtime and model files must still have their pinned hashes.
    for artifact in &config.artifacts {
        if hash_file(Path::new(&artifact.path), check)? != artifact.sha256.to_ascii_lowercase() {
            return Err(Error::Configuration(format!(
                "equation artifact hash mismatch: {}",
                artifact.path
            )));
        }
    }
    let ids: BTreeSet<&str> = images.iter().map(|i| i.id.as_str()).collect();
    if ids.len() != images.len() {
        return Err(Error::InvalidInput("duplicate formula image IDs".into()));
    }
    // The request lists every image; the worker answers with one result per id on stdout.
    let request_path = work_dir.join("equation-request.json");
    let rows: Vec<Value> = images
        .iter()
        .map(|i| json!({"id": i.id, "path": i.path}))
        .collect();
    let bytes =
        serde_json::to_vec(&json!({"schema_version": FORMULA_WORKER_SCHEMA, "images": rows}))?;
    if bytes.len() > 1_048_576 {
        return Err(Error::Limit("equation request bytes".into()));
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&request_path)?
        .write_all(&bytes)?;
    let mut command = CommandSpec::new(&config.argv[0], work_dir)
        .args(config.argv[1..].iter().cloned())
        .arg("--request-file")
        .arg(request_path.as_os_str());
    command
        .env
        .extend(config.env.iter().map(|(k, v)| (k.into(), v.into())));
    run.timeout = run.timeout.min(Duration::from_millis(config.timeout_ms));
    run.max_stdout_bytes = 8 * 1024 * 1024;
    run.max_stderr_bytes = 65536;
    let output = runner.run(&command, &run)?;
    check()?;
    if output.stdout.len() > run.max_stdout_bytes || output.stderr.len() > run.max_stderr_bytes {
        return Err(Error::Limit("equation worker output bytes".into()));
    }
    let response: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| Error::InvalidOutput(format!("equation worker JSON: {e}")))?;
    let results = response["results"]
        .as_array()
        .ok_or_else(|| Error::InvalidOutput("missing equation results".into()))?;
    // Every requested id must get exactly one result: LaTeX or an error message.
    let mut predictions = BTreeMap::new();
    for result in results {
        let id = result["id"]
            .as_str()
            .ok_or_else(|| Error::InvalidOutput("missing result ID".into()))?;
        let prediction = match (result["status"].as_str(), result["latex"].as_str()) {
            (Some("ok"), Some(latex)) => Ok(latex.to_owned()),
            (Some("error"), _) => Err(result["error"]
                .as_str()
                .unwrap_or("equation recognition failed")
                .chars()
                .take(512)
                .collect()),
            _ => {
                return Err(Error::InvalidOutput("invalid equation result".into()));
            }
        };
        if !ids.contains(id) || predictions.insert(id.to_owned(), prediction).is_some() {
            return Err(Error::InvalidOutput(
                "unknown/duplicate equation result ID".into(),
            ));
        }
    }
    if predictions.len() != ids.len() {
        return Err(Error::InvalidOutput("missing equation result IDs".into()));
    }
    Ok(FormulaWorkerOutput {
        predictions,
        response,
    })
}
