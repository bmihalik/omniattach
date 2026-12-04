// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Command dispatch of the CLI: the engine interface, request building from arguments and the
//! commands that need no engine.

use crate::{CliError, Result, Runtime, args::*};
use omniattach::{Format, Goal};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[path = "tables.rs"]
mod tables;

/// What the CLI needs from a conversion engine: [`crate::facade::FacadeEngine`] in the
/// program, test doubles in the tests.
pub trait Engine {
    /// The routes and build facts.
    fn capabilities(&self) -> Result<Value>;

    /// The plan for a request.
    fn plan(&self, request: &EngineRequest) -> Result<Value>;

    /// Runs a conversion into `output`.
    fn convert(
        &self,
        request: &EngineRequest,
        output: &Path,
        progress: ProgressMode,
    ) -> Result<ConversionOutcome>;
}

/// A conversion request as the CLI passes it to the engine.
#[derive(Debug, Clone)]
pub struct EngineRequest {
    /// The input file.
    pub input: PathBuf,
    /// What to produce.
    pub goal: Goal,
    /// Input format, if given (otherwise detected).
    pub format: Option<Format>,
    /// Route id, if given.
    pub route: Option<String>,
    /// Route options.
    pub options: Value,
    /// Allow external programs.
    pub allow_external: bool,
    /// Largest accepted input file (`Limits::input_bytes`).
    pub input_bytes: u64,
    /// Largest total size of output files (`Limits::artifact_bytes`).
    pub artifact_bytes: u64,
    /// Most output files (`Limits::artifact_count`).
    pub artifact_count: usize,
    /// Time limit in milliseconds, if any.
    pub timeout_ms: Option<u64>,
    /// Directory for temporary files, if given.
    pub scratch_parent: Option<PathBuf>,
}

/// The result of a conversion as the CLI prints it.
#[derive(Debug)]
pub struct ConversionOutcome {
    /// The manifest as JSON.
    pub manifest: Value,
    /// The extracted text.
    pub text: String,
}

/// Settings for building the CLI engine.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Register the external backend routes.
    pub external_backends: bool,
    /// Whisper model for transcription, if any.
    pub whisper_model: Option<PathBuf>,
    /// Spoken language for transcription.
    pub language: String,
}

impl EngineConfig {
    /// Engine settings from the global flags; checks that flags needing `--external-backends`
    /// have it.
    pub fn from_cli(cli: &Cli) -> Result<Self> {
        let whisper = cli.whisper_model.is_some() || cli.whisper_hub.is_some();
        if whisper && !cli.external_backends {
            return Err(CliError::usage(
                "--whisper-model and --whisper-hub require --external-backends",
            ));
        }
        if cli.language != "auto" && !whisper {
            return Err(CliError::usage(
                "--language requires --whisper-model or --whisper-hub",
            ));
        }
        let whisper_model = match &cli.whisper_hub {
            Some(name) => Some(hub_whisper_model(name, cli.hub_cache.as_deref())?),
            None => cli.whisper_model.clone(),
        };
        Ok(Self {
            external_backends: cli.external_backends,
            whisper_model,
            language: cli.language.clone(),
        })
    }
}

/// The ggml file of the pinned whisper.cpp model `name` in the Hugging Face cache (`cache`, or
/// `HF_HUB_CACHE` / the standard cache). Offline only: a missing model is an error that says how
/// to provision it.
#[cfg(feature = "models")]
fn hub_whisper_model(name: &str, cache: Option<&std::path::Path>) -> Result<PathBuf> {
    use omniattach::model_store::*;
    let spec = whisper_cpp_spec(name).map_err(|e| CliError::usage(e.to_string()))?;
    let store = match cache {
        Some(dir) => ModelStore::new(dir),
        None => ModelStore::from_env(),
    }
    .map_err(|e| CliError::usage(e.to_string()))?;
    // `inspect` verifies the cached file against the pinned hash (large models take seconds).
    match store
        .inspect(&spec, &ProvisionOptions::default())
        .map_err(|e| CliError::new("MODEL_UNAVAILABLE", e.to_string(), 8))?
    {
        ModelStatus::Ready { model } => model
            .whisper_cpp_model()
            .map_err(|e| CliError::new("MODEL_UNAVAILABLE", e.to_string(), 8)),
        ModelStatus::Missing => Err(CliError::new(
            "MODEL_UNAVAILABLE",
            format!(
                "whisper.cpp model {name} is not in the Hugging Face cache {}; download it first, for example with `cargo run -p omniattach --features models --example provision-model -- {} --whisper {name} --download --allow-network`",
                store.root().display(),
                store.root().display()
            ),
            8,
        )),
        ModelStatus::Invalid { reason } => Err(CliError::new(
            "MODEL_UNAVAILABLE",
            format!("cached whisper.cpp model {name} is invalid: {reason}"),
            8,
        )),
    }
}

