// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Page OCR for scanned PDFs: renders a page with pdftoppm and reads its words with Tesseract
//! (TSV output with boxes and confidence).

use crate::backends::{BackendContext, Error, Result, TextUnit, Tool, parse_tesseract_tsv};
use std::path::Path;

/// OCR for PDF pages: each page is rendered to an image and read by Tesseract.
#[derive(Debug, Clone)]
pub struct PdfPageOcr {
    /// The program that renders pages to images.
    pub rasterizer: Tool,
    /// The Tesseract program.
    pub tesseract: Tool,
    /// Tesseract language code, such as `eng`.
    pub language: String,
    /// Resolution of the rendered pages.
    pub dpi: u32,
}

impl Default for PdfPageOcr {
    /// pdftoppm and tesseract from PATH, English, 300 DPI.
    fn default() -> Self {
        Self {
            rasterizer: Tool::new("pdftoppm"),
            tesseract: Tool::new("tesseract"),
            language: "eng".into(),
            dpi: 300,
        }
    }
}

impl PdfPageOcr {
    /// Sets the Tesseract language code (for example `eng` or `deu+eng`).
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }

    /// Sets the rendering resolution in dots per inch.
    pub fn with_dpi(mut self, dpi: u32) -> Self {
        self.dpi = dpi;
        self
    }

    /// Renders one PDF page (one-based) and returns word-level OCR units with bounding boxes and native confidence.
    pub fn recognize_page_words(
        &self,
        source: &Path,
        page: u32,
        ctx: &BackendContext<'_>,
    ) -> Result<Vec<TextUnit>> {
        self.validate()?;
        let scratch = tempfile::tempdir()?;
        let prefix = scratch.path().join("page");
        let render = self
            .rasterizer
            .command(scratch.path())
            .args([
                "-r",
                &self.dpi.to_string(),
                "-f",
                &page.to_string(),
                "-l",
                &page.to_string(),
                "-singlefile",
                "-png",
            ])
            .arg(source.as_os_str())
            .arg(prefix.as_os_str());
        ctx.runner.run(&render, &ctx.run_options)?;
        let image = scratch.path().join("page.png");
        if !image.is_file() {
            return Err(Error::InvalidOutput(
                "pdftoppm produced no page image".into(),
            ));
        }
        let ocr = self
            .tesseract
            .command(scratch.path())
            .arg(image.as_os_str())
            .args(["stdout", "-l", &self.language, "tsv"]);
        let output = ctx.runner.run(&ocr, &ctx.run_options)?;
        let mut words = parse_tesseract_tsv(output.stdout_text()?)?;
        for word in &mut words {
            word.location.page = Some(page);
        }
        Ok(words)
    }

    /// Renders one PDF page (one-based) as a binary 8-bit grayscale PGM.
    pub fn render_page_gray(
        &self,
        source: &Path,
        page: u32,
        ctx: &BackendContext<'_>,
    ) -> Result<Vec<u8>> {
        self.validate()?;
        let scratch = tempfile::tempdir()?;
        let prefix = scratch.path().join("page");
        let render = self
            .rasterizer
            .command(scratch.path())
            .args([
                "-r",
                &self.dpi.to_string(),
                "-f",
                &page.to_string(),
                "-l",
                &page.to_string(),
                "-singlefile",
                "-gray",
            ])
            .arg(source.as_os_str())
            .arg(prefix.as_os_str());
        ctx.runner.run(&render, &ctx.run_options)?;
        let image = scratch.path().join("page.pgm");
        if !image.is_file() {
            return Err(Error::InvalidOutput(
                "pdftoppm produced no page image".into(),
            ));
        }
        Ok(std::fs::read(&image)?)
    }

    /// OCRs an in-memory image (any format Tesseract reads, e.g. PGM) and
    /// returns word-level units with boxes in that image's pixels.
    pub fn recognize_image_words(
        &self,
        image: &[u8],
        ctx: &BackendContext<'_>,
    ) -> Result<Vec<TextUnit>> {
        self.validate()?;
        let scratch = tempfile::tempdir()?;
        let path = scratch.path().join("image.pgm");
        std::fs::write(&path, image)?;
        let ocr = self
            .tesseract
            .command(scratch.path())
            .arg(path.as_os_str())
            .args(["stdout", "-l", &self.language, "tsv"]);
        let output = ctx.runner.run(&ocr, &ctx.run_options)?;
        parse_tesseract_tsv(output.stdout_text()?)
    }

    /// Checks the DPI range (72..=1200) and the language code.
    fn validate(&self) -> Result<()> {
        if !(72..=1200).contains(&self.dpi) {
            return Err(Error::Configuration(
                "PDF OCR DPI must be in 72..=1200".into(),
            ));
        }
        if self.language.trim().is_empty() {
            return Err(Error::Configuration(
                "PDF OCR language must be nonempty".into(),
            ));
        }
        Ok(())
    }

    /// Renders one PDF page (one-based) and returns recognized plain text joined from TSV words. Empty text means no words were found.
    pub fn recognize_page(
        &self,
        source: &Path,
        page: u32,
        ctx: &BackendContext<'_>,
    ) -> Result<String> {
        let words = self.recognize_page_words(source, page, ctx)?;
        Ok(words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backends::{CommandSpec, ProcessOutput, RunOptions, Runner};
    use std::{path::PathBuf, time::Duration};

    /// A small Tesseract TSV answer with two words on one line.
    const SAMPLE_TSV: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
5\t1\t1\t1\t1\t1\t10\t20\t30\t40\t95.5\tScanned\n\
5\t1\t1\t1\t1\t2\t50\t20\t35\t40\t92.0\twords\n";

    /// A runner that records the commands and writes fake output.
    struct FakeRunner {
        /// The arguments of every command run.
        calls: std::sync::Mutex<Vec<Vec<String>>>,
    }

    impl Runner for FakeRunner {
        /// Records the call and returns a canned image for pdftoppm or TSV for tesseract.
        fn run(&self, spec: &CommandSpec, _: &RunOptions) -> Result<ProcessOutput> {
            let program = spec
                .program
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let args: Vec<String> = spec
                .args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            self.calls.lock().unwrap().push(
                std::iter::once(program.clone())
                    .chain(args.clone())
                    .collect(),
            );
            let stdout = match program.as_str() {
                "pdftoppm" => {
                    std::fs::write(spec.cwd.join("page.png"), b"png")?;
                    std::fs::write(spec.cwd.join("page.pgm"), b"P5 1 1 255 \xff")?;
                    Vec::new()
                }
                "tesseract" => SAMPLE_TSV.as_bytes().to_vec(),
                other => panic!("unexpected program {other}"),
            };
            Ok(ProcessOutput {
                stdout,
                stderr: Vec::new(),
                elapsed: Duration::ZERO,
            })
        }
    }

    /// The page is rendered first, then OCR runs on the rendered image.
    #[test]
    fn renders_requested_page_then_runs_tesseract() {
        let runner = FakeRunner {
            calls: std::sync::Mutex::new(Vec::new()),
        };
        let ctx = BackendContext::new(&runner);
        let words = PdfPageOcr::default()
            .with_language("hun+eng")
            .with_dpi(200)
            .recognize_page_words(&PathBuf::from("scan.pdf"), 3, &ctx)
            .unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Scanned");
        assert_eq!(words[0].location.page, Some(3));
        assert_eq!(words[0].confidence, Some(95.5));
        assert!(words[0].location.bbox.is_some());
        assert_eq!(words[1].text, "words");
        let calls = runner.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0][0], "pdftoppm");
        assert!(calls[0].windows(2).any(|w| w == ["-r", "200"]));
        assert!(calls[0].windows(2).any(|w| w == ["-f", "3"]));
        assert!(calls[0].windows(2).any(|w| w == ["-l", "3"]));
        assert_eq!(calls[1][0], "tesseract");
        assert!(calls[1].contains(&"stdout".to_string()));
        assert!(calls[1].contains(&"tsv".to_string()));
        assert!(calls[1].windows(2).any(|w| w == ["-l", "hun+eng"]));
    }

    /// Gray rendering and OCR of in-memory image bytes work as separate steps.
    #[test]
    fn renders_gray_page_and_recognizes_image_bytes() {
        let runner = FakeRunner {
            calls: std::sync::Mutex::new(Vec::new()),
        };
        let ctx = BackendContext::new(&runner);
        let ocr = PdfPageOcr::default();
        let pgm = ocr
            .render_page_gray(&PathBuf::from("scan.pdf"), 2, &ctx)
            .unwrap();
        assert!(pgm.starts_with(b"P5"));
        let words = ocr.recognize_image_words(&pgm, &ctx).unwrap();
        assert_eq!(words.len(), 2);
        let calls = runner.calls.lock().unwrap();
        assert!(calls[0].contains(&"-gray".to_string()));
        assert!(calls[1][1].ends_with("image.pgm"));
    }

    /// Out-of-range DPI and empty languages are configuration errors.
    #[test]
    fn rejects_invalid_dpi_or_empty_language() {
        let runner = FakeRunner {
            calls: std::sync::Mutex::new(Vec::new()),
        };
        let ctx = BackendContext::new(&runner);
        assert!(
            PdfPageOcr::default()
                .with_dpi(10)
                .recognize_page(&PathBuf::from("scan.pdf"), 1, &ctx)
                .is_err()
        );
        assert!(
            PdfPageOcr::default()
                .with_language("  ")
                .recognize_page(&PathBuf::from("scan.pdf"), 1, &ctx)
                .is_err()
        );
    }
}
