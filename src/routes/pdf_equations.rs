// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! External-worker equation route for image equations; default extraction
//! is unchanged. Without `block_ids` the images that `pdf-equations`
//! detects as display equations are recognized.
use crate::*;
use backends::formula_worker::hash_file;
use backends::{FormulaImage, RunOptions, Runner, run_formula_worker};
use documents::{Block, BlockKind, ExtractedAsset, pdf_equations::*};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    sync::Arc,
};

impl OmniAttachBuilder {
    /// Adds the `pdf-equations` route, which recognizes PDF equation images with the worker set
    /// by [`OmniAttachBuilder::formula_worker`]. Building fails when no worker is set.
    pub fn pdf_equations(self) -> Self {
        self.add(|setup| {
            let config = setup.formula_worker.clone().ok_or_else(|| {
                Error::Configuration("the pdf-equations route needs a formula worker".into())
            })?;
            Ok(vec![(
                Route::new("pdf-equations", vec![Format::Pdf], vec![Goal::Custom("pdf-equations".into())], ExecutionKind::External)
                    .with_description("Explicit native PDF image equation recognition; configured local worker, image fallback; detected or explicit block selection"),
                Arc::new(EquationConverter { config, runner: setup.runner.clone() }),
            )])
        })
    }
}

/// The options of the equation route: which images to recognize and the limits.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    /// Image occurrence blocks to recognize; detected image equations when omitted.
    #[serde(default)]
    block_ids: Option<Vec<String>>,
    /// Document limits, as for document routes.
    #[serde(default)]
    limits: Option<Value>,
}

/// Recognizes PDF equation images with an external worker.
struct EquationConverter {
    /// The worker settings.
    config: backends::FormulaWorkerConfig,
    /// Runs the worker process.
    runner: Arc<dyn Runner>,
}

