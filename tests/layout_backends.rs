// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Facade tests for the MinerU and Marker layout routes with a fake runner: relative
//! images survive export, permission and budgets apply, and several layout routes need
//! an explicit selection.
#![cfg(feature = "backends")]

use omniattach::*;
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
/// Markdown a fake layout tool writes: a heading, an image, a table and an equation.
const MD: &str = "# Title\n\n![figure](images/a.png)\n\n| col |\n| --- |\n| 1 |\n\n$$x^2$$\n";

/// A runner that writes fake MinerU or Marker output.
struct Fixture {
    /// Write Marker's layout instead of MinerU's.
    marker: bool,
    /// Number of runs.
    calls: AtomicUsize,
}

impl backends::Runner for Fixture {
    /// Writes a fixed Markdown file with an image where the real tool would.
    fn run(
        &self,
        spec: &backends::CommandSpec,
        options: &backends::RunOptions,
    ) -> omniattach::Result<backends::ProcessOutput> {
        assert!(!options.cancellation.is_cancelled());
        self.calls.fetch_add(1, Ordering::SeqCst);
        let root = if self.marker {
            spec.cwd.join("out/input")
        } else {
            spec.cwd.join("out")
        };
        fs::create_dir_all(root.join("images"))?;
        fs::write(root.join("document.md"), MD)?;
        fs::write(root.join("images/a.png"), b"png fixture")?;
        fs::write(root.join("content.json"), b"{\"blocks\":[] }")?;
        Ok(backends::ProcessOutput {
            stdout: Vec::new(),
            stderr: Vec::new(),
            elapsed: Duration::ZERO,
        })
    }
}

/// A temporary PDF input.
fn input() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("paper.pdf");
    fs::write(&path, b"%PDF-1.7\nfixture").unwrap();
    (dir, path)
}

/// Both layout routes export Markdown with working relative image links after the backend
/// bundle is gone.
#[test]
fn both_layout_backends_export_intact_relative_images_after_backend_bundle_drops() {
    for marker in [false, true] {
        let runner = Arc::new(Fixture {
            marker,
            calls: AtomicUsize::new(0),
        });
        let builder = OmniAttach::builder();
        let engine = if marker {
            builder
                .runner(runner.clone())
                .marker(backends::Marker::default())
        } else {
            builder
                .runner(runner.clone())
                .mineru(backends::MinerU::default())
        }
        .build()
        .unwrap();
        assert_eq!(runner.calls.load(Ordering::SeqCst), 0);
        let (_dir, path) = input();
        let id = if marker { "marker" } else { "mineru" };
        let bundle = engine
            .convert(
                &ConversionRequest::new(&path, Goal::Markdown).with_route(id),
                &Context::default().with_external(true),
            )
            .unwrap();
        assert_eq!(runner.calls.load(Ordering::SeqCst), 1);
        assert_eq!(bundle.plain_text(), MD);
        let payload = bundle.payload("omniattach/layout-package/1").unwrap();
        let main = payload["markdown_artifact"].as_str().unwrap().to_owned();
        assert!(main.starts_with("layout/result/"));
        assert_eq!(bundle.manifest().text[0].location["artifact"], main);
        assert!(
            bundle
                .manifest()
                .artifacts
                .iter()
                .all(|a| a.path.starts_with("layout/result/"))
        );
        assert_eq!(
            bundle.manifest().source.sha256,
            bundle.payload("omniattach-backends/0.1").unwrap()["source"]["sha256"]
                .as_str()
                .unwrap()
        );
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("export");
        bundle.export(&output).unwrap();
        drop(bundle);
        let md_path = output.join(&main);
        assert_eq!(fs::read_to_string(&md_path).unwrap(), MD);
        assert_eq!(
            fs::read(md_path.parent().unwrap().join("images/a.png")).unwrap(),
            b"png fixture"
        );
        assert!(md_path.parent().unwrap().join("content.json").is_file());
    }
}

/// Layout routes need external permission, take no request options and respect the budgets.
#[test]
fn requires_external_permission_rejects_request_options_and_honors_budgets() {
    let runner = Arc::new(Fixture {
        marker: true,
        calls: AtomicUsize::new(0),
    });
    let engine = OmniAttach::builder()
        .runner(runner.clone())
        .marker(backends::Marker::default())
        .build()
        .unwrap();
    let (_dir, path) = input();
    let request = ConversionRequest::new(&path, Goal::Markdown).with_route("marker");
    assert!(matches!(
        engine.convert(&request, &Context::default()),
        Err(Error::ExternalDisabled)
    ));
    let options = ConversionRequest::new(&path, Goal::Markdown)
        .with_route("marker")
        .with_options(serde_json::json!({"dehyphenate_max_tokens":6}));
    assert!(matches!(
        engine.convert(&options, &Context::default().with_external(true)),
        Err(Error::Configuration(_))
    ));
    assert_eq!(runner.calls.load(Ordering::SeqCst), 0);
    let mut context = Context::default().with_external(true);
    context.policy.limits.artifact_count = 1;
    assert!(engine.convert(&request, &context).is_err());
    let context = Context::default().with_external(true);
    context.cancellation.cancel();
    assert!(matches!(
        engine.convert(&request, &context),
        Err(Error::Cancelled)
    ));
}

/// With two layout routes the request must name one; the defaults add none.
#[test]
fn multiple_layout_routes_require_explicit_selection_and_defaults_do_not_add_them() {
    let engine = OmniAttach::builder().external_tools().build().unwrap();
    assert!(
        !engine
            .capabilities()
            .iter()
            .any(|r| r.id == "mineru" || r.id == "marker")
    );
    let runner = Arc::new(Fixture {
        marker: false,
        calls: AtomicUsize::new(0),
    });
    let engine = OmniAttach::builder()
        .runner(runner.clone())
        .mineru(backends::MinerU::default())
        .marker(backends::Marker::default())
        .build()
        .unwrap();
    let (_dir, path) = input();
    assert!(matches!(
        engine.plan(
            &ConversionRequest::new(&path, Goal::Markdown),
            &Context::default().with_external(true)
        ),
        Err(Error::AmbiguousRoute(_))
    ));
    assert_eq!(runner.calls.load(Ordering::SeqCst), 0);
}

/// The in-process documents route still works without external permission.
#[cfg(feature = "documents")]
#[test]
fn native_document_route_remains_available_without_external_permission() {
    let engine = OmniAttach::builder()
        .documents()
        .marker(backends::Marker::default())
        .build()
        .unwrap();
    let (_dir, path) = input();
    assert_eq!(
        engine
            .plan(
                &ConversionRequest::new(&path, Goal::Markdown),
                &Context::default()
            )
            .unwrap()
            .route
            .id,
        "documents"
    );
}
