// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Model downloads from the Hugging Face Hub (feature `models`). A model is a repository,
//! a revision and an explicit file list; files are stored in the standard Hub cache,
//! pinned by SHA-256 and can be verified offline. Inference stays local; the TexTeller 3
//! preset produces a formula worker configuration.

mod progress;

use crate::backends::{FormulaWorkerArtifact, FormulaWorkerConfig};
use crate::{CancellationToken, Error, Result};
use hf_hub::{Cache, Repo, RepoType, api::tokio::ApiBuilder};
pub use progress::{ModelProgressEvent, ModelProgressObserver, ModelProvisionStage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::BTreeSet,
    fs,
    future::Future,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// One file of a Hub model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubFile {
    /// Path inside the repository.
    pub path: String,
    /// Expected SHA-256 hash, if known.
    #[serde(default)]
    pub sha256: Option<String>,
}

/// A model on the Hugging Face Hub: repository, revision and files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HubModelSpec {
    /// Repository id.
    pub repo_id: String,
    /// Branch, tag or commit.
    pub revision: String,
    /// The files to download.
    pub files: Vec<HubFile>,
}

/// Settings for downloading a model.
#[derive(Clone)]
pub struct ProvisionOptions {
    /// Allow downloads; otherwise only the cache is used.
    pub allow_network: bool,
    /// Download again even if the model is cached.
    pub refresh: bool,
    /// Hub access token, if needed.
    pub token: Option<String>,
    /// Time limit for the download.
    pub timeout: Duration,
    /// Largest accepted file.
    pub max_file_bytes: u64,
    /// Largest accepted total size.
    pub max_total_bytes: u64,
    /// Stops the download when set.
    pub cancellation: CancellationToken,
}

impl std::fmt::Debug for ProvisionOptions {
    /// Debug output that hides the access token.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProvisionOptions")
            .field("allow_network", &self.allow_network)
            .field("refresh", &self.refresh)
            .field("token", &self.token.as_ref().map(|_| "REDACTED"))
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl Default for ProvisionOptions {
    /// Offline (no network), no refresh, no token, with default size and time limits.
    fn default() -> Self {
        Self {
            allow_network: false,
            refresh: false,
            token: None,
            timeout: Duration::from_secs(1800),
            max_file_bytes: 8 * 1024 * 1024 * 1024,
            max_total_bytes: 32 * 1024 * 1024 * 1024,
            cancellation: CancellationToken::default(),
        }
    }
}

/// A model file in the local store.
#[derive(Debug, Clone, Serialize)]
pub struct InstalledFile {
    /// Path inside the repository.
    pub path: String,
    /// SHA-256 hash of the file.
    pub sha256: String,
    /// File size in bytes.
    pub bytes: u64,
}

/// A model installed in the local store.
#[derive(Debug, Clone, Serialize)]
pub struct InstalledModel {
    /// The model that was requested.
    spec: HubModelSpec,
    /// The exact commit installed.
    resolved_revision: String,
    /// Directory holding the files.
    directory: PathBuf,
    /// The installed files.
    files: Vec<InstalledFile>,
}

impl InstalledModel {
    /// The model specification that was installed.
    pub fn spec(&self) -> &HubModelSpec {
        &self.spec
    }

    /// The resolved commit hash.
    pub fn revision(&self) -> &str {
        &self.resolved_revision
    }

    /// The snapshot directory with the model files.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The installed files with their sizes and hashes.
    pub fn files(&self) -> &[InstalledFile] {
        &self.files
    }

    /// The local path of one installed file; it must be part of the selection.
    pub fn file(&self, name: &str) -> Result<PathBuf> {
        if !self.files.iter().any(|f| f.path == name) {
            return Err(Error::Configuration(
                "file not in installed Hub selection".into(),
            ));
        }
        Ok(self.directory.join(name))
    }

