// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! The `pdf-images` route: the in-process PDF image projection, which writes Markdown
//! with the embedded images as files. It is never chosen automatically; requests name it
//! explicitly.

use crate::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::Path,
};

impl OmniAttachBuilder {
    /// Adds the experimental `pdf-images` route for `Goal::Custom("pdf-images")`: Markdown with
    /// the PDF images exported as files. It does not change Extract or Markdown route selection.
    pub fn pdf_images(self) -> Self {
        self.register(
            Route::new("pdf-images", vec![Format::Pdf], vec![Goal::Custom("pdf-images".into())], ExecutionKind::InProcess)
                .with_description("Experimental native PDF text-run/image projection with relocatable Markdown and JPEG/JP2/PNG assets; no OCR or visual reading-order reconstruction"),
            PdfImageConverter,
        )
    }
}

/// Converts PDF files to Markdown with the images exported as files.
pub(crate) struct PdfImageConverter;

impl Converter for PdfImageConverter {
    /// Projects a PDF's text runs and images to Markdown with image files beside it. The only
    /// option is `limits`.
    fn convert(
        &self,
        input: &StagedInput,
        request: &ConversionRequest,
        job: &JobContext,
    ) -> Result<ConversionData> {
        job.check()?;
        let policy = &job.policy().limits;
        // The only option is `limits`; it may tighten the policy limits.
        let limits = match &request.options {
            serde_json::Value::Null => policy.clone(),
            serde_json::Value::Object(map) if map.keys().all(|k| k == "limits") => match map.get("limits") {
                Some(value) => policy.with_overrides(value)?,
                None => policy.clone(),
            },
            _ => return Err(Error::Configuration("pdf-images accepts only a limits option; OCR and dehyphenation do not apply to this experimental raw-run projection".into())),
        };
        if job.policy().limits.artifact_count < 2 {
            return Err(Error::Limit(
                "pdf-images requires two document artifacts plus image artifacts".into(),
            ));
        }
        // The parser may not unpack more than the export may hold; two artifacts are reserved
        // for document.json and document.md.
        let options = documents::Options {
            limits: crate::Limits {
                archive_bytes: limits.archive_bytes.min(job.policy().limits.artifact_bytes),
                archive_entries: limits
                    .archive_entries
                    .min(job.policy().limits.artifact_count.saturating_sub(2)),
                ..limits.clone()
            },
            progress: Some(job.step_observer()),
            ..Default::default()
        };
        let mut bytes = Vec::new();
        fs::File::open(&input.path)?
            .take(job.policy().limits.input_bytes.saturating_add(1))
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > options.limits.input_bytes {
            return Err(Error::Limit("PDF input bytes".into()));
        }
        job.check()?;
        let document = crate::documents::Pdf::new(&input.source.name, &bytes, &options)
            .document_with_images()?;
        job.check()?;
        let markdown = document.to_markdown();
        let json = document.to_json()?;
        // Check every image before writing anything: a safe unique name under `images/`, a
        // supported type, matching size and hash, and the count and byte limits in total.
        let mut total = (markdown.len() as u64)
            .checked_add(json.len() as u64)
            .ok_or_else(|| Error::Limit("PDF image artifact byte overflow".into()))?;
        let count = document
            .assets
            .len()
            .checked_add(2)
            .ok_or_else(|| Error::Limit("PDF image artifact count overflow".into()))?;
        if count > job.policy().limits.artifact_count {
            return Err(Error::Limit("PDF image artifact count".into()));
        }
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for asset in &document.assets {
            job.check()?;
            let leaf = asset.filename.strip_prefix("images/").ok_or_else(|| {
                Error::InvalidOutput("native PDF image must be under images/".into())
            })?;
            if leaf.is_empty()
                || leaf.starts_with('.')
                || !leaf
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                || !names.insert(asset.filename.as_str())
                || !ids.insert(asset.id.as_str())
            {
                return Err(Error::InvalidOutput(
                    "unsafe or duplicate native PDF image path/id".into(),
                ));
            }
            if !matches!(
                asset.media_type.as_str(),
                "image/jpeg" | "image/jp2" | "image/png"
            ) || asset.byte_length != asset.bytes.len()
                || asset.sha256 != format!("{:x}", Sha256::digest(&asset.bytes))
            {
                return Err(Error::InvalidOutput(
                    "invalid native PDF image metadata".into(),
                ));
            }
            total = total
                .checked_add(asset.bytes.len() as u64)
                .ok_or_else(|| Error::Limit("PDF image artifact byte overflow".into()))?;
        }
        if total > job.policy().limits.artifact_bytes {
            return Err(Error::Limit(
                "PDF image artifact bytes including JSON and Markdown".into(),
            ));
        }
        // Every image block must point to an exported asset, so no Markdown link breaks.
        for block in &document.blocks {
            if let documents::BlockKind::Image { asset_id } = &block.kind
                && !ids.contains(asset_id.as_str())
            {
                return Err(Error::InvalidOutput(
                    "native PDF image block has no exported asset".into(),
                ));
            }
        }
        // Write the images, then the JSON and Markdown documents; existing files are never
        // overwritten.
        let mut data = ConversionData::default().payload(&document.schema_version, &document)?;
        data.text.push(TextFragment {
            text: document.to_text(),
            location: serde_json::json!({"kind":"experimental_pdf_image_projection","document_artifact":"document.json","markdown_artifact":"document.md"}),
        });
        for asset in &document.assets {
            job.check()?;
            write_new(&input.output_dir.join(&asset.filename), &asset.bytes)?;
            data.artifacts.push(PendingArtifact::new(&asset.filename, &asset.media_type).located(
                serde_json::json!({"asset_id":asset.id,"sha256":asset.sha256,"source":asset.source}),
            ));
        }
        for (name, media, bytes) in [
            ("document.json", "application/json", json.as_bytes()),
            ("document.md", "text/markdown", markdown.as_bytes()),
        ] {
            job.check()?;
            write_new(&input.output_dir.join(name), bytes)?;
            data.artifacts.push(PendingArtifact::new(name, media));
        }
        for diagnostic in &document.diagnostics {
            data.warn(&diagnostic.code, &diagnostic.message);
        }
        job.check()?;
        Ok(data)
    }
}

/// Writes a new file (creating its folders); fails if it already exists.
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)?;
    Ok(())
}
