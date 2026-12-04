// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Opt-in fallback: tries an ordered list of routes until one gives an acceptable result.
//! The policy decides which errors allow the next route and what counts as acceptable,
//! every attempt reads the same snapshot of the input, and a report records each
//! attempt. Ordinary plan and convert stay single-route.

use crate::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// One route to try in a fallback chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FallbackCandidate {
    /// Route id.
    pub route: String,
    /// Options for this route, replacing the request options.
    pub options: Option<serde_json::Value>,
}

impl FallbackCandidate {
    /// A candidate route without its own options.
    pub fn new(route: impl Into<String>) -> Self {
        Self {
            route: route.into(),
            options: None,
        }
    }

    /// Replace, not merge, the request options for this candidate.
    pub fn with_options(mut self, options: serde_json::Value) -> Self {
        self.options = Some(options);
        self
    }
}

/// Errors after which the next candidate is tried.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FallbackRetry {
    /// The external tool is missing.
    ToolUnavailable,
    /// The external process failed.
    ProcessFailure,
    /// The attempt ran out of time.
    AttemptTimeout,
}

/// When a result is good enough to stop trying.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FallbackAcceptance {
    /// Any successful result.
    #[default]
    AnySuccess,
    /// A result with some text.
    NonEmptyText,
    /// A result with at least `min` text characters.
    MinTextChars {
        /// Smallest accepted number of characters.
        min: usize,
    },
}

/// How to try several routes in order until one gives an acceptable result.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FallbackPolicy {
    /// Routes to try, in order.
    pub candidates: Vec<FallbackCandidate>,
    /// Errors after which the next candidate is tried.
    pub retry_on: Vec<FallbackRetry>,
    /// When a result is good enough.
    pub acceptance: FallbackAcceptance,
    /// Time limit for each attempt, in milliseconds.
    pub per_attempt_timeout_ms: Option<u64>,
}

impl Default for FallbackPolicy {
    /// No candidates; retry when a tool is missing or fails; accept any successful result.
    fn default() -> Self {
        Self {
            candidates: Vec::new(),
            retry_on: vec![
                FallbackRetry::ToolUnavailable,
                FallbackRetry::ProcessFailure,
            ],
            acceptance: FallbackAcceptance::AnySuccess,
            per_attempt_timeout_ms: None,
        }
    }
}

impl FallbackPolicy {
    /// A policy trying `routes` in order.
    pub fn new<I, S>(routes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            candidates: routes.into_iter().map(FallbackCandidate::new).collect(),
            ..Default::default()
        }
    }

    /// Sets the rule that decides whether a result is good enough.
    pub fn with_acceptance(mut self, acceptance: FallbackAcceptance) -> Self {
        self.acceptance = acceptance;
        self
    }
}

/// How one attempt ended.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FallbackOutcome {
    /// The result was accepted.
    Accepted,
    /// The result did not meet the acceptance rule.
    Rejected,
    /// An error after which the next candidate is tried.
    RetryableError,
    /// An error that stops the chain.
    TerminalError,
}

/// A record of one attempt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FallbackAttempt {
    /// Route id.
    pub route: String,
    /// How it ended.
    pub outcome: FallbackOutcome,
    /// How long it took, in milliseconds.
    pub elapsed_ms: u64,
    /// The kind of retryable error, if any.
    pub retry_class: Option<FallbackRetry>,
    /// Error message or rejection reason.
    pub detail: Option<String>,
}

/// A record of a whole fallback chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FallbackReport {
    /// Version of the report format.
    pub schema_version: String,
    /// The requested goal.
    pub goal: Goal,
    /// Route ids in the order they were to be tried.
    pub candidates: Vec<String>,
    /// Facts about the input file, once staged.
    pub source: Option<SourceIdentity>,
    /// The attempts made.
    pub attempts: Vec<FallbackAttempt>,
    /// The route whose result was accepted, if any.
    pub selected_route: Option<String>,
    /// Total time, in milliseconds.
    pub elapsed_ms: u64,
}

/// Milliseconds since `start`.
fn elapsed(start: Instant) -> u64 {
    start.elapsed().as_millis().min(u64::MAX as u128) as u64
}