    /// The ggml model file of this installed whisper.cpp model (see [`whisper_cpp_spec`]),
    /// for `OmniAttachBuilder::whisper_cpp` or `backends::WhisperCpp::new`. The selection
    /// must be one `ggml-*.bin` file whose size still matches the verified one.
    pub fn whisper_cpp_model(&self) -> Result<PathBuf> {
        let [file] = self.files.as_slice() else {
            return Err(Error::Configuration(
                "a whisper.cpp model is one ggml-*.bin file".into(),
            ));
        };
        let name = Path::new(&file.path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if !(name.starts_with("ggml-") && name.ends_with(".bin")) {
            return Err(Error::Configuration(
                "a whisper.cpp model is one ggml-*.bin file".into(),
            ));
        }
        let path = self.file(&file.path)?;
        // A cheap check; the full hash was verified when the model was provisioned.
        if fs::metadata(&path)?.len() != file.bytes {
            return Err(Error::InvalidOutput("cached Hub artifact changed".into()));
        }
        Ok(path)
    }

    /// The formula worker configuration for this installed TexTeller 3 ONNX model: `worker`
    /// runs with the encoder, decoder and tokenizer files and `max_tokens` (1..=512), with
    /// `ORT_DYLIB_PATH=runtime`; the worker, runtime and model files are pinned by SHA-256.
    pub fn formula_worker_config(
        &self,
        worker: &Path,
        runtime: &Path,
        max_tokens: usize,
    ) -> Result<FormulaWorkerConfig> {
        if !(1..=512).contains(&max_tokens) {
            return Err(Error::Configuration("max_tokens must be 1..=512".into()));
        }
        let opts = ProvisionOptions::default();
        let start = Instant::now();
        let worker = worker.canonicalize()?;
        let runtime = runtime.canonicalize()?;
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut artifacts = Vec::new();
        for path in [&worker, &runtime] {
            let (sha256, _) = hash_file(path, u64::MAX, &opts, start)?;
            artifacts.push(FormulaWorkerArtifact {
                path: text(path),
                sha256,
            });
        }
        for file in &self.files {
            let path = self.file(&file.path)?;
            let (sha256, _) = hash_file(&path, opts.max_file_bytes, &opts, start)?;
            if sha256 != file.sha256 {
                return Err(Error::InvalidOutput("cached Hub artifact changed".into()));
            }
            artifacts.push(FormulaWorkerArtifact {
                path: text(&path),
                sha256,
            });
        }
        let config = FormulaWorkerConfig {
            argv: vec![
                text(&worker),
                text(&self.file("encoder_model.onnx")?),
                text(&self.file("decoder_model_merged.onnx")?),
                text(&self.file("tokenizer.json")?),
                max_tokens.to_string(),
            ],
            env: [("ORT_DYLIB_PATH".to_string(), text(&runtime))].into(),
            timeout_ms: 600_000,
            artifacts,
        };
        config.validate()?;
        Ok(config)
    }
}

/// Whether a model is in the local store.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ModelStatus {
    /// Not installed.
    Missing,
    /// Installed and valid.
    Ready { model: InstalledModel },
    /// Installed but broken, with the reason.
    Invalid { reason: String },
}

/// The local directory where models are stored.
#[derive(Debug, Clone)]
pub struct ModelStore {
    /// Root directory of the store.
    root: PathBuf,
}

/// True for one safe path component: not empty, not `.` or `..`, at most 255 bytes and without
/// separators or control characters.
fn component(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 255
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// True for a safe relative path of at most 2048 bytes.
fn relative(s: &str) -> bool {
    !s.is_empty() && s.len() <= 2048 && s.split('/').all(component)
}

/// True for a 40-digit hexadecimal commit hash.
fn commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Checks a model specification: repository id, revision, file list and size limits.
fn validate(s: &HubModelSpec) -> Result<()> {
    if s.repo_id.split('/').count() > 2
        || !relative(&s.repo_id)
        || !relative(&s.revision)
        || s.files.is_empty()
        || s.files.len() > 128
    {
        return Err(Error::Configuration(
            "Hub repo ID, revision and 1..=128 relative file paths required".into(),
        ));
    }
    let mut names = BTreeSet::new();
    for f in &s.files {
        if !relative(&f.path)
            || !names.insert(f.path.to_ascii_lowercase())
            || f.sha256
                .as_ref()
                .is_some_and(|h| h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err(Error::Configuration(
                "invalid/duplicate Hub path or SHA-256".into(),
            ));
        }
    }
    Ok(())
}

/// Fails when provisioning was cancelled or ran out of time.
fn check(o: &ProvisionOptions, start: Instant) -> Result<()> {
    if o.cancellation.is_cancelled() {
        Err(Error::Cancelled)
    } else if start.elapsed() >= o.timeout {
        Err(Error::Deadline)
    } else {
        Ok(())
    }
}

/// SHA-256 and size of a file, failing above `limit` bytes and checking cancellation while
/// reading.
fn hash_file(
    path: &Path,
    limit: u64,
    o: &ProvisionOptions,
    start: Instant,
) -> Result<(String, u64)> {
    let mut file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(Error::InvalidInput(
            "Hub artifact is not a regular file".into(),
        ));
    }
    let mut h = Sha256::new();
    let mut bytes = 0u64;
    let mut b = [0; 65536];
    loop {
        check(o, start)?;
        let n = file.read(&mut b)?;
        if n == 0 {
            break;
        }
        bytes = bytes
            .checked_add(n as u64)
            .ok_or_else(|| Error::Limit("Hub artifact size".into()))?;
        if bytes > limit {
            return Err(Error::Limit("Hub artifact bytes".into()));
        }
        h.update(&b[..n]);
    }
    Ok((format!("{:x}", h.finalize()), bytes))
}

/// Sends provisioning events for one model to an observer.
struct Events<'a> {
    /// The model being provisioned.
    spec: &'a HubModelSpec,
    /// Receives the events.
    observer: &'a dyn ModelProgressObserver,
    /// When provisioning started.
    start: Instant,
    /// Bytes of finished files plus the current file, for the total progress.
    aggregate: Cell<u64>,
}