/// Without the models feature `--whisper-hub` cannot read the cache.
#[cfg(not(feature = "models"))]
fn hub_whisper_model(_: &str, _: Option<&std::path::Path>) -> Result<PathBuf> {
    Err(CliError::new(
        "UNSUPPORTED",
        "--whisper-hub needs a CLI built with the models feature (--features full)",
        4,
    ))
}

/// The route options from `--options-json` or `--options-file` (at most 1 MiB, a JSON object).
fn options(args: &RequestArgs) -> Result<Value> {
    /// Largest accepted options JSON (1 MiB).
    const LIMIT: u64 = 1048576;
    let raw = if let Some(path) = &args.options_file {
        if !std::fs::metadata(path)?.is_file() {
            return Err(CliError::usage("options-file is not a regular file"));
        }
        let file = std::fs::File::open(path)?;
        let mut data = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut data)?;
        if data.len() as u64 > LIMIT {
            return Err(CliError::limit("options JSON is over 1 MiB"));
        }
        data
    } else if let Some(json) = &args.options_json {
        if json.len() as u64 > LIMIT {
            return Err(CliError::limit("options JSON is over 1 MiB"));
        }
        json.as_bytes().to_vec()
    } else {
        return Ok(json!({}));
    };
    let value: Value = serde_json::from_slice(&raw)?;
    if !value.is_object() {
        return Err(CliError::usage("options JSON must be an object"));
    }
    Ok(value)
}

/// `--no-pdf-tables`, `--no-pdf-equations`, `--no-pdf-inline-math` and the
/// `--join-*` flags as the `pdf_tables`, `pdf_equations`, `pdf_inline_math`
/// and `pdf_table_join` route options.
fn pdf_element_options(args: &RequestArgs, options: &mut serde_json::Value) -> Result<()> {
    use crate::args::{JoinBetweenArg, SplitRowsArg};
    let j = &args.join;
    // The table join settings: the `--join-config` file (or an empty object), then each
    // `--join-*` flag on top.
    let mut join = match &j.join_config {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .map_err(|e| CliError::usage(format!("cannot read --join-config: {e}")))?;
            let value: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| CliError::usage(format!("invalid --join-config: {e}")))?;
            if !value.is_object() {
                return Err(CliError::usage("--join-config must hold a JSON object"));
            }
            value
        }
        None => json!({}),
    };
    let set = |join: &mut serde_json::Value, key: &str, value: serde_json::Value| {
        join[key] = value;
    };
    if j.no_join {
        set(&mut join, "enabled", json!(false));
    }
    if let Some(v) = j.join_column_tolerance {
        set(&mut join, "column_tolerance", json!(v));
    }
    if let Some(v) = j.join_between {
        let name = match v {
            JoinBetweenArg::Furniture => "furniture",
            JoinBetweenArg::Any => "any",
        };
        set(&mut join, "between", json!(name));
    }
    if let Some(v) = j.join_furniture_lines {
        set(&mut join, "furniture_lines", json!(v));
    }
    if let Some(v) = j.join_furniture_gap {
        set(&mut join, "furniture_gap", json!(v));
    }
    if !j.join_markers.is_empty() {
        set(&mut join, "markers", json!(j.join_markers));
    }
    if let Some(v) = j.split_rows {
        let name = match v {
            SplitRowsArg::Auto => "auto",
            SplitRowsArg::Always => "always",
            SplitRowsArg::Never => "never",
        };
        set(&mut join, "split_rows", json!(name));
    }
    // The route options these flags set.
    let mut entries: Vec<(&str, serde_json::Value)> = Vec::new();
    if args.no_pdf_tables {
        entries.push(("pdf_tables", json!(false)));
    }
    if args.no_pdf_equations {
        entries.push(("pdf_equations", json!(false)));
    }
    if args.no_pdf_inline_math {
        entries.push(("pdf_inline_math", json!(false)));
    }
    if args.pdf_image_equations {
        entries.push(("pdf_image_equations", json!(true)));
    }
    if join.as_object().is_some_and(|m| !m.is_empty()) {
        entries.push(("pdf_table_join", join));
    }
    if let Some(path) = &args.xml_mapping {
        let text = std::fs::read_to_string(path)
            .map_err(|e| CliError::usage(format!("cannot read --xml-mapping: {e}")))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| CliError::usage(format!("invalid --xml-mapping: {e}")))?;
        if !value.is_object() {
            return Err(CliError::usage("--xml-mapping must hold a JSON object"));
        }
        entries.push(("xml_table", value));
    }
    if entries.is_empty() {
        return Ok(());
    }
    // A flag and the same key in the options JSON conflict instead of one silently winning.
    let map = options
        .as_object_mut()
        .ok_or_else(|| CliError::usage("options JSON must be an object"))?;
    for (key, value) in entries {
        if map.insert(key.into(), value).is_some() {
            return Err(CliError::usage(format!(
                "{key} flags conflict with {key} in options JSON"
            )));
        }
    }
    Ok(())
}