/// Fails when cancelled or the overall timeout passed.
fn check(context: &Context, start: Instant) -> Result<()> {
    if context.cancellation.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if context.policy.timeout.is_some_and(|d| start.elapsed() >= d) {
        return Err(Error::Deadline);
    }
    Ok(())
}

/// Checks the fallback policy: no fixed route in the request, candidates present and unique,
/// sane limits.
fn validate(request: &ConversionRequest, policy: &FallbackPolicy) -> Result<()> {
    if request.route.is_some() {
        return Err(Error::Configuration(
            "fallback and request.route are mutually exclusive".into(),
        ));
    }
    if policy.candidates.is_empty() || policy.candidates.len() > 32 {
        return Err(Error::Configuration(
            "fallback requires 1..=32 candidates".into(),
        ));
    }
    if policy.per_attempt_timeout_ms == Some(0) {
        return Err(Error::Configuration(
            "per-attempt timeout must be positive".into(),
        ));
    }
    if matches!(
        policy.acceptance,
        FallbackAcceptance::MinTextChars { min: 0 }
    ) {
        return Err(Error::Configuration(
            "minimum text characters must be positive".into(),
        ));
    }
    let mut seen = HashSet::new();
    for candidate in &policy.candidates {
        if candidate.route.trim().is_empty() || !seen.insert(&candidate.route) {
            return Err(Error::Configuration(
                "fallback route IDs must be nonempty and unique".into(),
            ));
        }
    }
    Ok(())
}

/// Whether an error allows trying the next route, and under which retry class.
fn retry_class(error: &Error, attempt_cap: bool) -> Option<FallbackRetry> {
    match error {
        Error::Deadline if attempt_cap => Some(FallbackRetry::AttemptTimeout),
        Error::Spawn { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
            Some(FallbackRetry::ToolUnavailable)
        }
        Error::ProcessFailed { code: Some(_), .. } => Some(FallbackRetry::ProcessFailure),
        Error::Timeout(_) => Some(FallbackRetry::AttemptTimeout),
        _ => None,
    }
}

/// True when the result meets the acceptance rule (any success, non-empty text or a minimum
/// number of characters).
fn accepted(bundle: &Bundle, rule: &FallbackAcceptance) -> bool {
    let count = || {
        bundle
            .manifest()
            .text
            .iter()
            .flat_map(|t| t.text.chars())
            .filter(|c| !c.is_whitespace())
            .count()
    };
    match rule {
        FallbackAcceptance::AnySuccess => true,
        FallbackAcceptance::NonEmptyText => count() > 0,
        FallbackAcceptance::MinTextChars { min } => count() >= *min,
    }
}

/// A record of one route attempt for the fallback report.
fn attempt(
    route: &str,
    outcome: FallbackOutcome,
    start: Instant,
    class: Option<FallbackRetry>,
    detail: Option<String>,
) -> FallbackAttempt {
    FallbackAttempt {
        route: route.into(),
        outcome,
        elapsed_ms: elapsed(start),
        retry_class: class,
        detail: detail.map(|s| s.chars().take(1024).collect()),
    }
}

/// Copies the input once into a private folder so every attempt reads the same bytes.
fn snapshot(
    request: &ConversionRequest,
    context: &Context,
    start: Instant,
) -> Result<(tempfile::TempDir, PathBuf, SourceIdentity)> {
    check(context, start)?;
    let mut reader = File::open(&request.path)?;
    if !reader.metadata()?.is_file() {
        return Err(Error::InvalidInput("not a regular file".into()));
    }
    let directory = if let Some(parent) = &context.policy.scratch_parent {
        tempfile::Builder::new()
            .prefix("omniattach-fallback-")
            .tempdir_in(parent.canonicalize()?)?
    } else {
        tempfile::Builder::new()
            .prefix("omniattach-fallback-")
            .tempdir()?
    };
    let extension = request
        .path
        .extension()
        .and_then(|v| v.to_str())
        .filter(|v| v.len() <= 16 && v.bytes().all(|b| b.is_ascii_alphanumeric()));
    let path = directory.path().join(
        extension
            .map(|e| format!("input.{e}"))
            .unwrap_or_else(|| "input".into()),
    );
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        check(context, start)?;
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        bytes = bytes
            .checked_add(count as u64)
            .ok_or_else(|| Error::Limit("fallback input size overflow".into()))?;
        if bytes > context.policy.limits.input_bytes {
            return Err(Error::Limit("fallback input bytes".into()));
        }
        hash.update(&buffer[..count]);
        writer.write_all(&buffer[..count])?;
    }
    check(context, start)?;
    Ok((
        directory,
        path,
        SourceIdentity {
            name: request.path.to_string_lossy().into_owned(),
            bytes,
            sha256: format!("{:x}", hash.finalize()),
        },
    ))
}

