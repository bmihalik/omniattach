# Architecture

omniattach is one library crate (the repository root) and one application, `apps/omniattach-cli`, that uses it. The library has three layers:

| Layer | Module | Feature | Role |
|---|---|---|---|
| Facade | crate root | always | Routes, policy, staging, bundles, export, fallback, pipelines |
| Parsers | `omniattach::documents` | `documents` | In-process document extraction ([FORMATS.md](FORMATS.md), [PDF-ELEMENTS.md](PDF-ELEMENTS.md)); never starts a process |
| Tools | `omniattach::backends` | `backends` | Installed command-line tools ([EXTERNAL-TOOLS.md](EXTERNAL-TOOLS.md)) |
| Models | `omniattach::model_store` | `models` | Hugging Face model downloads ([EXTERNAL-TOOLS.md](EXTERNAL-TOOLS.md#model-provisioning)) |

One `Error` type and one `Limits` type serve all layers.

## Facade

```mermaid
flowchart TD
    Request[ConversionRequest: file + goal + options] --> Stage[Private staged source + SHA-256]
    Stage --> Detect[Conservative prefix/extension detection]
    Detect --> Plan[Explicit format/goal route resolution]
    Routes[Immutable registered routes] --> Plan
    Policy[External permission + byte budgets + cancellation] --> Plan
    Plan --> Decision{Exactly one permitted route?}
    Decision -->|No| Error[Typed error; no fallback]
    Decision -->|Yes| Converter[Converter trait]
    Converter --> Text[Portable text]
    Converter --> Docs[Documents route: documents module]
    Converter --> External[Optional ExternalAdapter: backends module]
    Converter --> Pipeline[ArtifactPipeline: explicit intermediate]
    Docs --> Payload[Namespaced original schema payload]
    External --> Payload
    Converter --> Assets[Declared output files]
    Assets --> Check[Containment/count/byte validation]
    Payload --> Bundle[Bundle owns scratch workspace]
    Check --> Bundle
    Bundle --> Read[Borrow payloads / access files]
    Bundle --> Export[Explicit export to new directory]
```

```mermaid
sequenceDiagram
    participant Caller
    participant Facade
    participant Routes
    participant Converter
    participant Scratch
    Caller->>Facade: convert(request, context)
    Facade->>Scratch: stage source and hash copied bytes
    Facade->>Routes: format + goal + explicit optional route
    alt Zero or ambiguous eligible routes
        Routes-->>Facade: typed selection error
        Facade->>Scratch: drop temporary workspace
        Facade-->>Caller: error, no fallback
    else Unique allowed route
        Routes-->>Facade: configured converter
        Facade->>Converter: staged input + options + job context
        Converter-->>Facade: original payloads + text + declared artifacts
        Facade->>Scratch: validate output paths/count/bytes
        Facade-->>Caller: owned Bundle
        Caller->>Facade: export(optional new directory)
    end
```

```mermaid
flowchart LR
    Original[Original source identity] --> First[Explicit first converter]
    First --> Intermediate[Selected artifact + actual intermediate hash]
    Intermediate --> Second[Explicit second converter]
    Second --> Final[Final text and payload]
    First --> Assets1[stage-1 declared artifacts]
    Second --> Assets2[stage-2 declared artifacts]
    Original --> Edge[Pipeline relationship payload]
    Intermediate --> Edge
    Assets1 --> Result[Bundle]
    Assets2 --> Result
    Final --> Result
    Edge --> Result
```

### Schema and compatibility

The facade envelope version is `omniattach/facade/0.1`. It holds source identity, route/goal/format, elapsed time, warnings, text fragments, payloads and owned artifact descriptors. Payloads keep their producer's own schema (for example the canonical document, `omniattach/pdf-equations/0.1` or `omniattach/pipeline/0.1`); the facade does not translate them.

`omniattach::documents` and `omniattach::backends` are modules behind the `documents` and `backends` features. The facade owns the route, policy and progress contracts; `omniattach::model_store` holds model provisioning and its progress types.

Shared types have one path, at the crate root: `Error`/`Result`, `Limits`, `Format` (with `from_name`, `from_extension` and `FromStr`; detection by content in `detect` and `detect_prefix`), `Goal` (`FromStr`) and `CancellationToken`. The modules do not re-export them. A converter is any `Converter` implementation, closures included; an external tool is a `backends::Backend` registered through `ExternalAdapter`. The built-in routes live in `src/routes/` (portable text, documents, PDF images and equations, external tools, layout converters) and are added with builder methods.

Progress: `JobContext::report` sends the stage events; `JobContext::step` sends steps inside the converting stage, and `JobContext::step_observer` hands the same channel to the parsers (`documents::Options::progress`). Routes that run tools wrap their runner, so every tool run is reported as `tool_started`/`tool_finished` without changes to the backends. Custom converters can report their own steps with `step`.

A converter is configured once and must be Send + Sync. The facade engine is immutable after build, so multiple caller-controlled threads can share an engine. Every conversion has its own temporary directory. Concurrency scheduling, model loading, GPU access, backpressure, retry and task persistence remain caller/backend responsibilities.

### Portability

The portable facade uses filesystem/encoding operations without POSIX process APIs. Only Linux was tested. Optional subprocess platform guarantees come from the actual backend runner. A registered `ExecutionKind::InProcess` is a declaration by trusted application code, not runtime proof that a closure never starts a process.

## Fallback

Ordinary plan/convert remain single-route and reject ambiguity. The explicit convert_with_fallback method tries registered route IDs in policy order; it does not install tools or infer an order from registration. It is a library API; the CLI has no fallback flags.

```rust,ignore
let mut policy = FallbackPolicy::new(["documents", "marker", "mineru"])
    .with_acceptance(FallbackAcceptance::NonEmptyText);
policy.candidates[0] = FallbackCandidate::new("documents")
    .with_options(serde_json::json!({"dehyphenate_max_tokens":6}));
policy.candidates[1] = FallbackCandidate::new("marker").with_options(serde_json::json!({}));
policy.candidates[2] = FallbackCandidate::new("mineru").with_options(serde_json::json!({}));
let bundle = engine.convert_with_fallback(&request, &context, &policy)?;
bundle.export("new-output")?;
```

Register all candidates first and enable external execution when the chain contains external routes. The full chain is preflighted before any converter: route existence, input format, goal and permission must match. One denied external candidate invalidates the entire policy, even if an earlier native candidate might succeed. request.route must be absent. IDs are unique/nonempty and the list has 1..=32 entries. A Poppler Extract-only route cannot be placed in a Markdown-goal chain without an explicit compatible adapter.

Candidate options replace, not merge, request options; omission inherits them. Use empty options for model adapters rather than accidentally forwarding native OCR/dehyphenation settings. Their tool/model configuration remains on the backend instance.

The wrapper hashes a bounded input snapshot, then uses independent convert workspaces/input copies per attempt. It explicitly closes rejected bundles; failed converter workspaces retain best-effort drop cleanup. Accepted artifact paths and bytes, including layout image relationships, are unchanged. Converters are trusted in-process code: this is not isolation against a converter deliberately modifying request.path, arbitrary files or other process memory. Use StagedInput.path for converter I/O.

Default retries cover backend Spawn with NotFound and ProcessFailed with an explicit exit code. Per-attempt/underlying backend timeouts retry only if AttemptTimeout is added to retry_on. Signal-only process failure, denied execution, invalid/unsafe output, cancellation, typed input/resource/configuration errors, nested fallback and opaque converter errors are terminal. No stderr/message guessing is used; untyped upstream exits/warnings can conceal causes that cannot be recovered here. Parser errors (`Parse`, `InvalidInput`, `Limit`, …) are conservatively terminal. A successful but weak native result can instead trigger the configured acceptance rule.

AnySuccess (default) permits artifact-only output. NonEmptyText and MinTextChars count non-whitespace Unicode scalar characters, not tokens or proof of table/figure/equation completeness. Normal artifact validation runs before acceptance, so unsafe paths are never treated as benign quality rejection.

The context timeout covers snapshot, preflight and all attempts. Optional positive per_attempt_timeout_ms can shorten each attempt but never extends the overall budget. Overall deadline/cancellation take precedence. OCR receives the job cancellation token and remaining timeout; process limits remain per invocation and in-process work/observers remain cooperative, not forcibly interrupted. Resource limits bound each attempt and the selected export, not total live CPU/RAM/disk; aggregate work can reach the sum of attempt budgets.

Success includes omniattach/fallback/0.1 with attempts, outcomes, retry classes, selected route and elapsed time; the manifest route remains the actual winner. Top-level source identifies the original input, while nested payload source names may refer to snapshot copies, explicitly warned. Failure is Error::Fallback { report, source }, with a typed terminal source or FallbackExhausted. Finalization can still fail after a candidate passed acceptance; the report retains that candidate's accepted/selected record. Details are bounded to 1024 characters but may contain sensitive paths/stderr; options are not logged by the fallback wrapper.

Intermediate converter Completed/Failed progress events are suppressed; staging/converting events use chain-relative elapsed time and one final event is emitted. There is no separate fallback planner or per-attempt progress-stage enum.

The API: FallbackPolicy, FallbackCandidate, FallbackAcceptance, FallbackRetry, FallbackReport, convert_with_fallback and Error::Fallback / Error::FallbackExhausted. Tests (`cargo test -p omniattach --test fallback`, with or without `--all-features`) use scripted converters and injected runners, not actual model inference.

## Tool adapters

```mermaid
flowchart LR
    Caller[Caller or facade ExternalAdapter route] --> Backend[Configured Backend]
    Backend --> Stage[JobWorkspace: private source copy + hash]
    Stage --> Spec[Tool / literal CommandSpec]
    Spec --> Runner[Injectable Runner]
    Runner --> Process[Unix process group]
    Process --> Pipes[Bounded concurrent pipe capture]
    Process --> Files[Scratch artifacts]
    Pipes --> Parse[Contract parser]
    Files --> Validate[Containment + size + signature checks]
    Parse --> Manifest[BackendManifest: source + text + locations + diagnostics]
    Validate --> Manifest
    Manifest --> Bundle[ArtifactBundle owns workspace]
    Bundle --> Export[Explicit export]
    Bundle --> Documents[Caller invokes omniattach::documents]
```

```mermaid
sequenceDiagram
    participant C as Caller
    participant B as Backend
    participant W as JobWorkspace
    participant R as Runner
    participant T as External tool
    C->>B: convert(local path, context)
    B->>W: stage input, SHA-256
    B->>R: literal argv + per-invocation limits
    R->>T: spawn new process group
    loop Until exit + both pipe EOFs
        R->>R: drain streams, poll cancellation/deadline
    end
    alt Success
        R->>R: reap + clean remaining group
        R-->>B: bounded stdout/stderr
        B->>W: validate declared artifacts
        W-->>C: owned ArtifactBundle
    else Failure / timeout / cancellation
        R->>T: kill entire process group
        R-->>B: typed Error
        W->>W: drop temporary tree
        B-->>C: error without fallback
    end
```

```mermaid
flowchart TD
    Input[Local media] --> Audio[FFmpeg first audio stream]
    Audio --> WAV[16 kHz mono WAV]
    WAV --> Whisper[whisper.cpp + explicit local model]
    Whisper --> Transcript[Segment text + normalized-audio milliseconds]
    Input --> Video[First decoded video stream]
    Video --> Clock[setpts: first frame is time zero]
    Clock --> Select[First frame + scene cuts / intervals]
    Select --> PNG[PNG sequence + selected PTS milliseconds]
    Transcript --> Caller[Downstream alignment / indexing]
    PNG --> Caller
```

No globally shared model manager, cache, GPU lock, process registry or async runtime is implemented. Each call owns its temporary data. Concurrency is controlled by the caller; use a bounded worker pool and separate `BackendContext` policies. Cloned cancellation tokens intentionally share cancellation state; cancellation is permanent for that token.

A backend is one configured instance with an ID (`Backend::id`); the facade routes to it through `ExternalAdapter`, and a route ID may be registered only once (`build()` rejects duplicates). Give each `CustomBackend` its own `name` to register several custom contracts. Built-ins have fixed IDs. There is no trait-object downcasting or configuration serialization subsystem.

The manifest schema is `omniattach-backends/0.1`. Source hashes cover copied source bytes. Invocation metadata is diagnostic, not a reproducibility fingerprint: it omits argv, executable/model hashes, actual tool versions and most environment values. No stable cross-version output IDs or cache keys are promised. A production cache must include tool/model/options/build identities separately.

## CLI

```mermaid
flowchart TD
    Args[OS argv] --> Clap[Clap command and option parser]
    Clap --> Select{Command}
    Select --> Cap[capabilities]
    Select --> Probe[probe: bounded prefix reader]
    Select --> XML[xml-probe: bounded UTF-8 XML inspection]
    Select --> Plan[plan]
    Select --> Convert[convert]
    Cap --> Engine[Engine transport trait]
    Plan --> Engine
    Convert --> Engine
    Engine --> Facade[Production FacadeEngine]
    Engine --> Inspect[InspectionOnlyEngine for inspection commands]
    Facade --> Actual[omniattach library]
    Actual --> Bundle[Bundle owns scratch data]
    Bundle --> Export[Export to new durable directory]
    Export --> JSON[Success envelope on stdout]
    Probe --> JSON
    XML --> JSON
    Cap --> JSON
    Plan --> JSON
    Runtime[Shared cancellation and policy] --> Facade
    Progress[Facade progress] --> Stderr[stderr NDJSON or text]
    Errors[Typed CLI errors and exit codes] --> Stderr
```

```mermaid
sequenceDiagram
    participant Caller
    participant CLI
    participant Facade
    participant Disk
    Caller->>CLI: argv, no shell, no implicit network
    CLI->>CLI: validate options and new output destination
    CLI->>Facade: configured request and execution context
    Facade-->>CLI: owned conversion bundle
    CLI->>Disk: bundle.export(new_directory)
    alt Export succeeds
        Disk-->>CLI: manifest.json and declared assets durable
        CLI-->>Caller: one JSON success on stdout, exit 0
    else Conversion or export fails
        CLI-->>Caller: JSON error on stderr, nonzero exit
    end
```

### Boundaries

`args.rs` owns argv. `service.rs` owns request building, dispatch and the Engine interface. `facade.rs` is the only bridge to the `omniattach` facade. `tables.rs` implements the `pdf-tables`, `pdf-table`, `pdf-tables-all` and `pdf-equations` commands with `omniattach::documents`. `probe.rs` (the library's `detect_prefix`) and `xml.rs` provide inspection without conversion. `error.rs` maps errors to stable codes and exit codes. `runtime.rs` holds the cancellation state; `main.rs`, not the library, installs signal handling.

Only the facade converts files; the CLI has no conversion code of its own. The `omniattach` library is always linked; without default features only the portable text/Markdown route is registered. The `Engine` trait lets tests replace the facade with doubles.

The capability output describes registered contracts, never installed tool health. Registering external contracts is separate from conversion permission. XML path statistics use their own CLI schema (`omniattach-cli/xml-probe/0.1`).