/// An engine request from the request arguments: options, flags turned into options, limits and
/// policy values.
pub fn make_request(args: &RequestArgs) -> Result<EngineRequest> {
    let goal = parse_goal(&args.goal)?;
    let format = args.format.as_deref().map(parse_format).transpose()?;
    if args.route.as_ref().is_some_and(|s| s.trim().is_empty()) {
        return Err(CliError::usage("route must not be empty"));
    }
    let mut request_options = options(args)?;
    if let Some(n) = args.dehyphenate_max_tokens {
        if n > 64 {
            return Err(CliError::usage("dehyphenate-max-tokens must be in 0..=64"));
        }
        let map = request_options
            .as_object_mut()
            .ok_or_else(|| CliError::usage("options JSON must be an object"))?;
        if map.contains_key("dehyphenate_max_tokens") {
            return Err(CliError::usage(
                "--dehyphenate-max-tokens conflicts with dehyphenate_max_tokens in options JSON",
            ));
        }
        map.insert("dehyphenate_max_tokens".into(), json!(n));
    }
    pdf_element_options(args, &mut request_options)?;
    let limits = args.limits.entries();
    if !limits.is_empty() {
        let map = request_options
            .as_object_mut()
            .ok_or_else(|| CliError::usage("options JSON must be an object"))?;
        let entry = map.entry("limits").or_insert_with(|| json!({}));
        let target = entry
            .as_object_mut()
            .ok_or_else(|| CliError::usage("limits in options JSON must be an object"))?;
        for (name, value) in limits {
            if target.insert(name.into(), json!(value)).is_some() {
                return Err(CliError::usage(format!(
                    "--max-* flag conflicts with limits.{name} in options JSON"
                )));
            }
        }
    }
    Ok(EngineRequest {
        input: args.input.clone(),
        goal,
        format,
        route: args.route.clone(),
        options: request_options,
        allow_external: args.allow_external,
        input_bytes: args.max_input_bytes,
        artifact_bytes: args.max_export_bytes,
        artifact_count: args.max_export_files,
        timeout_ms: args.timeout_ms,
        scratch_parent: args.scratch_parent.clone(),
    })
}

/// A goal name (`extract`, `pdf-layout`, `custom:NAME`, ...).
pub fn parse_goal(goal: &str) -> Result<Goal> {
    goal.parse().map_err(|_| {
        CliError::usage(format!(
            "unknown goal {goal:?}; use extract, markdown, tables, pdf-layout, pdf-scientific, ocr, transcribe, video-frames, media-probe, normalize, custom:NAME"
        ))
    })
}

/// A format name (`pdf`, `json-lines`, ...).
pub fn parse_format(format: &str) -> Result<Format> {
    format
        .parse()
        .map_err(|_| CliError::usage(format!("unknown format {format:?}")))
}

