// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The built-in routes and the builder methods that register them: portable text and Markdown,
//! the document parsers, PDF images and equations, external tools and layout converters.

#[cfg(feature = "documents")]
pub(crate) mod documents;

#[cfg(feature = "backends")]
mod external;

#[cfg(feature = "backends")]
mod layout;

#[cfg(all(feature = "documents", feature = "backends"))]
mod pdf_equations;

#[cfg(feature = "documents")]
pub(crate) mod pdf_images;

pub(crate) mod portable;

#[cfg(feature = "backends")]
pub use external::ExternalAdapter;

/// A runner that reports every tool run of a job as [`crate::ProgressStep::ToolStarted`] and
/// [`crate::ProgressStep::ToolFinished`] events, then runs it with the wrapped runner.
#[cfg(feature = "backends")]
pub(crate) struct ObservedRunner {
    /// The runner that does the work.
    inner: std::sync::Arc<dyn crate::backends::Runner>,
    /// The job whose observer receives the events.
    job: crate::JobContext,
}

#[cfg(feature = "backends")]
impl ObservedRunner {
    /// Wraps `inner` so its runs are reported to `job`.
    pub(crate) fn new(
        inner: &std::sync::Arc<dyn crate::backends::Runner>,
        job: &crate::JobContext,
    ) -> Self {
        Self {
            inner: inner.clone(),
            job: job.clone(),
        }
    }
}

#[cfg(feature = "backends")]
impl crate::backends::Runner for ObservedRunner {
    /// Reports the start, runs the command and reports the end with its duration and result.
    fn run(
        &self,
        spec: &crate::backends::CommandSpec,
        options: &crate::backends::RunOptions,
    ) -> crate::Result<crate::backends::ProcessOutput> {
        // Only the file name: full paths can be long or private.
        let tool = spec
            .program
            .file_name()
            .unwrap_or(spec.program.as_os_str())
            .to_string_lossy()
            .into_owned();
        self.job
            .step(crate::ProgressStep::ToolStarted { tool: tool.clone() });
        let started = std::time::Instant::now();
        let result = self.inner.run(spec, options);
        self.job.step(crate::ProgressStep::ToolFinished {
            tool,
            elapsed_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
            ok: result.is_ok(),
        });
        result
    }
}