impl Converter for EquationConverter {
    /// Finds the equation images of a PDF (or the requested block ids), writes them to scratch
    /// files, runs the formula worker once on all of them and returns the recognized LaTeX.
    /// Needs external execution to be allowed.
    fn convert(
        &self,
        input: &StagedInput,
        request: &ConversionRequest,
        job: &JobContext,
    ) -> Result<ConversionData> {
        job.check()?;
        if !job.policy().allow_external {
            return Err(Error::ExternalDisabled);
        }
        let selection: Selection = serde_json::from_value(request.options.clone())
            .map_err(|e| Error::Configuration(e.to_string()))?;
        let limits = EquationLimits::default();
        // First run the PDF image projection to get the document with its image blocks.
        let mut base_request = request.clone();
        base_request.options = match &selection.limits {
            Some(limits) => json!({ "limits": limits }),
            None => Value::Null,
        };
        let doc_options = documents::Options {
            limits: match &selection.limits {
                Some(limits) => job.policy().limits.with_overrides(limits)?,
                None => job.policy().limits.clone(),
            },
            ..Default::default()
        };
        let mut data =
            crate::routes::pdf_images::PdfImageConverter.convert(input, &base_request, job)?;
        let payload = data
            .payloads
            .pop()
            .ok_or_else(|| Error::InvalidOutput("missing image projection payload".into()))?;
        let doc: documents::Document = serde_json::from_value(payload.value)?;
        // Without an explicit selection, recognize the images detected as display equations.
        let detected = selection.block_ids.is_none();
        let block_ids = match selection.block_ids {
            Some(ids) => ids,
            None => {
                let bytes = fs::read(&input.path)?;
                let name = input.source.name.as_str();
                let scan =
                    crate::documents::Pdf::new(name, &bytes, &doc_options).equations(None)?;
                job.check()?;
                image_equation_blocks(&doc, &scan)
                    .into_iter()
                    .map(|(_, id)| id)
                    .take(limits.max_equations)
                    .collect()
            }
        };
        let selected: BTreeSet<_> = block_ids.iter().cloned().collect();
        if selected.len() != block_ids.len() || selected.len() > limits.max_equations {
            return Err(Error::Configuration(
                "duplicate or excessive equation block IDs".into(),
            ));
        }
        if selected.iter().any(|id| {
            !doc.blocks
                .iter()
                .any(|b| b.id == *id && matches!(&b.kind, BlockKind::Image { .. }))
        }) {
            return Err(Error::Configuration(
                "selection contains an unknown/non-image block ID".into(),
            ));
        }
        if data.artifacts.len().saturating_add(1) > job.policy().limits.artifact_count {
            return Err(Error::Limit("equation artifact count".into()));
        }
        // Write the selected images to scratch files for one batch worker run.
        let mut images = Vec::new();
        for block in &doc.blocks {
            if !selected.contains(&block.id) {
                continue;
            }
            let BlockKind::Image { asset_id } = &block.kind else {
                unreachable!()
            };
            if let Some(asset) = doc.assets.iter().find(|a| a.id == *asset_id)
                && matches!(asset.media_type.as_str(), "image/png" | "image/jpeg")
                && asset.bytes.len() <= limits.max_image_bytes
            {
                images.push(FormulaImage {
                    id: block.id.clone(),
                    path: input.output_dir.join(&asset.filename),
                });
            }
        }
        let mut predictions = BTreeMap::new();
        let mut response =
            json!({"results":[],"metadata":{"execution":"not_run_no_eligible_selection"}});
        if !images.is_empty() {
            let work_dir = input
                .path
                .parent()
                .ok_or_else(|| Error::InvalidInput("missing job directory".into()))?;
            let mut run = RunOptions {
                cancellation: job.cancellation().clone(),
                ..Default::default()
            };
            if let Some(left) = job.remaining() {
                run.timeout = run.timeout.min(left);
            }
            let mut check = || job.check().map_err(|_| Error::Cancelled);
            let runner = crate::routes::ObservedRunner::new(&self.runner, job);
            let output =
                run_formula_worker(&self.config, &runner, work_dir, &images, run, &mut check)
                    .map_err(|e| match e {
                        Error::Timeout(_) => Error::Deadline,
                        Error::Cancelled => job.check().err().unwrap_or(Error::Cancelled),
                        e @ (Error::Limit(_) | Error::Configuration(_)) => e,
                        other => Error::InvalidOutput(format!("equation worker: {other}")),
                    })?;
            job.check()?;
            predictions = output.predictions;
            response = output.response;
            let mut check = || job.check().map_err(|_| Error::Cancelled);
            if hash_file(&input.path, &mut check)? != input.source.sha256 {
                return Err(Error::InvalidOutput("worker changed staged input".into()));
            }
            for asset in &doc.assets {
                if hash_file(
                    &crate::bundle::relative_file(&input.output_dir, &asset.filename)?,
                    &mut check,
                )? != asset.sha256
                {
                    return Err(Error::InvalidOutput("worker changed image artifact".into()));
                }
            }
        }
        // Put the predictions into the document: each selected image block becomes an equation
        // block, or keeps its image with a diagnostic when recognition failed.
        let diagnostic_count = doc.diagnostics.len();
        let mut recognize = |block: &Block, _: &ExtractedAsset| -> Result<String> {
            let pred = predictions
                .get(&block.id)
                .ok_or_else(|| Error::Parse("worker result unavailable".into()))?;
            pred.clone().map_err(Error::Parse)
        };
        let result = recognize_image_equations(doc, &block_ids, &mut recognize, &limits)?;
        job.check()?;
        let markdown = result.to_markdown();
        let json = result.to_json()?;
        let worker = serde_json::to_vec_pretty(&response)?;
        let mut total = (markdown.len() as u64)
            .checked_add(json.len() as u64)
            .and_then(|n| n.checked_add(worker.len() as u64))
            .ok_or_else(|| Error::Limit("equation artifact bytes".into()))?;
        for asset in &result.document().assets {
            total = total
                .checked_add(asset.byte_length as u64)
                .ok_or_else(|| Error::Limit("equation artifact bytes".into()))?;
        }
        if total > job.policy().limits.artifact_bytes {
            return Err(Error::Limit("equation artifact bytes".into()));
        }
        // Replace only job-owned projection files; durable export is still create-new.
        let md_path = crate::bundle::relative_file(&input.output_dir, "document.md")?;
        let json_path = crate::bundle::relative_file(&input.output_dir, "document.json")?;
        fs::write(md_path, &markdown)?;
        fs::write(json_path, &json)?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(input.output_dir.join("equation-worker.json"))?
            .write_all(&worker)?;
        data.artifacts.push(PendingArtifact::new(
            "equation-worker.json",
            "application/json",
        ));
        data.text.clear();
        data.text.push(TextFragment {
            text: markdown,
            location: json!({"kind":"pdf_equations","document_artifact":"document.json"}),
        });
        data.payloads.clear();
        data = data.payload("omniattach/pdf-equations/0.1", &result)?;
        for diagnostic in result.document().diagnostics.iter().skip(diagnostic_count) {
            data.warn(&diagnostic.code, &diagnostic.message);
        }
        if detected {
            data.warn("PDF_EQUATIONS_DETECTED_SELECTION", "Native PNG/JPEG images only; images were selected by the layout detector of pdf-equations (standalone display images), completion unknown; no orientation correction");
        } else {
            data.warn("PDF_EQUATIONS_EXPLICIT_SELECTION", "Native PNG/JPEG images only; selection is explicit, completion unknown; no automatic detector or orientation correction");
        }
        job.check()?;
        Ok(data)
    }
}