/// Checks that the output directory is new, its parent exists and it would not replace the
/// input.
fn ensure_destination(path: &Path, input: &Path) -> Result<()> {
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(CliError::usage(
            "output directory already exists; choose a new destination",
        ));
    }
    if path.file_name().is_none() {
        return Err(CliError::usage("output must name a new directory"));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    if !parent.is_dir() {
        return Err(CliError::usage("output parent is not a directory"));
    }
    if let Ok(input) = input.canonicalize()
        && parent.join(path.file_name().unwrap()) == input
    {
        return Err(CliError::usage("output cannot replace input"));
    }
    Ok(())
}

/// Writes JSON to `out`, indented when `pretty` is set.
pub fn write_json(out: &mut dyn Write, value: &Value, pretty: bool) -> Result<()> {
    if pretty {
        serde_json::to_writer_pretty(&mut *out, value)?;
    } else {
        serde_json::to_writer(&mut *out, value)?;
    }
    out.write_all(b"\n")?;
    Ok(())
}

/// Runs one command and writes its result to `stdout`.
pub fn dispatch(
    cli: &Cli,
    engine: &dyn Engine,
    runtime: &Runtime,
    stdout: &mut dyn Write,
) -> Result<()> {
    runtime.check()?;
    let _ = EngineConfig::from_cli(cli)?;
    match &cli.command {
        Command::Capabilities => write_json(
            stdout,
            &json!({"schema":"omniattach-cli/capabilities/0.1","build":crate::error::BuildSupport::default(),"commands":["capabilities","probe","xml-probe","pdf-tables","pdf-table","pdf-tables-all","pdf-equations","plan","convert"],"registered":engine.capabilities()?,"health_checked":false,"pdf_tables_enabled":cfg!(feature="documents")}),
            cli.pretty,
        ),
        Command::PdfTables(args) => tables::list(args, cli.pretty, runtime, stdout),
        Command::PdfTable(args) => tables::convert(args, cli.pretty, runtime, stdout),
        Command::PdfEquations(args) => tables::equations(args, cli.pretty, runtime, stdout),
        Command::PdfTablesAll(args) => tables::all(args, cli.pretty, runtime, stdout),
        Command::Probe(args) => write_json(
            stdout,
            &crate::probe::probe(&args.input, args.max_input_bytes, runtime)?,
            cli.pretty,
        ),
        Command::XmlProbe(args) => write_json(
            stdout,
            &serde_json::to_value(crate::xml::xml_probe(args, runtime)?)?,
            cli.pretty,
        ),
        Command::Plan(args) => {
            let request = make_request(&args.request)?;
            runtime.check()?;
            write_json(
                stdout,
                &json!({"schema":"omniattach-cli/plan/0.1","plan":engine.plan(&request)?}),
                cli.pretty,
            )
        }
        Command::Convert(args) => {
            let request = make_request(&args.request)?;
            ensure_destination(&args.output, &request.input)?;
            runtime.check()?;
            let result = engine.convert(&request, &args.output, args.progress)?;
            // A late signal does not invalidate a completed durable export.
            match args.stdout {
                StdoutMode::None => Ok(()),
                StdoutMode::Text => {
                    stdout.write_all(result.text.as_bytes())?;
                    Ok(())
                }
                StdoutMode::Manifest => write_json(
                    stdout,
                    &json!({"schema":"omniattach-cli/result/0.1","output_dir":args.output.canonicalize()?,"manifest_file":args.output.canonicalize()?.join("manifest.json"),"manifest":result.manifest}),
                    cli.pretty,
                ),
            }
        }
    }
}

/// The engine of the inspection commands (`probe`, `xml-probe`, `pdf-*`), which convert
/// nothing; building it registers no routes and probes no tools.
pub struct InspectionOnlyEngine;

impl Engine for InspectionOnlyEngine {
    /// Fails: inspection commands have no routes.
    fn capabilities(&self) -> Result<Value> {
        Err(CliError::unsupported(
            "inspection commands have no conversion routes",
        ))
    }

    /// Inspection commands do not plan.
    fn plan(&self, _: &EngineRequest) -> Result<Value> {
        Err(CliError::unsupported("inspection commands do not plan"))
    }

    /// Inspection commands do not convert.
    fn convert(&self, _: &EngineRequest, _: &Path, _: ProgressMode) -> Result<ConversionOutcome> {
        Err(CliError::unsupported("inspection commands do not convert"))
    }
}