impl OmniAttach {
    /// Run an explicit ordered chain; ordinary convert remains single-route.
    /// Success includes an audit payload; failure is Error::Fallback with typed source/report.
    pub fn convert_with_fallback(
        &self,
        request: &ConversionRequest,
        context: &Context,
        policy: &FallbackPolicy,
    ) -> Result<Bundle> {
        let start = Instant::now();
        let mut report = FallbackReport {
            schema_version: "omniattach/fallback/0.1".into(),
            goal: request.goal.clone(),
            candidates: policy.candidates.iter().map(|c| c.route.clone()).collect(),
            source: None,
            attempts: Vec::new(),
            selected_route: None,
            elapsed_ms: 0,
        };
        match self.run_fallback(request, context, policy, start, &mut report) {
            Ok(bundle) => Ok(bundle),
            Err(source) => {
                report.elapsed_ms = elapsed(start);
                context.progress.event(&ProgressEvent {
                    route: report
                        .attempts
                        .last()
                        .map(|a| a.route.clone())
                        .unwrap_or_else(|| "fallback".into()),
                    stage: Stage::Failed,
                    elapsed_ms: report.elapsed_ms,
                    message: Some(source.to_string().chars().take(1024).collect()),
                    step: None,
                });
                Err(Error::Fallback {
                    report: Box::new(report),
                    source: Box::new(source),
                })
            }
        }
    }

