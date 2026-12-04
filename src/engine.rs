// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The facade engine: route registration, route selection, planning, and conversion of a staged
//! copy of the input.

use crate::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

/// The input as a converter sees it: a private copy of the file in the job folder, the folder
/// for its output files, the original file's identity and the detected format. Converters
/// read only `path`; `source.name` is metadata, not a path to open.
#[derive(Debug, Clone)]
pub struct StagedInput {
    /// Path of the staged input copy.
    pub path: PathBuf,
    /// Directory for output files.
    pub output_dir: PathBuf,
    /// Facts about the input file.
    pub source: SourceIdentity,
    /// The input format.
    pub format: Format,
}

/// Turns a staged input into conversion output.
pub trait Converter: Send + Sync {
    /// Converts the staged input for the request and returns the produced data.
    fn convert(
        &self,
        input: &StagedInput,
        request: &ConversionRequest,
        context: &JobContext,
    ) -> Result<ConversionData>;
}

impl<F> Converter for F
where
    F: Fn(&StagedInput, &ConversionRequest, &JobContext) -> Result<ConversionData> + Send + Sync,
{
    /// Calls the closure.
    fn convert(
        &self,
        i: &StagedInput,
        r: &ConversionRequest,
        c: &JobContext,
    ) -> Result<ConversionData> {
        self(i, r, c)
    }
}

/// A registered route and its converter.
struct Entry {
    /// The route.
    route: Route,
    /// The converter that runs it.
    converter: Arc<dyn Converter>,
}

/// Which route would run for a request, and why.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Plan {
    /// The chosen route.
    pub route: Route,
    /// The detected input format.
    pub detection: Detection,
    /// The requested goal.
    pub goal: Goal,
    /// Notes about the choice.
    pub warnings: Vec<String>,
}

/// The conversion engine: the routes are fixed when it is built. Concurrent calls share the
/// converters but each conversion gets its own job folder.
pub struct OmniAttach {
    /// Registered routes, by id.
    entries: BTreeMap<String, Entry>,
}

/// Settings shared by the built-in routes, read when the engine is built.
pub(crate) struct Setup {
    /// Runs the external tools of every built-in route.
    #[cfg(feature = "backends")]
    pub runner: Arc<dyn crate::backends::Runner>,
    /// The equation image worker, if configured.
    #[cfg(feature = "backends")]
    pub formula_worker: Option<crate::backends::FormulaWorkerConfig>,
}

/// A deferred route registration: makes the routes once the settings are final.
type Registration = Box<dyn FnOnce(&Setup) -> Result<Vec<(Route, Arc<dyn Converter>)>> + Send>;

/// Builds an engine. Route methods only record what to add; [`Self::build`] makes the routes
/// with the final settings and reports any error, such as a duplicate route id.
///
/// ```
/// let engine = omniattach::OmniAttach::builder().portable().build().unwrap();
/// assert!(!engine.capabilities().is_empty());
/// ```
pub struct OmniAttachBuilder {
    /// Settings for the built-in routes.
    setup: Setup,
    /// Routes to make, in order.
    registrations: Vec<Registration>,
}

impl Default for OmniAttachBuilder {
    /// An empty builder.
    fn default() -> Self {
        Self::new()
    }
}

impl OmniAttachBuilder {
    /// An empty builder with no routes.
    pub fn new() -> Self {
        Self {
            setup: Setup {
                #[cfg(feature = "backends")]
                runner: Arc::new(crate::backends::ProcessRunner),
                #[cfg(feature = "backends")]
                formula_worker: None,
            },
            registrations: Vec::new(),
        }
    }

    /// Adds a route with its converter. Ids must be unique and formats and goals non-empty;
    /// [`Self::build`] checks this.
    pub fn register(self, route: Route, converter: impl Converter + 'static) -> Self {
        let converter: Arc<dyn Converter> = Arc::new(converter);
        self.add(move |_| Ok(vec![(route, converter)]))
    }

    /// Records a registration that makes its routes from the final settings.
    pub(crate) fn add(
        mut self,
        registration: impl FnOnce(&Setup) -> Result<Vec<(Route, Arc<dyn Converter>)>> + Send + 'static,
    ) -> Self {
        self.registrations.push(Box::new(registration));
        self
    }

    /// Adds the portable text routes: exact plain text and Markdown, no external tools.
    pub fn portable(self) -> Self {
        crate::routes::portable::register(self)
    }

    /// Runs the external tools of all built-in routes through `runner` instead of local
    /// processes (for tests and sandboxes).
    #[cfg(feature = "backends")]
    pub fn runner(mut self, runner: Arc<dyn crate::backends::Runner>) -> Self {
        self.setup.runner = runner;
        self
    }

