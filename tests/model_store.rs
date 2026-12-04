// SPDX-FileCopyrightText: 2026 Bela Istvan MIHALIK
// SPDX-License-Identifier: Apache-2.0

//! Tests for the Hugging Face model store: offline use of the cache, validation, corruption and
//! limits.
#![cfg(feature = "models")]

use hf_hub::{Cache, Repo, RepoType};
use omniattach::{Error, model_store::*};
use sha2::{Digest, Sha256};
use std::fs;

/// A one-file model specification.
fn spec() -> HubModelSpec {
    HubModelSpec {
        repo_id: "test/model".into(),
        revision: "main".into(),
        files: vec![HubFile {
            path: "nested/model.bin".into(),
            sha256: Some(format!("{:x}", Sha256::digest(b"model"))),
        }],
    }
}

/// Puts the specification's file into a Hub-style cache under `root`.
fn cached(root: &std::path::Path, s: &HubModelSpec) {
    let repo = Repo::with_revision(s.repo_id.clone(), RepoType::Model, s.revision.clone());
    let snapshot = root
        .join(repo.folder_name())
        .join("snapshots")
        .join("a".repeat(40));
    fs::create_dir_all(snapshot.join("nested")).unwrap();
    fs::write(snapshot.join("nested/model.bin"), b"model").unwrap();
    Cache::new(root.into())
        .repo(repo)
        .create_ref(&"a".repeat(40))
        .unwrap();
}

/// An offline miss writes nothing.
#[test]
fn offline_missing_has_no_storage_side_effects() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("hub");
    let store = ModelStore::new(&root).unwrap();
    assert!(matches!(
        store
            .inspect(&spec(), &ProvisionOptions::default())
            .unwrap(),
        ModelStatus::Missing
    ));
    assert!(
        store
            .provision(&spec(), &ProvisionOptions::default())
            .is_err()
    );
    assert!(!root.exists());
}

/// A model in the standard Hub cache is used without network.
#[test]
fn standard_hub_cache_is_reused_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let s = spec();
    cached(tmp.path(), &s);
    let store = ModelStore::new(tmp.path()).unwrap();
    let model = store.provision(&s, &ProvisionOptions::default()).unwrap();
    assert_eq!(model.revision(), "a".repeat(40));
    assert_eq!(
        fs::read(model.file("nested/model.bin").unwrap()).unwrap(),
        b"model"
    );
}

/// A revision given as a commit hash needs no ref file.
#[test]
fn direct_commit_cache_needs_no_commit_named_ref() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = spec();
    cached(tmp.path(), &s);
    s.revision = "a".repeat(40);
    assert!(
        ModelStore::new(tmp.path())
            .unwrap()
            .verify(&s, &ProvisionOptions::default())
            .is_ok()
    );
}

/// URLs and `..` in specifications are rejected.
#[test]
fn urls_and_traversal_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    for mode in 0..3 {
        let mut s = spec();
        match mode {
            0 => s.repo_id = "https://other.example/model".into(),
            1 => s.files[0].path = "../outside".into(),
            _ => s.revision = "../outside".into(),
        };
        assert!(
            ModelStore::new(tmp.path())
                .unwrap()
                .provision(&s, &ProvisionOptions::default())
                .is_err()
        );
    }
}

/// The old URL-based manifest format is rejected.
#[test]
fn old_url_manifest_is_not_supported() {
    let raw = r#"{"id":"old","revision":"main","files":[{"name":"weights","url":"https://example.invalid/file","sha256":"x","max_bytes":1}]}"#;
    assert!(serde_json::from_str::<HubModelSpec>(raw).is_err());
}

/// A cached file with the wrong hash is not accepted.
#[test]
fn corrupt_cache_is_not_accepted() {
    let tmp = tempfile::tempdir().unwrap();
    let s = spec();
    cached(tmp.path(), &s);
    let store = ModelStore::new(tmp.path()).unwrap();
    let model = store.verify(&s, &ProvisionOptions::default()).unwrap();
    fs::write(model.file("nested/model.bin").unwrap(), b"wrong").unwrap();
    assert!(matches!(
        store.inspect(&s, &ProvisionOptions::default()).unwrap(),
        ModelStatus::Invalid { .. }
    ));
}

/// The access token never appears in debug output.
#[test]
fn token_debug_is_redacted() {
    let options = ProvisionOptions {
        token: Some("SUPER_SECRET".into()),
        ..Default::default()
    };
    assert!(!format!("{options:?}").contains("SUPER_SECRET"));
}

/// Cancellation and size limits also apply when reading the cache.
#[test]
fn cancellation_and_byte_limits_apply_to_cached_data() {
    let tmp = tempfile::tempdir().unwrap();
    let s = spec();
    cached(tmp.path(), &s);
    let store = ModelStore::new(tmp.path()).unwrap();
    let options = ProvisionOptions {
        max_file_bytes: 1,
        ..Default::default()
    };
    assert!(matches!(store.verify(&s, &options), Err(Error::Limit(_))));
    let options = ProvisionOptions::default();
    options.cancellation.cancel();
    assert!(matches!(
        store.provision(&s, &options),
        Err(Error::Cancelled)
    ));
}