impl Events<'_> {
    /// Sends a progress event, keeping the running byte total across files.
    #[allow(clippy::too_many_arguments)]
    fn emit(
        &self,
        stage: ModelProvisionStage,
        revision: &str,
        index: Option<usize>,
        bytes: u64,
        done: u64,
        total: Option<u64>,
        message: Option<String>,
    ) {
        let aggregate = if index.is_some() {
            let value = done.saturating_add(bytes);
            self.aggregate.set(value);
            value
        } else {
            self.aggregate.get()
        };
        self.observer.event(&ModelProgressEvent {
            schema_version: "omniattach/model-progress/0.2",
            model_id: self.spec.repo_id.clone(),
            revision: revision.into(),
            stage,
            file: index.map(|i| self.spec.files[i - 1].path.clone()),
            file_index: index,
            file_count: self.spec.files.len(),
            file_bytes: bytes,
            downloaded_bytes: aggregate,
            total_bytes: total,
            elapsed_ms: self.start.elapsed().as_millis().min(u64::MAX as u128) as u64,
            message,
        });
    }
}

/// Polls a download future while checking cancellation, the deadline and the size limit, and
/// reports progress meanwhile.
#[allow(clippy::too_many_arguments)]
async fn guarded<T>(
    future: impl Future<Output = Result<T>>,
    o: &ProvisionOptions,
    e: &Events<'_>,
    revision: &str,
    index: Option<usize>,
    done: u64,
    prior_sizes: u64,
    progress: Option<&progress::HubProgress>,
) -> Result<T> {
    tokio::pin!(future);
    loop {
        check(o, e.start)?;
        if let Some(p) = progress {
            let (bytes, total) = p.snapshot();
            if bytes > o.max_file_bytes
                || total.is_some_and(|v| v > o.max_file_bytes)
                || prior_sizes.saturating_add(total.unwrap_or(bytes)) > o.max_total_bytes
            {
                return Err(Error::Limit("Hub download byte budget".into()));
            }
        }
        tokio::select! {result=&mut future=>{check(o,e.start)?;return result;},_=tokio::time::sleep(Duration::from_millis(200))=>{if let Some(p)=progress{let (b,t)=p.snapshot();e.emit(ModelProvisionStage::Downloading,revision,index,b,done,t,None);}}}
    }
}

impl ModelStore {
    /// A store rooted at `root` (made absolute).
    pub fn new(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        Ok(Self {
            root: if root.is_absolute() {
                root
            } else {
                std::env::current_dir()?.join(root)
            },
        })
    }