    /// Configures the equation image worker. The `documents` route then recognizes equation
    /// images when a request sets `pdf_image_equations`, and [`Self::pdf_equations`] can be used.
    #[cfg(feature = "backends")]
    pub fn formula_worker(mut self, config: crate::backends::FormulaWorkerConfig) -> Self {
        self.setup.formula_worker = Some(config);
        self
    }

    /// Makes the recorded routes and checks them: unique ids, non-empty formats and goals,
    /// and a valid worker configuration.
    pub fn build(self) -> Result<OmniAttach> {
        #[cfg(feature = "backends")]
        if let Some(config) = &self.setup.formula_worker {
            config.validate()?;
        }
        let mut entries = BTreeMap::new();
        for registration in self.registrations {
            for (route, converter) in registration(&self.setup)? {
                if route.id.trim().is_empty() || route.formats.is_empty() || route.goals.is_empty()
                {
                    return Err(Error::Configuration(
                        "nonempty route id, formats and goals required".into(),
                    ));
                }
                if entries.contains_key(&route.id) {
                    return Err(Error::Configuration(format!(
                        "duplicate route {}",
                        route.id
                    )));
                }
                entries.insert(route.id.clone(), Entry { route, converter });
            }
        }
        Ok(OmniAttach { entries })
    }
}

impl Default for OmniAttach {
    /// The engine with the portable default routes.
    fn default() -> Self {
        Self::new()
    }
}

impl OmniAttach {
    /// The engine with the portable default routes (plain text and Markdown).
    pub fn new() -> Self {
        OmniAttachBuilder::new()
            .portable()
            .build()
            .expect("unique static routes")
    }

    /// A builder for an engine with custom routes.
    pub fn builder() -> OmniAttachBuilder {
        OmniAttachBuilder::new()
    }

    /// The registered routes. They describe what is registered, not whether the tools or
    /// models behind them work.
    pub fn capabilities(&self) -> Vec<Route> {
        self.entries.values().map(|e| e.route.clone()).collect()
    }

    /// The route for a format and goal: the requested one if it fits, else the only matching
    /// route allowed by the policy. Several matches are ambiguous.
    fn select(
        &self,
        format: Format,
        request: &ConversionRequest,
        context: &Context,
    ) -> Result<&Entry> {
        if let Some(id) = &request.route {
            let entry = self
                .entries
                .get(id)
                .ok_or_else(|| Error::UnknownRoute(id.clone()))?;
            if !entry.route.accepts(format, &request.goal) {
                return Err(Error::RouteMismatch {
                    route: id.clone(),
                    format,
                    goal: request.goal.clone(),
                });
            }
            if entry.route.execution == ExecutionKind::External && !context.policy.allow_external {
                return Err(Error::ExternalDisabled);
            }
            return Ok(entry);
        }
        let eligible: Vec<_> = self
            .entries
            .values()
            .filter(|e| e.route.accepts(format, &request.goal))
            .collect();
        let permitted: Vec<_> = eligible
            .iter()
            .filter(|e| {
                e.route.execution != ExecutionKind::External || context.policy.allow_external
            })
            .copied()
            .collect();
        match permitted.as_slice() {
            [] if !eligible.is_empty() => Err(Error::ExternalDisabled),
            [] => Err(Error::NoRoute {
                format,
                goal: request.goal.clone(),
            }),
            [entry] => Ok(entry),
            _ => Err(Error::AmbiguousRoute(
                permitted.iter().map(|e| e.route.id.clone()).collect(),
            )),
        }
    }

    /// The route that would run for a request, from the file's current first bytes. Nothing is
    /// converted; [`Self::convert`] detects the format again on the staged copy.
    pub fn plan(&self, request: &ConversionRequest, context: &Context) -> Result<Plan> {
        if context.cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let metadata = fs::metadata(&request.path)?;
        if !metadata.is_file() {
            return Err(Error::InvalidInput("not a regular file".into()));
        }
        if metadata.len() > context.policy.limits.input_bytes {
            return Err(Error::Limit("input bytes".into()));
        }
        let detection = detect(&request.path)?;
        self.make_plan(request, context, detection)
    }

