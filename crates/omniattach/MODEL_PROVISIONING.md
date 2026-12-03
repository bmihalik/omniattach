# Model provisioning (Hugging Face Hub)

`model_store` downloads model files from the Hugging Face Hub into the standard Hub
cache and checks them. It needs the `backends` feature. Conversion never downloads:
provisioning is a separate, explicit step, and local model paths still work without
it. No remote code runs.

```rust,ignore
use omniattach::model_store::*;
let store = ModelStore::new("/srv/huggingface/hub")?;
let spec = HubModelSpec {
    repo_id: "owner/model".into(), revision: "main".into(),
    files: vec![HubFile { path: "nested/model.safetensors".into(), sha256: None }],
};
let options = ProvisionOptions { allow_network: true, ..Default::default() };
let model = store.provision(&spec, &options)?;
// Or provision_with_progress(&spec, &options, &observer).
```

`ModelStore` uses the official `hf-hub` 0.4.3 async client on a private Tokio runtime
in a worker thread; no curl or other download program is needed. Network access needs
`allow_network: true`; it is separate from the `allow_external` policy that gates
inference processes.

## Selection and cache

Repo ids and the selected files are required; nested relative paths are supported.
A branch or tag resolves once to a commit before files are fetched, so revisions are
never mixed; `InstalledModel` exposes the resolved revision and local paths. Select all
needed shards and external tensor files explicitly. Download support does not imply
inference support for every Hub architecture; `texteller3_onnx_spec()` and
`InstalledModel::equation_worker_config_json` cover the TexTeller 3 ONNX worker.

Storage is the standard Hub layout (`models--OWNER--NAME/{refs,blobs,snapshots}`).
`ModelStore::from_env` uses `HF_HUB_CACHE`, else the default Hub cache. Offline
`inspect` and `verify` never build an HTTP client. Commit snapshots work without a
commit-named refs entry. Shared-cache symlinks are allowed when they resolve inside
the cache root; the cache and its parents must be trusted. Files are always read and
counted; SHA-256 pins are checked when given. Without pins, cache contents rely on
normal Hub trust.

Provisioning reuses a complete cached selection, also offline. `refresh: true`
re-resolves a branch and needs network permission. Corrupt pinned files fail; there
is no cache wipe or fallback to another revision. The client uses the fixed official
endpoint (`HF_ENDPOINT` is not honored). The token comes from `options.token`, then
`HF_TOKEN`, then the SDK's cached credentials; it is never serialized and the `Debug`
output redacts it.

## Progress

`provision_with_progress(&spec, &options, &observer)` reports `ModelProgressEvent`s
(schema `omniattach/model-progress/0.2`) through the Hub SDK progress callbacks. The
model id is the Hub repo id; the revision is the resolved commit. Per-file
`total_bytes` is set when the SDK knows it; counters may include a resumed prefix, so
no whole-model percentage is inferred. A cached selection reports `CacheHit`;
`Completed` is sent only after the selected files are verified. Do not use a byte
safety cap as a percentage denominator.

Callbacks run on the provisioning worker thread; send events to a UI channel. The
API is synchronous and blocks its caller, so call it from a background task.
Cancellation and deadlines race the SDK future; shutting the private runtime down
cancels outstanding SDK tasks. Partial files in a shared cache may stay resumable.
Byte budgets govern accepted files, not a hard disk or memory quota.

## Example

```bash
cargo test -p omniattach --features backends --test model_store --test model_progress
cargo run -p omniattach --features backends --example provision-equation-model -- \
  /srv/omniattach/hub --inspect
cargo run -p omniattach --features backends --example provision-equation-model -- \
  /srv/omniattach/hub --download --allow-network --progress text
# Any Hub selection; replace the identity and path with a real one:
cargo run -p omniattach --features backends --example provision-equation-model -- \
  /srv/omniattach/hub --download --allow-network --repo owner/model \
  --revision main --file nested/model.safetensors --progress ndjson
```

The default selection is the pinned TexTeller 3 ONNX profile. `--default-cache`
replaces the cache path; `--refresh` re-resolves the revision. Progress modes are
`auto`, `bar`, `text`, `ndjson` and `none`; progress and errors go to stderr, the final
JSON to stdout.