/// The built-in TexTeller preset names a Hub repository, not a URL.
#[test]
fn preset_is_a_hub_request_not_a_url_source() {
    let s = texteller3_onnx_spec().unwrap();
    assert_eq!(s.repo_id, "opticsWolf/texteller3-onnx");
    assert_eq!(s.revision.len(), 40);
    assert_eq!(s.files.len(), 3);
}

/// An installed TexTeller model gives a valid worker configuration with every file pinned.
#[test]
fn installed_model_gives_a_pinned_formula_worker_config() {
    let tmp = tempfile::tempdir().unwrap();
    let names = [
        "encoder_model.onnx",
        "decoder_model_merged.onnx",
        "tokenizer.json",
    ];
    let s = HubModelSpec {
        repo_id: "test/texteller".into(),
        revision: "main".into(),
        files: names
            .iter()
            .map(|n| HubFile {
                path: (*n).into(),
                sha256: Some(format!("{:x}", Sha256::digest(n.as_bytes()))),
            })
            .collect(),
    };
    let repo = Repo::with_revision(s.repo_id.clone(), RepoType::Model, s.revision.clone());
    let snapshot = tmp
        .path()
        .join(repo.folder_name())
        .join("snapshots")
        .join("b".repeat(40));
    fs::create_dir_all(&snapshot).unwrap();
    for n in names {
        fs::write(snapshot.join(n), n).unwrap();
    }
    Cache::new(tmp.path().into())
        .repo(repo)
        .create_ref(&"b".repeat(40))
        .unwrap();
    let model = ModelStore::new(tmp.path())
        .unwrap()
        .verify(&s, &ProvisionOptions::default())
        .unwrap();
    let (worker, runtime) = (tmp.path().join("worker"), tmp.path().join("libort.so"));
    fs::write(&worker, b"worker").unwrap();
    fs::write(&runtime, b"runtime").unwrap();
    let config = model.formula_worker_config(&worker, &runtime, 64).unwrap();
    assert_eq!(config.argv.len(), 5);
    assert_eq!(config.argv[4], "64");
    assert_eq!(config.artifacts.len(), 5);
    assert!(config.env.contains_key("ORT_DYLIB_PATH"));
    assert!(model.formula_worker_config(&worker, &runtime, 0).is_err());
}

/// The pinned whisper.cpp models resolve to one ggml file with a commit and hash; unknown
/// names list the known ones.
#[test]
fn whisper_cpp_specs_are_pinned_single_ggml_files() {
    let names = whisper_cpp_models().unwrap();
    assert!(names.iter().any(|n| n == "base"));
    assert!(names.iter().any(|n| n == "large-v3-turbo"));
    let s = whisper_cpp_spec("base.en").unwrap();
    assert_eq!(s.repo_id, "ggerganov/whisper.cpp");
    assert_eq!(s.revision.len(), 40);
    assert_eq!(s.files.len(), 1);
    assert_eq!(s.files[0].path, "ggml-base.en.bin");
    assert_eq!(s.files[0].sha256.as_ref().map(String::len), Some(64));
    let error = whisper_cpp_spec("huge").unwrap_err().to_string();
    assert!(error.contains("tiny") && error.contains("base"), "{error}");
}

/// An installed ggml model gives its file path; other selections and changed files fail.
#[test]
fn whisper_cpp_model_path_comes_from_the_installed_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let s = HubModelSpec {
        repo_id: "test/whisper".into(),
        revision: "main".into(),
        files: vec![HubFile {
            path: "ggml-test.bin".into(),
            sha256: Some(format!("{:x}", Sha256::digest(b"ggml"))),
        }],
    };
    let repo = Repo::with_revision(s.repo_id.clone(), RepoType::Model, s.revision.clone());
    let snapshot = tmp
        .path()
        .join(repo.folder_name())
        .join("snapshots")
        .join("b".repeat(40));
    fs::create_dir_all(&snapshot).unwrap();
    fs::write(snapshot.join("ggml-test.bin"), b"ggml").unwrap();
    Cache::new(tmp.path().into())
        .repo(repo)
        .create_ref(&"b".repeat(40))
        .unwrap();
    let store = ModelStore::new(tmp.path()).unwrap();
    let model = store.verify(&s, &ProvisionOptions::default()).unwrap();
    let path = model.whisper_cpp_model().unwrap();
    assert_eq!(path, snapshot.join("ggml-test.bin"));
    fs::write(&path, b"changed!").unwrap();
    assert!(model.whisper_cpp_model().is_err());

    let other = spec();
    cached(tmp.path(), &other);
    let model = store.verify(&other, &ProvisionOptions::default()).unwrap();
    assert!(model.whisper_cpp_model().is_err());
}
