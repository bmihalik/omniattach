# External tools and models

The `backends` feature (`omniattach::backends`) runs installed converters and returns text units plus owned artifacts; the `models` feature (`omniattach::model_store`) downloads model files. The facade routes connect the tools to the parsers (for example the legacy Office routes). Architecture diagrams are in [ARCHITECTURE.md](ARCHITECTURE.md#tool-adapters); the security boundary is in [SECURITY.md](SECURITY.md#external-tools).

No tools or models are downloaded, no process starts during registration, and no backend silently falls back to another. There are no embedded native tool bindings or GPU runtimes.

## Adapters

| Adapter | Rust type / backend id | Output | Qualification |
|---|---|---|---|
| Poppler | `Poppler` / `poppler` | Page-located plain text | `pdftotext`, no OCR or Markdown structure inference |
| Tesseract | `Tesseract` / `tesseract` | Words, pixel boxes, native confidence | Image input, TSV contract; language data must be installed |
| LibreOffice | `LibreOffice` / `libreoffice` | DOCX/PPTX/XLSX/ODT/ODP/ODS/PDF artifact | Fresh temporary user profile, explicit output format |
| FFmpeg audio | `FfmpegAudio` / `ffmpeg-audio` | 16 kHz mono PCM s16le WAV | First audio stream, local file input |
| whisper.cpp | `WhisperCpp` / `whisper-cpp` | Millisecond transcript segments + raw JSON | Explicit local model, FFmpeg preprocessing |
| FFmpeg frames | `FfmpegFrames` / `ffmpeg-frames` | PNGs and selected-frame timestamps | First video stream; scene cuts or interval sampling |
| FFprobe | `Ffprobe` / `ffprobe` | Raw JSON metadata | Stream/container information |
| MinerU | `MinerU` / `mineru` | Markdown, JSON and images of a PDF layout run | `MinerUProfile::SdkSave` (Python SDK) or `LegacyPipeline` (`mineru` CLI); models installed separately |
| Marker | `Marker` / `marker` | Markdown, JSON and images | `marker_single`; models installed separately |
| PDF page OCR | `PdfPageOcr` | Words with boxes per PDF page | `pdftoppm` render + Tesseract TSV; used for scanned pages and tables |
| Formula worker | `run_formula_worker` | LaTeX per equation image | Protocol `omniattach/formula-worker/0.1`; see [PDF-ELEMENTS.md](PDF-ELEMENTS.md) |
| Custom command | `CustomBackend` / caller-defined | Markdown, transcript JSON or a declared file | Explicit trusted wrapper contract |

Python Whisper, faster-whisper and other tools can be integrated through `CustomBackend` wrappers. MinerU and Marker have dedicated adapters (see [MinerU and Marker](#mineru-and-marker)); other CLI variants are not claimed to be compatible. A transcript wrapper may return a `segments` array in seconds or the whisper.cpp `transcription`/`offsets` contract in milliseconds. For arbitrary compressed media, the wrapper must preprocess it or call `FfmpegAudio` first.

Not included: live network feeds, semantic scene understanding/captioning, diarization, speaker alignment, cloud APIs, automatic model installation, automatic PDF backend selection, an async scheduler, FFI/Python bindings.

```toml
[dependencies]
omniattach = { version = "0.6.0", features = ["backends"] }
```

External converters are runtime prerequisites, not Rust build prerequisites. The built-in `ProcessRunner` currently supports Unix only. On other platforms it returns `Error::Unsupported` rather than pretending to enforce process-tree cleanup. The `Runner` trait can be implemented for a native job-object/container runner.

## Rust usage

```rust,no_run
use omniattach::backends::*;
use std::path::Path;

fn main() -> omniattach::Result<()> {
    let runner = ProcessRunner;
    let context = BackendContext::new(&runner);
    let bundle = Poppler::default().convert(Path::new("paper.pdf"), &context)?;
    println!("{}", bundle.manifest.to_json()?);
    Ok(())
}
```

To route requests to tools, register them on the facade: `OmniAttach::builder().external_tools()` adds the built-in tools, and `register(route, ExternalAdapter::new(backend, runner))` adds any other `Backend`:

```rust,no_run
use omniattach::backends::{FfmpegFrames, ProcessRunner};
use omniattach::*;
use std::sync::Arc;

fn main() -> Result<()> {
    let route = Route::new("frames", vec![Format::Video], vec![Goal::VideoFrames], ExecutionKind::External);
    let engine = OmniAttach::builder()
        .register(route, ExternalAdapter::new(FfmpegFrames::default(), Arc::new(ProcessRunner)))
        .build()?;
    let context = Context::default().with_external(true);
    let bundle = engine.convert(&ConversionRequest::new("video.mp4", Goal::VideoFrames), &context)?;
    bundle.export("new-export-directory")?;
    Ok(())
}
```

`OmniAttach::capabilities()` describes **registered routes**, not installed tool health. `Tool::probe(args, context)` is an explicit bounded process call. A successful version probe does not establish that codecs, language packs, Office document filters, models or GPU support are usable. Configure absolute executable paths in deployed services; relative executable paths are resolved relative to the job directory, so use a PATH name or an absolute path.

### Artifact ownership

`ArtifactBundle` owns a private temporary workspace. Its relative asset paths remain valid until the bundle is dropped. Use `bundle.asset_path(index)` while it lives, or call `export(new_directory)` to retain output. Export copies only declared artifacts and writes `manifest.json`; it does not export staged source files or private profiles. Existing destination directories are refused. Failed exports attempt cleanup; export is not atomic.

The public `JobWorkspace` API supports third-party `Backend` implementations without needing private constructors. It offers source staging/hashing, checked reads, asset construction and final manifest validation. `Runner` is injectable for command-contract tests, worker services or alternative execution policies.

All built-ins stage and hash the actual copied input before launching tools. Renaming to `input.EXT` avoids forwarding user-controlled basenames as command flags. This also means **external relative links/resources are not copied**; self-contained documents/media are the supported input model. Inputs are local regular files; source symlinks may resolve to regular files. No input URI/network stream API is provided.

### Media

```rust,no_run
use omniattach::backends::*;
use std::path::Path;

fn main() -> omniattach::Result<()> {
    let runner = ProcessRunner;
    let context = BackendContext::new(&runner);
    let frames = FfmpegFrames {
        selection: FrameSelection::SceneCuts { threshold: 0.35 },
        max_frames: 250,
        width: 1280,
        ..Default::default()
    }.convert(Path::new("video.mp4"), &context)?;
    frames.export("video-frames")?;

    let mut whisper = WhisperCpp::new("/models/ggml-base.bin");
    whisper.language = "hu".into();
    let speech = whisper.convert(Path::new("speech.flac"), &context)?;
    for segment in speech.manifest.text {
        println!("{:?}: {}", segment.location.start_ms, segment.text);
    }
    Ok(())
}
```

Scene mode includes the first decoded frame plus cuts above FFmpeg's native scene-score threshold. It is a heuristic: fades, flashes, motion and similar-looking cuts can produce misses/extra selections. It does not guarantee one representative image of every semantic scene. Frame timestamps are selected decoded PTS, normalized with `setpts=PTS-STARTPTS`; there are no fabricated scene-end timestamps. Interval mode also uses decoded PTS, not an assumed constant frame rate. Frames are PNG, scaled down to a configured width without intentional upscaling. Reaching the cap produces a diagnostic.

Audio is normalized from the first audio stream. Speech milliseconds refer to normalized audio start; video milliseconds refer to the first decoded video frame. **These are not guaranteed to share a container-wide clock**, particularly for nonzero stream offsets/edit lists. Cross-modal alignment is a downstream responsibility.

### Custom wrapper

```rust,no_run
use omniattach::backends::*;
use std::path::Path;

fn main() -> omniattach::Result<()> {
    let backend = CustomBackend {
        name: "my-pdf-markdown".into(),
        tool: Tool::new("/opt/bin/pdf-to-markdown-wrapper"),
        args: vec!["{input}".into(), "{output_dir}".into()],
        output: CustomOutput::MarkdownFile { path: "out/document.md".into() },
    };
    let bundle = backend.convert(Path::new("paper.pdf"), &BackendContext::new(&ProcessRunner))?;
    println!("{}", bundle.manifest.to_json()?);
    Ok(())
}
```

Arguments are literal `argv` entries, never shell commands. Only an **entire argument** equal to `{input}`, `{output_dir}` or `{work_dir}` is substituted. `--output={output_dir}` is not interpolated. Output paths are fixed relative paths inside the workspace, not recursive searches for whichever Markdown file happens to exist. A configured program may itself be an interpreter/wrapper; configuration is trusted executable code.

Custom Markdown remains one Markdown text unit with no invented original page/region provenance. Relative embedded images are not automatically relocated; a wrapper should make a self-contained output or manage assets through its own backend implementation. Generic file output is checked for containment/existence/size, not format-specific correctness.

### Runtime control

```rust,no_run
use omniattach::backends::*;
use std::time::Duration;
let runner = ProcessRunner;
let mut context = BackendContext::new(&runner);
context.run_options.timeout = Duration::from_secs(120);
context.run_options.max_stdout_bytes = 8 * 1024 * 1024;
context.limits.input_bytes = 128 * 1024 * 1024;
let cancellation = context.run_options.cancellation.clone();
// A separate worker/controller may call cancellation.cancel().
```

The runner concurrently drains nonblocking stdout/stderr, enforces independent pipe byte caps, polls cancellation, and kills/reaps the process group on every return path, including when the parent exits before descendants release inherited pipes. Timeout applies **per invocation**, not the entire conversion. Source staging, parsing, export and OS spawn itself are not cancellable/time-bounded. There is no silent pipe truncation: exceeding a cap fails the operation.

The environment is cleared except PATH/HOME/TMPDIR/XDG_RUNTIME_DIR/SYSTEMROOT; locale/GIO settings and explicit `Tool::env` entries are then applied. HOME is not redirected into scratch. Model runtime settings (e.g. CUDA-related configuration) must be passed explicitly. Successful stderr tails are retained in invocation metadata and may contain sensitive content.

Post-process file limits reject oversized accepted artifacts but are **not a live disk quota or sandbox**. This module does not constrain converter network access, CPU, RAM, syscalls, arbitrary file access or descendants that escape their process group. FFmpeg receives a restrictive protocol list, but that is not a general filesystem/security boundary. See [SECURITY.md](SECURITY.md#external-tools).

### Integration with documents

Pass a LibreOffice output to the document parser while the bundle lives:

```rust,no_run
use omniattach::backends::*;
use std::path::Path;

fn main() -> omniattach::Result<()> {
    let context = BackendContext::new(&ProcessRunner);
    let converted = LibreOffice::new(OfficeFormat::Docx)
        .convert(Path::new("legacy.doc"), &context)?;
    let docx_path = converted.asset_path(0)?;
    // e.g. omniattach::documents::extract(&docx_path, &Default::default())
    // Keep converted alive until the document parser finishes reading.
    println!("{}", docx_path.display());
    Ok(())
}
```

The backends module does not call the parsers itself; the facade's legacy Office routes connect them. Backend manifests are **not** `omniattach::documents::Document`. Keep the original backend source/hash and the conversion relationship: the converted document's own parser will correctly hash converted bytes, which is a different source identity.

### Examples

```sh
cargo run -p omniattach --features backends --example backends-convert -- poppler paper.pdf
cargo run -p omniattach --features backends --example backends-convert -- audio speech.mp3 extracted-audio
cargo run -p omniattach --features backends --example backends-convert -- frames video.mp4 extracted-frames
cargo run -p omniattach --features backends --example backends-convert -- office-pdf legacy.ppt converted-office
cargo run -p omniattach --features backends --example transcribe -- speech.wav /models/ggml-base.bin hu transcript-output
cargo run -p omniattach --features backends --example custom_markdown -- /opt/bin/wrapper input.pdf

# Explicit real-tool tests (require installed tools/filters)
cargo test -p omniattach --features backends --test native_tools -- --ignored --test-threads=1
```

The last example argument is an optional **new** export directory. Without export, JSON containing asset paths is printed but the files are removed when the example exits; export when assets must survive.

Default tests run parser fixtures, injected-runner command-contract tests and real Unix process-runner tests. Real-tool tests are opt-in (`--ignored`); Tesseract and Whisper contracts are covered through fixtures and injected runners. See [DEVELOPMENT.md](DEVELOPMENT.md#tests).

## Command contracts

| Tool | Principal argv contract | Parse/acceptance |
|---|---|---|
| Poppler | `pdftotext -enc UTF-8 -eol unix [-layout] INPUT -` | Strict UTF-8, form-feed page boundaries; one trailing delimiter removed |
| Tesseract | `tesseract INPUT stdout -l LANGUAGE [--psm N] tsv` | Exact TSV header, level-5 words, page/boxes/confidence |
| LibreOffice | `libreoffice -env:UserInstallation=file:///PROFILE --headless --norestore --nodefault --nofirststartwizard --convert-to EXT --outdir OUT INPUT` | Expected `out/input.EXT`, regular contained file, ZIP/PDF signature |
| FFmpeg audio | `ffmpeg ... -protocol_whitelist file,pipe -i INPUT -map 0:a:0 -vn -ac 1 -ar 16000 -c:a pcm_s16le -f wav audio.wav` | RIFF/WAVE signature and output size |
| whisper.cpp | `whisper-cli -f audio.wav --output-json --output-file transcript -l LANGUAGE -m MODEL` | `transcript.json`, `transcription[].text`, `offsets.from/to` integer milliseconds |
| FFprobe | `ffprobe -v error -protocol_whitelist file,pipe -show_format -show_streams -of json INPUT` | JSON object |
| FFmpeg frames | first video stream, `setpts=PTS-STARTPTS,select=...,scale=...,showinfo`, `-fps_mode vfr`, `-frames:v N` | Declared PNG sequence and showinfo PTS mapping |

The source may be renamed to `input.EXT`; formats dependent on adjacent sidecars/resources are intentionally not reconstructed.

### Text parsing

PDF page numbering is one-based. Blank page text is retained and diagnosed. A successful zero-byte Poppler response is a no-text diagnostic, not fake OCR output. Page segmentation is based on Poppler's form-feed convention and is not a separate authoritative PDF page-count parse.

Tesseract word confidence is native 0..100, not a probability. -1 becomes `None`. Pixel coordinates refer to the supplied image, not original PDF points. Page/block/paragraph/line group numbers are not currently retained beyond the page number and record order. The `Tesseract` adapter reads images; PDF pages are rendered first by `PdfPageOcr` (`pdftoppm`).

Whisper records with negative, missing or reversed timestamps fail. Empty speech arrays are valid and nonempty text is trimmed. Transcript chronology/overlap is otherwise preserved, not forced to a non-overlapping timeline. `WhisperSegments` rounds numeric seconds to milliseconds. The crate does not guess the JSON dialect from field names.

Frame timestamps are strictly parsed from FFmpeg showinfo output; malformed/missing/nonmonotonic timestamps fail. Files are numbered sequentially and tied to selected decoded frames. FFmpeg may evaluate extra selected frames after reaching its encoder cap; extra log records are diagnosed and ignored when they exceed actual emitted files. This version relies on FFmpeg's log contract, so validate it when upgrading the binary. It neither estimates timestamps from output filenames nor labels sample frames as complete semantic scenes.

### Custom outputs

A wrapper can return UTF-8 Markdown on stdout, a specific contained Markdown file, transcript JSON on stdout/file, or a generic declared file. The custom output path must be exactly specified and relative to the work directory (e.g. `out/document.md`). No recursive output guessing, auto-download, remote invocation or image relocation is performed by the adapter.

For faster-whisper, use a wrapper you control rather than assuming a canonical CLI is part of its Python package. For Marker/MinerU, pin and test the deployed release/wrapper; page markers and Markdown image paths vary and are not treated as reliable original provenance by this crate.

## MinerU and Marker

Enable omniattach's backends feature. Register configured adapters with `OmniAttach::builder().mineru(backends::MinerU::default())` or `.marker(backends::Marker::default())`, then `build()`. Use `.runner(...)` to inject a runner for tests or services. Registration does not probe, install or start tools. `external_tools()` and the document routes do not include these model-based routes.

The mineru and marker routes accept PDF with Extract, Markdown, PdfLayout or PdfScientific goals. Goal names do not certify model accuracy. They do not produce canonical Table objects. Select .with_route("mineru") or .with_route("marker") and set Context::default().with_external(true). Multiple permitted routes remain an ambiguity error; no automatic fallback or region-level hybrid dispatch is added. Configure all model/tool options on the backend instance. Nonempty request.options, including dehyphenation, are rejected.

Unlike generic ExternalAdapter, the dedicated adapter copies each result/path to layout/result/path. It retains Markdown/JSON/image bytes and relative paths, validates transferred lengths and SHA-256 hashes, and keeps files alive after the backend workspace drops.

The omniattach/layout-package/1 payload provides markdown_artifact and backend-to-export artifact mappings with hashes. Generated Markdown TextFragment.location also identifies its base artifact. Resolve image links relative to that Markdown file, not the export root or concatenated plain_text(). The nested omniattach-backends/0.1 payload remains backend-relative; the facade mapping is the file interface. Source identity at the facade level refers to the original input.

Use the example without a custom wrapper:

```sh
cargo run -p omniattach --features backends --example layout_pdf -- mineru-sdk book.pdf new-export /opt/mineru/bin/python
cargo run -p omniattach --features backends --example layout_pdf -- mineru-legacy book.pdf legacy-export /opt/mineru/bin/mineru
cargo run -p omniattach --features backends --example layout_pdf -- marker book.pdf marker-export /opt/marker/bin/marker_single
```

The CLI has no flags for these routes; use the library builder or the example. Install the matching upstream package/models yourself. The current SDK and historical CLI contracts are distinct (below). Upstream processes may download models or use configured network services. No real-tool/GPU compatibility or layout quality is certified. Producer JSON is opaque, not a normalized universal region schema.

Tests: `cargo test -p omniattach --features backends --test layout_commands` (tool commands) and `--test layout_backends` (facade routes); they use fake runners, not real inference.


### Explicit invocation profiles

MinerU::default() uses python3 with mineru.parser.parse and ParseResult.save(FileBasedDataWriter). Set tool.program to the interpreter in the installed MinerU environment. This uses the complete SDK-save package, not the budgeted mineru parse command. MinerU::new(MinerUProfile::LegacyPipeline) uses historical mineru -p INPUT -o OUT -b pipeline. Profiles are explicit contracts, not universal version detection or automatic fallback.

Marker::default() invokes marker_single INPUT --output_dir OUT --output_format markdown. Optional Fast/Balanced mode and force_ocr map to corresponding flags; no use_llm flag is enabled. Match these options to the installed version. Configure runtime/model environment with Tool.env. No registration invokes a process or downloads models; conversion invokes upstream code, which may download models or access configured services. Configure offline behavior upstream and use OS isolation as needed.

### Output contract

Exactly one Markdown file must exist under out/, unless output.markdown_path explicitly selects one. All accepted Markdown is validated. Markdown, JSON and common raster image files are copied under result/ with the relative tree intact. Unsupported/debug files (including generated PDFs, SVGs, binaries and logs) are skipped with a count diagnostic. JSON is syntax-validated and retained verbatim, not interpreted as a universal layout schema; JSON-internal references and semantics are not validated.

Markdown inline/reference images and links, HTML img src and anchor href are checked with percent decoding. Missing local assets, output-root escapes, unsafe URI schemes, remote images, srcset and unsupported resource-bearing media tags fail explicitly. Normal HTTP(S)/mailto/tel hyperlinks remain without fetching. This is not HTML/CSS sanitization or arbitrary embedded-resource extraction. Image MIME types follow extensions, not decoding. Sanitize untrusted rendered output downstream.

metadata.layout_package.markdown_asset gives the Markdown base path; sha256 records retained-file hashes. Resolve relative images from that artifact's directory. Generated text/producer JSON do not invent authoritative original page/region provenance. Original input hashes are preserved. The facade adds a separate exported-path mapping and verifies hashes during copying.

Symlinks, nonregular output and nonportable names are rejected. Depth is capped at 32; scan entries at 4 * artifact_count + 32; accepted bytes/count obey artifact limits. These are postprocess acceptance bounds, not live disk/RAM quotas, a race-proof filesystem sandbox or a whole-job CPU deadline. Cancellation is checked during scanning/Markdown processing; subprocess invocation retains existing runner limits.

Injected-runner tests cover command contracts, nested images/JSON, export lifetime, references/HTML, empty/missing/ambiguous output, path rejection, symlinks, budgets, cancellation and process failures. Facade tests cover exported relative links, source identity, permissions and explicit selection. Fixture image bytes validate copying, not image decoding. Real MinerU/Marker inference is not part of the test suite.

## Model provisioning

`model_store` downloads model files from the Hugging Face Hub into the standard Hub
cache and checks them. It needs the `models` feature. Conversion never downloads:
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

### Models for the tools

Two tool integrations take their model straight from an installed selection:

| Tool | Specification | From `InstalledModel` | Into |
|---|---|---|---|
| Formula worker (TexTeller 3 ONNX) | `texteller3_onnx_spec()` | `formula_worker_config(worker, runtime, max_tokens)` | `OmniAttachBuilder::formula_worker` |
| whisper.cpp | `whisper_cpp_spec(name)` | `whisper_cpp_model()` (the ggml file) | `OmniAttachBuilder::whisper_cpp`, `WhisperCpp::new` |

`whisper_cpp_spec` pins `ggerganov/whisper.cpp` to one commit and each ggml file to its
SHA-256 (`model-specs/whisper-cpp.json`); `whisper_cpp_models()` lists the names (`tiny`,
`base.en`, `small-q5_1`, `large-v3-turbo`, ...). The CLI's `--whisper-hub NAME` uses the
same lookup, offline only.

```rust,no_run
use omniattach::model_store::*;
use omniattach::{Context, ConversionRequest, Goal, OmniAttach};

fn main() -> omniattach::Result<()> {
    let store = ModelStore::from_env()?;
    let options = ProvisionOptions { allow_network: true, ..Default::default() };
    let model = store.provision(&whisper_cpp_spec("base")?, &options)?;
    let engine = OmniAttach::builder()
        .whisper_cpp(model.whisper_cpp_model()?, "auto")
        .build()?;
    let request = ConversionRequest::new("talk.mp3", Goal::Transcribe);
    let bundle = engine.convert(&request, &Context::default().with_external(true))?;
    bundle.export("new-transcript")?;
    Ok(())
}
```

### Selection and cache

Repo ids and the selected files are required; nested relative paths are supported.
A branch or tag resolves once to a commit before files are fetched, so revisions are
never mixed; `InstalledModel` exposes the resolved revision and local paths. Select all
needed shards and external tensor files explicitly. Download support does not imply
inference support for every Hub architecture; `texteller3_onnx_spec()` and
`InstalledModel::formula_worker_config` (a `FormulaWorkerConfig`, serializable to the worker config JSON) cover the TexTeller 3 ONNX worker.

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

### Progress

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

### Example

```bash
cargo test -p omniattach --features models --test model_store --test model_progress
cargo run -p omniattach --features models --example provision-model -- \
  /srv/omniattach/hub --inspect
cargo run -p omniattach --features models --example provision-model -- \
  /srv/omniattach/hub --download --allow-network --progress text
# Any Hub selection; replace the identity and path with a real one:
cargo run -p omniattach --features models --example provision-model -- \
  /srv/omniattach/hub --download --allow-network --repo owner/model \
  --revision main --file nested/model.safetensors --progress ndjson
# A pinned whisper.cpp model; the ggml path is printed for --whisper-model:
cargo run -p omniattach --features models --example provision-model -- \
  --default-cache --whisper base --download --allow-network
```

The default selection is the pinned TexTeller 3 ONNX profile; `--whisper NAME` selects a pinned whisper.cpp model. `--default-cache`
replaces the cache path; `--refresh` re-resolves the revision. Progress modes are
`auto`, `bar`, `text`, `ndjson` and `none`; progress and errors go to stderr, the final
JSON to stdout.