    /// The plan for a detected format: selected route, detection result and warnings about a
    /// format override.
    fn make_plan(
        &self,
        request: &ConversionRequest,
        context: &Context,
        detection: Detection,
    ) -> Result<Plan> {
        let format = request.format.unwrap_or(detection.format);
        if format == Format::Unknown {
            return Err(Error::UnknownFormat);
        }
        let entry = self.select(format, request, context)?;
        let mut warnings = detection.warnings.clone();
        if let Some(override_format) = request.format
            && override_format != detection.format
        {
            warnings.push(format!(
                "explicit format override {override_format:?} replaces detected {:?}",
                detection.format
            ));
        }
        Ok(Plan {
            route: entry.route.clone(),
            detection,
            goal: request.goal.clone(),
            warnings,
        })
    }

    /// Copies the input into a job folder, detects its format again, runs the selected route
    /// and returns the bundle with its manifest and artifacts.
    pub fn convert(&self, request: &ConversionRequest, context: &Context) -> Result<Bundle> {
        // Reserve a context before staging, so the cooperative deadline includes copying.
        let initial = JobContext::new(context, request.route.as_deref().unwrap_or("planning"))?;
        initial.check()?;
        let metadata = fs::metadata(&request.path)?;
        if !metadata.is_file() {
            return Err(Error::InvalidInput("not a regular file".into()));
        }
        if metadata.len() > context.policy.limits.input_bytes {
            return Err(Error::Limit("input bytes".into()));
        }
        // A private job folder; it becomes the bundle on success and is deleted on failure.
        let directory = if let Some(parent) = &context.policy.scratch_parent {
            tempfile::Builder::new()
                .prefix("omniattach-facade-")
                .tempdir_in(parent.canonicalize()?)?
        } else {
            tempfile::Builder::new()
                .prefix("omniattach-facade-")
                .tempdir()?
        };
        // The staged copy keeps a safe extension only, so tools that look at it still work.
        let extension = request
            .path
            .extension()
            .and_then(|v| v.to_str())
            .filter(|v| v.len() <= 16 && v.bytes().all(|b| b.is_ascii_alphanumeric()));
        let input_path = directory.path().join(
            extension
                .map(|e| format!("input.{e}"))
                .unwrap_or_else(|| "input".into()),
        );
        initial.report(Stage::Staging, None);
        let result: Result<Manifest> = (|| {
            let source = stage(&request.path, &input_path, &initial)?;
            initial.check()?;
            // Detect again on the staged bytes: the file may have changed since `plan`.
            let detection = detect(&input_path)?;
            let plan = self.make_plan(request, context, detection)?;
            let format = request.format.unwrap_or(plan.detection.format);
            let job = initial.for_route(&plan.route.id);
            let output_dir = directory.path().join("out");
            fs::create_dir(&output_dir)?;
            let input = StagedInput {
                path: input_path,
                output_dir: output_dir.clone(),
                source: source.clone(),
                format,
            };
            let entry = &self.entries[&plan.route.id];
            job.report(Stage::Converting, None);
            let mut data = entry.converter.convert(&input, request, &job)?;
            job.check()?;
            // The converter's declared files must exist inside the output folder and fit the limits.
            let artifacts = crate::bundle::validate_artifacts(&output_dir, &data.artifacts, &job)?;
            for warning in plan.warnings {
                data.warn("DETECTION", warning);
            }
            let manifest = Manifest {
                schema_version: "omniattach/facade/0.1".into(),
                route: plan.route,
                source,
                format,
                goal: request.goal.clone(),
                elapsed_ms: job.elapsed().as_millis().min(u64::MAX as u128) as u64,
                text: data.text,
                payloads: data.payloads,
                artifacts,
                warnings: data.warnings,
            };
            job.check()?;
            job.report(Stage::Completed, None);
            Ok(manifest)
        })();
        match result {
            Ok(manifest) => Ok(Bundle::new(manifest, directory)),
            Err(error) => {
                initial.report(Stage::Failed, Some(error.to_string()));
                Err(error)
            }
        }
    }
}

/// Copies the input into the job folder within the size limit and returns its identity (name,
/// size, SHA-256).
fn stage(source: &Path, destination: &Path, context: &JobContext) -> Result<SourceIdentity> {
    let mut reader = File::open(source)?;
    if !reader.metadata()?.is_file() {
        return Err(Error::InvalidInput("not a regular file".into()));
    }
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)?;
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = [0; 65536];
    loop {
        context.check()?;
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        bytes = bytes.saturating_add(count as u64);
        if bytes > context.policy().limits.input_bytes {
            return Err(Error::Limit("input bytes".into()));
        }
        hash.update(&buffer[..count]);
        writer.write_all(&buffer[..count])?;
    }
    Ok(SourceIdentity {
        name: source.to_string_lossy().into_owned(),
        bytes,
        sha256: format!("{:x}", hash.finalize()),
    })
}
