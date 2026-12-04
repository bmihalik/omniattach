// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Command-line tests: argument parsing, JSON output and errors, probe, xml-probe, request
//! building, export safety and cancellation.

use clap::Parser;
use omniattach::{Format, Goal};
use omniattach_cli::{Result, Runtime, args::*, dispatch, service::*};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Command as Process,
    sync::Mutex,
};

/// Parses a command line.
fn cli(args: &[&str]) -> Cli {
    Cli::try_parse_from(std::iter::once("omniattach").chain(args.iter().copied())).unwrap()
}

/// A temporary file `name` with `contents`.
fn file(name: &str, contents: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join(name);
    std::fs::write(&p, contents).unwrap();
    (d, p)
}

/// Runs the `omniattach` binary with `args`.
fn run(args: &[&str]) -> std::process::Output {
    Process::new(env!("CARGO_BIN_EXE_omniattach"))
        .args(args)
        .output()
        .unwrap()
}

/// Asserts success and returns the JSON printed on stdout.
fn parsed(output: &std::process::Output) -> Value {
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// Runs `xml-probe` on `xml` in process.
fn probe_xml(xml: &str) -> Result<omniattach_cli::xml::XmlReport> {
    let (_d, p) = file("data.xml", xml.as_bytes());
    let c = cli(&["xml-probe", p.to_str().unwrap()]);
    let Command::XmlProbe(args) = c.command else {
        unreachable!()
    };
    omniattach_cli::xml::xml_probe(&args, &Runtime::default())
}

/// An engine that records the requests it gets.
#[derive(Default)]
struct RecordingEngine {
    /// The requests received.
    requests: Mutex<Vec<EngineRequest>>,
}

impl Engine for RecordingEngine {
    /// A fixed route list.
    fn capabilities(&self) -> Result<Value> {
        Ok(json!({"routes":[{"id":"test-transport-only"}]}))
    }

    /// Records the request and echoes its goal and route.
    fn plan(&self, request: &EngineRequest) -> Result<Value> {
        self.requests.lock().unwrap().push(request.clone());
        Ok(json!({"goal":request.goal,"route":request.route}))
    }

    /// Records the request and writes an empty manifest into the output directory.
    fn convert(
        &self,
        request: &EngineRequest,
        output: &Path,
        _: ProgressMode,
    ) -> Result<ConversionOutcome> {
        self.requests.lock().unwrap().push(request.clone());
        std::fs::create_dir(output)?;
        let manifest = json!({"source":"transport-test","artifacts":[]});
        std::fs::write(output.join("manifest.json"), serde_json::to_vec(&manifest)?)?;
        Ok(ConversionOutcome {
            manifest,
            text: "preserved text".into(),
        })
    }
}

/// Every subcommand parses.
#[test]
fn parser_accepts_all_subcommands() {
    for args in [
        vec!["capabilities"],
        vec!["probe", "a.pdf"],
        vec!["xml-probe", "a.xml"],
        vec!["plan", "a.txt"],
        vec!["convert", "a.txt", "--output", "new-out"],
    ] {
        assert!(Cli::try_parse_from(std::iter::once("omniattach").chain(args)).is_ok());
    }
}

/// `convert` needs `--output`.
#[test]
fn parser_enforces_new_output_argument() {
    assert!(Cli::try_parse_from(["omniattach", "convert", "input.txt"]).is_err());
}

/// `--help` prints readable text and exits 0.
#[test]
fn help_is_human_readable_and_successful() {
    let o = run(&["--help"]);
    assert!(o.status.success());
    assert!(String::from_utf8(o.stdout).unwrap().contains("xml-probe"));
    assert!(o.stderr.is_empty());
}

/// `--version` exits 0.
#[test]
fn version_is_successful() {
    let o = run(&["--version"]);
    assert!(o.status.success());
    assert!(
        String::from_utf8(o.stdout)
            .unwrap()
            .contains(env!("CARGO_PKG_VERSION"))
    );
}

/// Parse errors are JSON on stderr, with nothing on stdout.
#[test]
fn parser_errors_are_json_on_stderr_only() {
    let o = run(&["--not-an-option"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(o.stdout.is_empty());
    let e: Value = serde_json::from_slice(&o.stderr).unwrap();
    assert_eq!(e["error"]["code"], "INVALID_ARGUMENT");
}

/// `capabilities` prints one compact JSON line.
#[test]
fn capabilities_are_compact_json_without_progress_noise() {
    let o = run(&["capabilities"]);
    let v = parsed(&o);
    assert_eq!(v["schema"], "omniattach-cli/capabilities/0.1");
    assert_eq!(v["health_checked"], false);
    assert!(o.stderr.is_empty());
    assert_eq!(o.stdout.iter().filter(|b| **b == b'\n').count(), 1);
}

/// `--pretty` also works after the subcommand.
#[test]
fn pretty_flag_works_after_subcommand() {
    let o = run(&["capabilities", "--pretty"]);
    parsed(&o);
    assert!(o.stdout.iter().filter(|b| **b == b'\n').count() > 1);
}

/// `probe` trusts the file signature over the extension.
#[test]
fn probe_signature_overrides_extension() {
    let (_d, p) = file("wrong.txt", b"%PDF-1.4");
    let v = parsed(&run(&["probe", p.to_str().unwrap()]));
    assert_eq!(v["detection"]["format"], "pdf");
    assert_eq!(v["detection"]["basis"], "signature");
    assert_eq!(v["detection"]["warnings"].as_array().unwrap().len(), 1);
}

/// For ZIP files the extension is reported as a hint only.
#[test]
fn probe_zip_family_is_explicitly_extension_hint() {
    let (_d, p) = file("file.docx", b"PK\x03\x04");
    let v = parsed(&run(&["probe", p.to_str().unwrap()]));
    assert_eq!(v["detection"]["format"], "docx");
    assert_eq!(v["detection"]["basis"], "extension");
    assert_eq!(v["conversion_support_checked"], false);
}

/// Unknown content is not assumed to be text.
#[test]
fn probe_unknown_is_not_assumed_text() {
    let (_d, p) = file("file.bin", b"plain text");
    let v = parsed(&run(&["probe", p.to_str().unwrap()]));
    assert_eq!(v["detection"]["format"], "unknown");
}

/// Size caps and missing files have stable exit codes.
#[test]
fn probe_caps_and_missing_files_have_stable_exit_codes() {
    let (_d, p) = file("a.txt", b"123");
    let o = run(&["probe", p.to_str().unwrap(), "--max-input-bytes", "2"]);
    assert_eq!(o.status.code(), Some(6));
    assert_eq!(
        serde_json::from_slice::<Value>(&o.stderr).unwrap()["error"]["code"],
        "LIMIT_EXCEEDED"
    );
    let o = run(&["probe", "/nonexistent/omniattach/input"]);
    assert_eq!(o.status.code(), Some(3));
    assert!(o.stdout.is_empty());
}

/// A directory cannot be probed.
#[test]
fn probe_directory_is_rejected() {
    let d = tempfile::tempdir().unwrap();
    let o = run(&["probe", d.path().to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(3));
}

/// Paths with spaces and Unicode are passed as arguments, not through a shell.
#[test]
fn whitespace_unicode_paths_are_passed_as_arguments_not_shell() {
    let (_d, p) = file("árvíz $(echo nope).txt", b"ok");
    let v = parsed(&run(&["probe", p.to_str().unwrap()]));
    assert_eq!(v["bytes"], 2);
}

/// Repeated children are counted per parent.
#[test]
fn xml_counts_repeated_children_per_parent() {
    let r = probe_xml("<root><group><item/><item/></group><group><item/></group></root>").unwrap();
    let item = r
        .paths
        .iter()
        .find(|p| p.elements.last().unwrap().local == "item")
        .unwrap();
    assert_eq!(item.occurrences, 3);
    assert_eq!(item.max_occurrences_per_parent, 2);
    assert_eq!(r.elements, 6);
    assert_eq!(r.max_depth, 3);
}

/// Prefixes for the same namespace give one path, and the default namespace does not apply to
/// attributes.
#[test]
fn xml_prefix_aliases_share_expanded_path_and_default_does_not_apply_to_attribute() {
    let r = probe_xml("<r xmlns='urn:r' xmlns:a='urn:item' xmlns:b='urn:item'><a:item key='x' a:key='y'/><b:item/></r>").unwrap();
    let item = r
        .paths
        .iter()
        .find(|p| p.elements.last().unwrap().local == "item")
        .unwrap();
    assert_eq!(item.occurrences, 2);
    assert_eq!(item.elements[0].namespace.as_deref(), Some("urn:r"));
    assert_eq!(item.elements[1].namespace.as_deref(), Some("urn:item"));
    assert!(
        item.attributes
            .iter()
            .any(|a| a.name.namespace.is_none() && a.name.local == "key")
    );
    assert!(
        item.attributes
            .iter()
            .any(|a| a.name.namespace.as_deref() == Some("urn:item") && a.name.local == "key")
    );
}

/// Rebinding a prefix to another namespace gives separate paths.
#[test]
fn xml_namespace_rebinding_produces_distinct_paths() {
    let r = probe_xml("<r xmlns:p='one'><p:x/><g xmlns:p='two'><p:x/></g></r>").unwrap();
    let xs: Vec<_> = r
        .paths
        .iter()
        .filter(|p| p.elements.last().unwrap().local == "x")
        .collect();
    assert_eq!(xs.len(), 2);
    assert_ne!(
        xs[0].elements.last().unwrap().namespace,
        xs[1].elements.last().unwrap().namespace
    );
}

/// The report never contains text or attribute values.
#[test]
fn xml_probe_never_includes_text_or_attribute_values() {
    let r = probe_xml("<r secret='private-attribute-value'>private-text-value<a><![CDATA[private-cdata-value]]></a></r>").unwrap();
    let json = serde_json::to_string(&r).unwrap();
    for s in [
        "private-attribute-value",
        "private-text-value",
        "private-cdata-value",
    ] {
        assert!(!json.contains(s));
    }
}

/// Predefined and numeric entities are accepted.
#[test]
fn xml_predefined_and_numeric_entities_are_accepted() {
    assert!(probe_xml("<r a='a &amp; b'>&lt; &#65; &#x42;</r>").is_ok());
}

/// DTDs and custom or external entities are rejected.
#[test]
fn xml_dtd_custom_and_external_entities_are_rejected() {
    for s in [
        "<!DOCTYPE r [<!ENTITY x SYSTEM 'file:///etc/passwd'>]><r>&x;</r>",
        "<!DOCTYPE r><r/>",
        "<r>&unknown;</r>",
        "<r a='&unknown;'/>",
    ] {
        assert!(probe_xml(s).is_err(), "{s}");
    }
}

/// Malformed and truncated XML fails.
#[test]
fn xml_malformed_and_incomplete_documents_fail() {
    for s in [
        "",
        "<a>",
        "<a></b>",
        "<a/><b/>",
        "before<a/>",
        "<a/>after",
        "<a q='1' q='2'/>",
        "<a><![CDATA[x]]>",
        "<p:r/>",
    ] {
        assert!(probe_xml(s).is_err(), "{s}");
    }
}

/// The same attribute twice fails, even under different prefixes.
#[test]
fn xml_duplicate_expanded_attributes_fail_even_with_different_prefixes() {
    assert!(probe_xml("<r xmlns:a='u' xmlns:b='u' a:x='1' b:x='2'/>").is_err());
}

/// A UTF-8 BOM and an XML declaration are fine.
#[test]
fn xml_utf8_bom_and_declaration_are_supported() {
    assert!(probe_xml("\u{feff}<?xml version='1.0' encoding='UTF-8'?><r>árvíz</r>").is_ok());
}

/// Other encodings and XML versions are rejected.
#[test]
fn xml_other_encoding_or_version_is_explicitly_rejected() {
    for s in [
        "<?xml version='1.0' encoding='UTF-16'?><r/>",
        "<?xml version='1.1'?><r/>",
        "<r/><?xml version='1.0'?>",
    ] {
        assert!(probe_xml(s).is_err());
    }
}

/// Depth and path budgets fail instead of cutting the report short.
#[test]
fn xml_budgets_fail_instead_of_silently_truncating() {
    let (_d, p) = file("a.xml", b"<r><a x='1' y='2'/><b/></r>");
    for (name, value) in [
        ("--max-input-bytes", "2"),
        ("--max-depth", "1"),
        ("--max-paths", "1"),
        ("--max-attributes", "1"),
    ] {
        let o = run(&["xml-probe", p.to_str().unwrap(), name, value]);
        assert_eq!(
            o.status.code(),
            Some(6),
            "{name}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(o.stdout.is_empty());
    }
}

/// A zero timeout fails at once; it does not mean unlimited.
#[test]
fn xml_zero_timeout_is_immediate_not_unlimited() {
    let (_d, p) = file("a.xml", b"<r/>");
    let o = run(&["xml-probe", p.to_str().unwrap(), "--timeout-ms", "0"]);
    assert_eq!(o.status.code(), Some(124));
}

/// A cancelled runtime stops before reading.
#[test]
fn cancelled_library_runtime_stops_before_inspection() {
    let r = Runtime::default();
    r.cancel();
    let mut out = Vec::new();
    let e = dispatch(&cli(&["capabilities"]), &InspectionOnlyEngine, &r, &mut out).unwrap_err();
    assert_eq!(e.exit, 130);
    assert!(out.is_empty());
}

/// Cancelling calls the runtime callback.
#[test]
fn runtime_callbacks_are_called_on_cancel() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let flag = Arc::new(AtomicBool::new(false));
    let t = flag.clone();
    let r = Runtime::with_cancel_callback(move || t.store(true, Ordering::SeqCst));
    r.cancel();
    assert!(flag.load(Ordering::SeqCst));
    assert!(r.is_cancelled());
}

/// Goals, formats and options are checked before the engine is called.
#[test]
fn goals_formats_and_options_are_checked_before_engine() {
    let engine = RecordingEngine::default();
    for args in [
        vec!["plan", "a.txt", "--goal", "bogus"],
        vec!["plan", "a.txt", "--format", "bogus"],
        vec!["plan", "a.txt", "--options-json", "[]"],
        vec!["plan", "a.txt", "--options-json", "{"],
        vec!["plan", "a.txt", "--route", ""],
    ] {
        assert!(dispatch(&cli(&args), &engine, &Runtime::default(), &mut Vec::new()).is_err());
    }
    assert!(engine.requests.lock().unwrap().is_empty());
}

/// Options and policy values reach the engine unchanged.
#[test]
fn request_options_and_policy_are_forwarded_unchanged() {
    let engine = RecordingEngine::default();
    let c = cli(&[
        "plan",
        "a.xml",
        "--goal",
        "tables",
        "--format",
        "xml",
        "--route",
        "explicit",
        "--options-json",
        "{\"rows\":\"item\"}",
        "--allow-external",
        "--max-input-bytes",
        "123",
        "--max-export-bytes",
        "456",
        "--max-export-files",
        "7",
        "--timeout-ms",
        "900",
        "--scratch-parent",
        "/tmp",
    ]);
    let mut out = Vec::new();
    dispatch(&c, &engine, &Runtime::default(), &mut out).unwrap();
    let v = engine.requests.lock().unwrap();
    let r = &v[0];
    assert_eq!(r.goal, Goal::Tables);
    assert_eq!(r.format, Some(Format::Xml));
    assert_eq!(r.options, json!({"rows":"item"}));
    assert!(r.allow_external);
    assert_eq!(r.input_bytes, 123);
    assert_eq!(r.artifact_bytes, 456);
    assert_eq!(r.artifact_count, 7);
    assert_eq!(r.timeout_ms, Some(900));
    assert_eq!(r.scratch_parent, Some(PathBuf::from("/tmp")));
}

/// `--options-file` is size-limited and parsed as JSON.
#[test]
fn options_file_is_bounded_and_parsed() {
    let (_d, p) = file("opts.json", br#"{"mode":"x"}"#);
    let c = cli(&["plan", "a.txt", "--options-file", p.to_str().unwrap()]);
    let engine = RecordingEngine::default();
    dispatch(&c, &engine, &Runtime::default(), &mut Vec::new()).unwrap();
    assert_eq!(
        engine.requests.lock().unwrap()[0].options,
        json!({"mode":"x"})
    );
}

/// `--options-json` and `--options-file` cannot be combined.
#[test]
fn options_sources_are_mutually_exclusive() {
    assert!(
        Cli::try_parse_from([
            "omniattach",
            "plan",
            "a.txt",
            "--options-json",
            "{}",
            "--options-file",
            "x"
        ])
        .is_err()
    );
}

/// `custom:` goal names are kept as given.
#[test]
fn custom_goal_names_are_preserved() {
    let engine = RecordingEngine::default();
    let c = cli(&[
        "plan",
        "x.bin",
        "--goal",
        "custom:my-analysis",
        "--format",
        "image",
    ]);
    dispatch(&c, &engine, &Runtime::default(), &mut Vec::new()).unwrap();
    assert_eq!(
        engine.requests.lock().unwrap()[0].goal,
        Goal::Custom("my-analysis".into())
    );
}

/// `custom:` without a name is rejected.
#[test]
fn empty_custom_goal_is_rejected() {
    assert!(parse_goal("custom:").is_err());
}

/// The result names the real export path and includes the manifest.
#[test]
fn durable_export_result_has_actual_export_path_and_embedded_manifest() {
    let (_d, p) = file("a.txt", b"hi");
    let output = p.parent().unwrap().join("result");
    let c = cli(&[
        "convert",
        p.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
    ]);
    let mut stdout = Vec::new();
    dispatch(
        &c,
        &RecordingEngine::default(),
        &Runtime::default(),
        &mut stdout,
    )
    .unwrap();
    let v: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(v["schema"], "omniattach-cli/result/0.1");
    assert_eq!(v["output_dir"], output.to_str().unwrap());
    assert!(output.join("manifest.json").is_file());
    assert_eq!(v["manifest"]["source"], "transport-test");
}

/// Text and silent stdout modes still export.
#[test]
fn stdout_text_and_none_modes_do_not_skip_durable_export() {
    for mode in ["text", "none"] {
        let (_d, p) = file("a.txt", b"hi");
        let output = p.parent().unwrap().join("out");
        let c = cli(&[
            "convert",
            p.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
            "--stdout",
            mode,
        ]);
        let mut stdout = Vec::new();
        dispatch(
            &c,
            &RecordingEngine::default(),
            &Runtime::default(),
            &mut stdout,
        )
        .unwrap();
        assert_eq!(
            stdout,
            if mode == "text" {
                b"preserved text".to_vec()
            } else {
                vec![]
            }
        );
        assert!(output.join("manifest.json").is_file());
    }
}

/// An existing output directory is never overwritten.
#[test]
fn existing_destination_is_never_overwritten() {
    let (_d, p) = file("a.txt", b"hi");
    let engine = RecordingEngine::default();
    let c = cli(&[
        "convert",
        p.to_str().unwrap(),
        "--output",
        p.parent().unwrap().to_str().unwrap(),
    ]);
    let e = dispatch(&c, &engine, &Runtime::default(), &mut Vec::new()).unwrap_err();
    assert_eq!(e.exit, 2);
    assert!(engine.requests.lock().unwrap().is_empty());
}

/// A missing parent directory is not created.
#[test]
fn nonexistent_export_parent_is_not_created_implicitly() {
    let (_d, p) = file("a.txt", b"hi");
    let output = p.parent().unwrap().join("absent/new");
    let c = cli(&[
        "convert",
        p.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
    ]);
    assert!(
        dispatch(
            &c,
            &RecordingEngine::default(),
            &Runtime::default(),
            &mut Vec::new()
        )
        .is_err()
    );
    assert!(!output.parent().unwrap().exists());
}

/// The whisper flags are checked.
#[test]
fn whisper_configuration_is_explicitly_validated() {
    for args in [
        vec!["capabilities", "--whisper-model", "model.bin"],
        vec!["capabilities", "--language", "hu"],
    ] {
        let c = cli(&args);
        assert!(EngineConfig::from_cli(&c).is_err());
    }
    let c = cli(&[
        "capabilities",
        "--external-backends",
        "--whisper-model",
        "model.bin",
        "--language",
        "hu",
    ]);
    assert_eq!(EngineConfig::from_cli(&c).unwrap().language, "hu");
}

/// `--whisper-hub` needs external backends, excludes `--whisper-model`, rejects unknown names
/// and, with the models feature, reports a model missing from the cache with exit code 8.
#[test]
fn whisper_hub_is_validated_and_never_downloads() {
    assert!(EngineConfig::from_cli(&cli(&["capabilities", "--whisper-hub", "base"])).is_err());
    assert!(
        Cli::try_parse_from([
            "omniattach",
            "--external-backends",
            "--whisper-model",
            "m.bin",
            "--whisper-hub",
            "base",
            "capabilities",
        ])
        .is_err()
    );
    assert!(Cli::try_parse_from(["omniattach", "--hub-cache", "/tmp", "capabilities"]).is_err());
    let cache = tempfile::tempdir().unwrap();
    let error = EngineConfig::from_cli(&cli(&[
        "capabilities",
        "--external-backends",
        "--whisper-hub",
        "base",
        "--hub-cache",
        cache.path().to_str().unwrap(),
    ]))
    .unwrap_err();
    if cfg!(feature = "models") {
        assert_eq!((error.code, error.exit), ("MODEL_UNAVAILABLE", 8));
        assert!(
            error.message.contains("--whisper base --download"),
            "{}",
            error.message
        );
        // Nothing was written to the cache.
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);
        let unknown = EngineConfig::from_cli(&cli(&[
            "capabilities",
            "--external-backends",
            "--whisper-hub",
            "huge",
        ]))
        .unwrap_err();
        assert_eq!(unknown.exit, 2);
    } else {
        assert_eq!((error.code, error.exit), ("UNSUPPORTED", 4));
    }
}

/// A broken stdout is an error, not a panic.
#[test]
fn broken_output_writer_is_reported_not_panicked() {
    /// An engine whose calls always fail.
    struct Broken;

    impl Write for Broken {
        /// Always fails with a broken pipe.
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }

        /// Nothing to flush.
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    assert!(
        dispatch(
            &cli(&["capabilities"]),
            &InspectionOnlyEngine,
            &Runtime::default(),
            &mut Broken
        )
        .is_err()
    );
}

/// Control characters and illegal character references fail.
#[test]
fn xml_control_characters_and_illegal_character_references_fail() {
    for s in ["<r>\u{1}</r>", "<r>&#0;</r>", "<r a='&#1;'/>"] {
        assert!(probe_xml(s).is_err(), "{s:?}");
    }
}

/// Comments and processing instructions are ignored.
#[test]
fn xml_comments_and_processing_instructions_are_ignored() {
    let r = probe_xml(
        "<?xml version='1.0'?><!-- lead --><r><?task value?><!--ok--><a/></r><!-- tail -->",
    )
    .unwrap();
    assert_eq!(r.elements, 2);
}

/// A malformed comment is rejected.
#[test]
fn invalid_comment_is_rejected() {
    assert!(probe_xml("<r><!-- a--b --></r>").is_err());
}

/// The binary prints a complete, parseable report.
#[test]
fn xml_compact_subprocess_result_is_parseable_and_complete() {
    let (_d, p) = file("a.xml", b"<root><item/><item/></root>");
    let o = run(&["xml-probe", p.to_str().unwrap()]);
    let v = parsed(&o);
    assert_eq!(v["elements"], 3);
    assert!(o.stderr.is_empty());
    assert_eq!(o.stdout.iter().filter(|b| **b == b'\n').count(), 1);
}

/// Oversized options are rejected before the engine runs.
#[test]
fn oversized_options_are_rejected_before_engine() {
    let (_d, p) = file("large.json", &vec![b' '; 1048577]);
    let c = cli(&["plan", "a.txt", "--options-file", p.to_str().unwrap()]);
    let e = make_request(match &c.command {
        Command::Plan(p) => &p.request,
        _ => unreachable!(),
    })
    .unwrap_err();
    assert_eq!(e.exit, 6);
}

/// An engine failure prints no success JSON.
#[test]
fn engine_failure_does_not_print_a_success_record() {
    /// An engine whose conversion always fails.
    struct Failure;

    impl Engine for Failure {
        /// Always fails.
        fn capabilities(&self) -> Result<Value> {
            Err(omniattach_cli::CliError::new("TEST_FAILURE", "expected", 1))
        }

        /// Never called in this test.
        fn plan(&self, _: &EngineRequest) -> Result<Value> {
            unreachable!()
        }

        /// Never called in this test.
        fn convert(
            &self,
            _: &EngineRequest,
            _: &Path,
            _: ProgressMode,
        ) -> Result<ConversionOutcome> {
            unreachable!()
        }
    }
    let mut out = Vec::new();
    assert!(
        dispatch(
            &cli(&["capabilities"]),
            &Failure,
            &Runtime::default(),
            &mut out
        )
        .is_err()
    );
    assert!(out.is_empty());
}

/// A dangling symlink as output is neither followed nor replaced.
#[cfg(unix)]
#[test]
fn dangling_output_symlink_is_not_followed_or_overwritten() {
    let (_d, p) = file("a.txt", b"Hi");
    let output = p.parent().unwrap().join("out");
    std::os::unix::fs::symlink("missing-target", &output).unwrap();
    let c = cli(&[
        "convert",
        p.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
    ]);
    assert!(
        dispatch(
            &c,
            &RecordingEngine::default(),
            &Runtime::default(),
            &mut Vec::new()
        )
        .is_err()
    );
    assert!(
        std::fs::symlink_metadata(output)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

/// Cancellation before `xml-probe` exits with 130.
#[test]
fn cancellation_before_xml_probe_returns_130() {
    let (_d, p) = file("a.xml", b"<r/>");
    let c = cli(&["xml-probe", p.to_str().unwrap()]);
    let runtime = Runtime::default();
    runtime.cancel();
    let Command::XmlProbe(args) = c.command else {
        unreachable!()
    };
    assert_eq!(
        omniattach_cli::xml::xml_probe(&args, &runtime)
            .unwrap_err()
            .exit,
        130
    );
}

/// Extension case and the JSON Lines aliases give the same format.
#[test]
fn extension_case_and_json_lines_aliases_are_consistent() {
    assert_eq!(Format::from_extension(".PDF"), Format::Pdf);
    assert_eq!(Format::from_extension("ndjson"), Format::JsonLines);
    assert_eq!(parse_format("json-lines").unwrap(), Format::JsonLines);
    assert_eq!(parse_format("json_lines").unwrap(), Format::JsonLines);
}

/// Zero XML limits are usage errors.
#[test]
fn xml_zero_limits_are_usage_errors() {
    let (_d, p) = file("a.xml", b"<r/>");
    for option in ["--max-depth", "--max-paths"] {
        let o = run(&["xml-probe", p.to_str().unwrap(), option, "0"]);
        assert_eq!(o.status.code(), Some(2));
    }
}