    /// A store in `HF_HUB_CACHE`, or the default Hugging Face cache.
    pub fn from_env() -> Result<Self> {
        if let Some(root) = std::env::var_os("HF_HUB_CACHE") {
            return Self::new(PathBuf::from(root));
        }
        Self::new(Cache::from_env().path().clone())
    }

    /// The cache directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The Hub repository handle for a specification.
    fn repo(&self, s: &HubModelSpec) -> Repo {
        Repo::with_revision(s.repo_id.clone(), RepoType::Model, s.revision.clone())
    }

    /// The commit hash the cache records for the requested revision, if any.
    fn cached_revision(&self, s: &HubModelSpec) -> Result<Option<String>> {
        if commit(&s.revision) {
            return Ok(Some(s.revision.to_ascii_lowercase()));
        }
        let path = self
            .root
            .join(self.repo(s).folder_name())
            .join("refs")
            .join(&s.revision);
        let mut raw = String::new();
        match fs::File::open(path) {
            Ok(file) => {
                file.take(129).read_to_string(&mut raw)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let revision = raw.trim();
        if !commit(revision) {
            return Err(Error::InvalidOutput(
                "invalid Hub cache revision reference".into(),
            ));
        }
        Ok(Some(revision.to_string()))
    }

    /// Checks the cached snapshot of a revision: every selected file present, within limits and
    /// matching its expected hash.
    fn snapshot(
        &self,
        s: &HubModelSpec,
        revision: &str,
        o: &ProvisionOptions,
        start: Instant,
    ) -> Result<InstalledModel> {
        let directory = self
            .root
            .join(self.repo(s).folder_name())
            .join("snapshots")
            .join(revision);
        let root = self.root.canonicalize()?;
        let mut files = Vec::new();
        let mut total = 0u64;
        for file in &s.files {
            let path = directory.join(&file.path);
            let actual = path.canonicalize()?;
            if !actual.starts_with(&root) {
                return Err(Error::InvalidInput(
                    "Hub cache file escapes configured root".into(),
                ));
            }
            let (hash, bytes) = hash_file(&path, o.max_file_bytes, o, start)?;
            if file
                .sha256
                .as_ref()
                .is_some_and(|h| h.to_ascii_lowercase() != hash)
            {
                return Err(Error::InvalidOutput(format!(
                    "Hub checksum mismatch: {}",
                    file.path
                )));
            }
            total = total
                .checked_add(bytes)
                .ok_or_else(|| Error::Limit("Hub total bytes".into()))?;
            if total > o.max_total_bytes {
                return Err(Error::Limit("Hub total bytes".into()));
            }
            files.push(InstalledFile {
                path: file.path.clone(),
                sha256: hash,
                bytes,
            });
        }
        Ok(InstalledModel {
            spec: s.clone(),
            resolved_revision: revision.into(),
            directory,
            files,
        })
    }

    /// Verifies the model is installed in the cache, without network access.
    pub fn verify(&self, s: &HubModelSpec, o: &ProvisionOptions) -> Result<InstalledModel> {
        validate(s)?;
        let start = Instant::now();
        check(o, start)?;
        let revision = self
            .cached_revision(s)?
            .ok_or_else(|| Error::InvalidInput("Hub revision is not cached".into()))?;
        self.snapshot(s, &revision, o, start)
    }

    /// Reports whether the model is ready, missing or broken.
    pub fn inspect(&self, s: &HubModelSpec, o: &ProvisionOptions) -> Result<ModelStatus> {
        validate(s)?;
        match self.verify(s, o) {
            Ok(model) => Ok(ModelStatus::Ready { model }),
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                Ok(ModelStatus::Missing)
            }
            Err(Error::InvalidInput(message)) if message == "Hub revision is not cached" => {
                Ok(ModelStatus::Missing)
            }
            Err(Error::Cancelled) => Err(Error::Cancelled),
            Err(Error::Deadline) => Err(Error::Deadline),
            Err(e) => Ok(ModelStatus::Invalid {
                reason: e.to_string(),
            }),
        }
    }

    /// Makes the model available (from cache or by download, as the options allow), without
    /// progress reports.
    pub fn provision(&self, s: &HubModelSpec, o: &ProvisionOptions) -> Result<InstalledModel> {
        self.provision_with_progress(s, o, &|_: &ModelProgressEvent| {})
    }

    /// Own runtime prevents nested-runtime panics and contains SDK background tasks.
    /// Observer callbacks can run on this provisioning worker thread; use UI channels.
    pub fn provision_with_progress(
        &self,
        s: &HubModelSpec,
        o: &ProvisionOptions,
        observer: &dyn ModelProgressObserver,
    ) -> Result<InstalledModel> {
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let events = Events {
                        spec: s,
                        observer,
                        start: Instant::now(),
                        aggregate: Cell::new(0),
                    };
                    events.emit(
                        ModelProvisionStage::Started,
                        &s.revision,
                        None,
                        0,
                        0,
                        None,
                        None,
                    );
                    let result = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(runtime) => {
                            let result = runtime.block_on(self.run(s, o, &events));
                            runtime.shutdown_timeout(Duration::from_secs(1));
                            result
                        }
                        Err(error) => Err(Error::Io(error)),
                    };
                    let stage = match &result {
                        Ok(_) => ModelProvisionStage::Completed,
                        Err(Error::Cancelled) => ModelProvisionStage::Cancelled,
                        Err(_) => ModelProvisionStage::Failed,
                    };
                    events.emit(
                        stage,
                        result.as_ref().map(|m| m.revision()).unwrap_or(&s.revision),
                        None,
                        0,
                        0,
                        None,
                        result.as_ref().err().map(ToString::to_string),
                    );
                    result
                })
                .join()
                .unwrap_or_else(|_| {
                    Err(Error::InvalidOutput(
                        "Hub provisioning worker panicked".into(),
                    ))
                })
        })
    }

    /// The provisioning steps: check the cache, resolve the revision, download missing files
    /// with progress and limits, then verify the snapshot.
    async fn run(
        &self,
        s: &HubModelSpec,
        o: &ProvisionOptions,
        e: &Events<'_>,
    ) -> Result<InstalledModel> {
        validate(s)?;
        check(o, e.start)?;
        e.emit(
            ModelProvisionStage::CheckingCache,
            &s.revision,
            None,
            0,
            0,
            None,
            None,
        );
        if !o.refresh
            && let Some(revision) = self.cached_revision(s)?
        {
            match self.snapshot(s, &revision, o, e.start) {
                Ok(model) => {
                    e.emit(
                        ModelProvisionStage::CacheHit,
                        &revision,
                        None,
                        0,
                        0,
                        None,
                        None,
                    );
                    return Ok(model);
                }
                Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        if !o.allow_network {
            return Err(Error::Configuration(
                "Hub files missing; explicit network permission required".into(),
            ));
        }
        let cache = Cache::new(self.root.clone());
        let mut builder = ApiBuilder::from_cache(cache.clone())
            .with_progress(false)
            .with_max_files(1);
        if let Some(token) = o.token.clone().or_else(|| std::env::var("HF_TOKEN").ok()) {
            builder = builder.with_token(Some(token));
        }
        let api = builder
            .build()
            .map_err(|_| Error::Configuration("cannot create Hugging Face Hub client".into()))?;
        e.emit(
            ModelProvisionStage::ResolvingRevision,
            &s.revision,
            None,
            0,
            0,
            None,
            None,
        );
        let requested = api.repo(self.repo(s));
        let info = guarded(
            async {
                requested.info().await.map_err(|_| {
                    Error::InvalidOutput(
                        "Hub repository/revision request failed; check access and identity".into(),
                    )
                })
            },
            o,
            e,
            &s.revision,
            None,
            0,
            0,
            None,
        )
        .await?;
        if !commit(&info.sha)
            || s.files
                .iter()
                .any(|f| !info.siblings.iter().any(|entry| entry.rfilename == f.path))
        {
            return Err(Error::InvalidOutput(
                "Hub resolved invalid revision or missing selected file".into(),
            ));
        }
        let repo = api.repo(Repo::with_revision(
            s.repo_id.clone(),
            RepoType::Model,
            info.sha.clone(),
        ));
        let mut done = 0u64;
        let mut sizes = 0u64;
        for (index, file) in s.files.iter().enumerate() {
            e.emit(
                ModelProvisionStage::FileStarted,
                &info.sha,
                Some(index + 1),
                0,
                done,
                None,
                None,
            );
            let progress = progress::HubProgress::default();
            let path = guarded(
                async {
                    repo.download_with_progress(&file.path, progress.clone())
                        .await
                        .map_err(|_| {
                            Error::InvalidOutput(format!("Hub download failed: {}", file.path))
                        })
                },
                o,
                e,
                &info.sha,
                Some(index + 1),
                done,
                sizes,
                Some(&progress),
            )
            .await?;
            let (count, total) = progress.snapshot();
            e.emit(
                ModelProvisionStage::FileDownloaded,
                &info.sha,
                Some(index + 1),
                count,
                done,
                total,
                None,
            );
            e.emit(
                ModelProvisionStage::VerifyingFile,
                &info.sha,
                Some(index + 1),
                count,
                done,
                total,
                None,
            );
            let (hash, bytes) = hash_file(&path, o.max_file_bytes, o, e.start)?;
            if file
                .sha256
                .as_ref()
                .is_some_and(|h| h.to_ascii_lowercase() != hash)
            {
                return Err(Error::InvalidOutput(format!(
                    "Hub checksum mismatch: {}",
                    file.path
                )));
            }
            sizes = sizes
                .checked_add(bytes)
                .ok_or_else(|| Error::Limit("Hub total bytes".into()))?;
            if sizes > o.max_total_bytes {
                return Err(Error::Limit("Hub total bytes".into()));
            }
            done = done.saturating_add(count);
        }
        let installed = self.snapshot(s, &info.sha, o, e.start)?;
        cache.repo(self.repo(s)).create_ref(&info.sha)?;
        Ok(installed)
    }
}

/// One pinned whisper.cpp model of `model-specs/whisper-cpp.json`.
#[derive(Debug, Clone, Deserialize)]
struct WhisperCppModel {
    /// Short name, such as `base`, `base.en` or `large-v3-turbo-q5_0`.
    name: String,
    /// The ggml file in the repository.
    file: String,
    /// SHA-256 of the file.
    sha256: String,
}

/// The pinned whisper.cpp model list: one repository and commit, many ggml files.
#[derive(Debug, Clone, Deserialize)]
struct WhisperCppModels {
    /// Repository id.
    repo_id: String,
    /// The pinned commit.
    revision: String,
    /// The models.
    models: Vec<WhisperCppModel>,
}

/// Reads the bundled whisper.cpp model list.
fn whisper_cpp_list() -> Result<WhisperCppModels> {
    Ok(serde_json::from_str(include_str!(
        "../model-specs/whisper-cpp.json"
    ))?)
}

/// The names of the pinned whisper.cpp models (`tiny`, `base.en`, `small-q5_1`,
/// `large-v3-turbo`, ...), for [`whisper_cpp_spec`].
pub fn whisper_cpp_models() -> Result<Vec<String>> {
    Ok(whisper_cpp_list()?
        .models
        .into_iter()
        .map(|m| m.name)
        .collect())
}

/// The specification of one whisper.cpp ggml model from `ggerganov/whisper.cpp`, pinned to a
/// commit and SHA-256. `name` is the file name without `ggml-` and `.bin`, such as `base` or
/// `large-v3-turbo`. Provision it, then pass
/// [`InstalledModel::whisper_cpp_model`] to the `whisper_cpp` builder method.
pub fn whisper_cpp_spec(name: &str) -> Result<HubModelSpec> {
    let list = whisper_cpp_list()?;
    let model = list.models.iter().find(|m| m.name == name).ok_or_else(|| {
        Error::Configuration(format!(
            "unknown whisper.cpp model {name:?}; known: {}",
            list.models
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })?;
    Ok(HubModelSpec {
        repo_id: list.repo_id.clone(),
        revision: list.revision.clone(),
        files: vec![HubFile {
            path: model.file.clone(),
            sha256: Some(model.sha256.clone()),
        }],
    })
}

/// The built-in specification of the TexTeller 3 ONNX model.
pub fn texteller3_onnx_spec() -> Result<HubModelSpec> {
    Ok(serde_json::from_str(include_str!(
        "../model-specs/texteller3-onnx.json"
    ))?)
}