    /// Tries the candidate routes in order on one snapshot of the input until a result is
    /// accepted; every attempt is recorded in the report.
    fn run_fallback(
        &self,
        request: &ConversionRequest,
        context: &Context,
        policy: &FallbackPolicy,
        start: Instant,
        report: &mut FallbackReport,
    ) -> Result<Bundle> {
        check(context, start)?;
        validate(request, policy)?;
        let (_snapshot, path, source) = snapshot(request, context, start)?;
        report.source = Some(source.clone());
        let mut requests = Vec::new();
        // Validate the entire chain, including permissions, before the first converter.
        for candidate in &policy.candidates {
            check(context, start)?;
            let mut request = request.clone();
            request.path = path.clone();
            request.route = Some(candidate.route.clone());
            if let Some(options) = &candidate.options {
                request.options = options.clone();
            }
            self.plan(&request, context)?;
            check(context, start)?;
            requests.push(request);
        }
        for request in requests {
            check(context, start)?;
            let route = request.route.as_deref().expect("preflight sets route");
            let mut child = context.clone();
            // Each attempt gets the time left overall, capped by the per-attempt timeout.
            let overall = context
                .policy
                .timeout
                .map(|d| d.saturating_sub(start.elapsed()));
            let per_attempt = policy.per_attempt_timeout_ms.map(Duration::from_millis);
            child.policy.timeout = match (overall, per_attempt) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (Some(a), None) => Some(a),
                (None, b) => b,
            };
            // Attempts report their progress, but only the whole chain reports Completed or Failed.
            let observer = context.progress.clone();
            child.progress = Arc::new(move |event: &ProgressEvent| {
                if !matches!(&event.stage, Stage::Completed | Stage::Failed) {
                    let mut event = event.clone();
                    event.elapsed_ms = elapsed(start);
                    observer.event(&event);
                }
            });
            let began = Instant::now();
            let result = self.convert(&request, &child);
            if let Err(error) = check(context, start) {
                report.attempts.push(attempt(
                    route,
                    FallbackOutcome::TerminalError,
                    began,
                    None,
                    Some(error.to_string()),
                ));
                return Err(error);
            }
            // Accept the first acceptable bundle; rejected bundles are deleted at once, and errors
            // move on only when the retry policy allows it.
            match result {
                Ok(mut bundle) => {
                    if !accepted(&bundle, &policy.acceptance) {
                        report.attempts.push(attempt(
                            route,
                            FallbackOutcome::Rejected,
                            began,
                            None,
                            Some("text acceptance criterion not satisfied".into()),
                        ));
                        bundle.discard()?;
                        continue;
                    }
                    if bundle.payload("omniattach/fallback/0.1").is_some() {
                        let error = Error::InvalidOutput(
                            "converter used the reserved fallback report schema".into(),
                        );
                        report.attempts.push(attempt(
                            route,
                            FallbackOutcome::TerminalError,
                            began,
                            None,
                            Some(error.to_string()),
                        ));
                        return Err(error);
                    }
                    report.attempts.push(attempt(
                        route,
                        FallbackOutcome::Accepted,
                        began,
                        None,
                        None,
                    ));
                    report.selected_route = Some(route.into());
                    report.elapsed_ms = elapsed(start);
                    let payload = serde_json::to_value(&*report)?;
                    let manifest = bundle.manifest_mut();
                    manifest.source = source.clone();
                    manifest.elapsed_ms = report.elapsed_ms;
                    manifest.payloads.push(Payload {
                        schema: "omniattach/fallback/0.1".into(),
                        value: payload,
                    });
                    manifest.warnings.push(Warning { code: "FALLBACK_SELECTED".into(), message: format!("Selected {route} after {} attempt(s); only the accepted bundle is retained", report.attempts.len()) });
                    manifest.warnings.push(Warning { code: "FALLBACK_SOURCE_SNAPSHOT".into(), message: "Facade source identifies the original input; converter payload source names may identify staged snapshot copies. Artifact paths and bytes are unchanged.".into() });
                    check(context, start)?;
                    context.progress.event(&ProgressEvent {
                        route: route.into(),
                        stage: Stage::Completed,
                        elapsed_ms: elapsed(start),
                        message: None,
                        step: None,
                    });
                    return Ok(bundle);
                }
                Err(error) => {
                    let class = retry_class(&error, per_attempt.is_some());
                    let retry = class.is_some_and(|c| policy.retry_on.contains(&c));
                    report.attempts.push(attempt(
                        route,
                        if retry {
                            FallbackOutcome::RetryableError
                        } else {
                            FallbackOutcome::TerminalError
                        },
                        began,
                        class,
                        Some(error.to_string()),
                    ));
                    if !retry {
                        return Err(error);
                    }
                }
            }
        }
        check(context, start)?;
        Err(Error::FallbackExhausted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Policies are validated and JSON defaults apply.
    #[test]
    fn policy_validation_and_json_defaults() {
        let request = ConversionRequest::new("a.pdf", Goal::Markdown);
        assert!(validate(&request, &FallbackPolicy::new(["a", "b"])).is_ok());
        assert!(validate(&request, &FallbackPolicy::new(["a", "a"])).is_err());
        assert!(
            validate(
                &request.clone().with_route("a"),
                &FallbackPolicy::new(["a"])
            )
            .is_err()
        );
        assert!(validate(&request, &FallbackPolicy::default()).is_err());
        let policy: FallbackPolicy =
            serde_json::from_str(r#"{"candidates":[{"route":"a"}]}"#).unwrap();
        assert_eq!(policy.retry_on.len(), 2);
        assert!(policy.candidates[0].options.is_none());
    }

    /// Errors such as cancellation can never be retried.
    #[test]
    fn terminal_classes_cannot_be_enabled_as_retries() {
        for error in [
            Error::Cancelled,
            Error::Limit("fixture".into()),
            Error::InvalidInput("fixture".into()),
            Error::InvalidOutput("fixture".into()),
            Error::ExternalDisabled,
            Error::Converter {
                route: "a".into(),
                message: "opaque failure".into(),
            },
        ] {
            assert!(retry_class(&error, true).is_none());
        }
        assert_eq!(
            retry_class(&Error::Deadline, true),
            Some(FallbackRetry::AttemptTimeout)
        );
        assert_eq!(retry_class(&Error::Deadline, false), None);
    }
}
