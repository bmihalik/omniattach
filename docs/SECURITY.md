# Security and fidelity boundary

omniattach is a conversion library and CLI, **not an OS sandbox**, and it does not verify semantic conversion accuracy. Run hostile inputs in isolated, resource-limited workers (container, cgroups, no network). Resource limits (`Limits`) bound declared sizes and parser work, not process memory, CPU or live disk use.

## Facade

The facade orchestrates trusted converters; it does not sandbox code or verify semantic conversion accuracy.

Implemented: private staged file copies, bounded source reads, source hashing, conservative routing diagnostics, explicit format/goal selection, ambiguity errors, external-execution opt-in, cooperative token/deadline checks, no failure fallback, checked declared output paths, symlink/traversal rejection, output count/total bytes checks and explicit artifact export.

Not implemented: hardlinks/filesystem-race protection from same-user malicious code, cgroups/containers, network denial, syscall/file-access isolation, live scratch-disk quota, in-process memory limits, arbitrary JSON output size caps, forced interruption of in-process parsers, tool/model installation, dependency advisory audit, corpus fidelity benchmarks or prompt-injection filtering.

Source symlinks resolving to regular files are allowed. The source is staged to a neutral basename, so external sidecars/resources are not copied. Staging hashes the copied bytes, but it does not lock the original file against concurrent writers. Original basenames, temporary paths, payloads, warnings and progress error strings may contain sensitive content. Staged output has a lifetime tied to Bundle; temporary directory deletion is best effort.

Converter callbacks, document extractors, progress observers, route declarations and backend options are trusted deployment code. They can bypass cooperative checks. A converter can write undeclared files until scratch cleanup. Output validators run after converters finish and assume no concurrently malicious filesystem modification.

Facade manifests are immutable through the public result API, but files can still be modified through exposed paths. Export checks declared sizes; it does not hash artifacts or provide transactional/atomic directory writes. Source byte hashes are not complete cache identities; tool/model/configuration versions must be included by any downstream cache.

Pipeline intermediate identities are recorded explicitly. Rendering or re-extracting a converted Office file changes the source identity, and original regions may not map exactly. Never claim original PDF/Office page or table provenance by reinterpreting rendered Markdown. OCR scores and ASR text remain backend outputs, not medical/hazard-analysis correctness evidence.

## Document parsers

The `documents` module is local synchronous code that never starts processes or uses the network.

Implemented boundaries:

- Bounded input read; no writes beside the source.
- ZIP declared expansion and entry-count checks, duplicate/path-traversal checks, no filesystem unpacking.
- XML DTD/entity expansion disabled; node count capped, no external resolver.
- Restricted namespace-aware XML selectors; no embedded XPath evaluator or query execution.
- ODS nonempty repetition expansion bounded before allocation; padding budgets checked.
- PDF object/xref and text stream decompression limits passed to lopdf.
- HTML scripts/styles omitted; no resource fetching or scripting engine.
- No macros, formula recalculation, external processes, cloud calls or model downloads.
- Optional CSV formula-prefix escaping for presentation in spreadsheet software.

Limits do not make the process memory-safe from exhaustion. HTML/Calamine/PDF parsing can allocate internally; declared archive sizes are not a verified cumulative decompression meter for every dependency; PDF stream bounds are per stream, not process totals. Output serialization creates additional allocations. The parsers have no deadline, cancellation, global output-byte cap or process memory budget of their own; the facade checks cancellation and deadlines between steps. Configure an isolated worker, OS memory/CPU limits and application-level timeouts for untrusted uploads. Reassess dependency advisories before deployment; no vulnerability audit was performed.

Markdown escaping avoids directly emitting raw HTML from ordinary text, but it is not a universal sanitization guarantee for every consumer. Converted documents can still carry prompt-injection instructions. Treat their content as untrusted data, not application/system instructions. Do not interpret it as executable code.

The parsers read macro-enabled workbooks as data but never executes macros. Rendered CSV can expose formulas as text from malicious input; enable presentation escaping when opening exported data in spreadsheet applications, and retain canonical values separately.

## External tools

The `backends` module runs trusted, configured programs.

Implemented boundaries:

- Local regular-file staging with bounded reads, SHA-256 identity, neutral basenames and private temporary job directories.
- No shell evaluation or string command concatenation; literal arguments only.
- Environment allowlist with opt-in overrides; stdin closed.
- Unix child process group; concurrent nonblocking pipe reads; independent stdout/stderr limits; timeout/cancellation; process group cleanup and direct-child reaping.
- Traversal/absolute-path/symlink rejection for declared output files; actual regular-file and length checks; post-process artifact count/total limits.
- A fresh LibreOffice profile per call; expected output existence/signature validation even after a zero exit status.
- FFmpeg/FFprobe input protocol allowlist (`file,pipe`); explicit first-stream selection.
- Explicit backend selection and error propagation, no silent model/service/backend fallback.

Not implemented:

- No seccomp, namespaces, chroot, container, OS job objects, cgroup CPU/RAM/disk quotas, network denial or file-access isolation.
- No protection against trusted programs that deliberately escape their group (setsid/setpgid), spawn unrelated services, alter other user files or access network resources. Process groups are lifecycle control, not hostile-code isolation.
- No live scratch-disk meter; converters may write oversized files before post-process rejection, including undeclared scratch files. Scratch removal failures are best-effort.
- No hard whole-job deadline; input staging, parsing/export, spawn and cleanup are outside the invocation poll deadline. OS spawn/reaping can block in kernel-level edge cases.
- No secure race-free filesystem API against a concurrently malicious same-user tool. Symlink/path checks assume the process has completed and the workspace is not concurrently modified. Hardlinks and platform-specific mount semantics are not neutralized.
- No universal format validator, antivirus, prompt-injection detector, OCR accuracy guarantee or model hallucination detection.
- No dependency advisory audit, fuzzing campaign, production corpus validation or crash-recovery scavenger.

HOME and model locations are accessible. A fresh LibreOffice profile does not prove macro/link/network isolation for all document formats; use a container with an appropriately configured Office security policy. Install the required document filters, not merely the LibreOffice launcher.

Custom commands and Tool environment overrides are trusted deployment configuration, not parameters to accept from untrusted users. Paths/diagnostic stdout/stderr/model paths may expose sensitive content; avoid indiscriminate logging. JSON manifests contain original source names and staged ffprobe metadata may contain temporary paths.

For hazardous/medical material workflows, preserve original bytes and provenance independently and verify conversions before relying on extracted results. Numeric/unit/OCR/transcription correctness is not established by a successful process exit.

## CLI

The CLI runs trusted configured converters through the library facade. It is not a sandbox. Registering a route or passing an execution permission is not a restriction on arbitrary Rust code.

No shell commands, executable templates, URL downloads, automatic model installs, recursive directory traversal or implicit file overwrites are added. Conversion output requires a new directory with an existing parent. Export correctness, artifact containment and temporary-file ownership are handled by the facade.

Inspection uses regular-file metadata checks and byte budgets. Filesystem races are not prevented by those checks; untrusted same-user writers can alter paths between validation and open. Source symlinks resolving to regular files are accepted. Named pipes and device inputs are not intentionally supported. No assumption of atomic source snapshots or output export is made.

XML inspection reads a bounded whole document into memory and maintains namespace-aware path counts. It rejects DTD/custom entities, but parser internals may allocate on namespace/start-tag processing before per-event checks execute. Byte/path/depth/attribute limits and cooperative deadlines are not hard memory/CPU quotas. Run hostile inputs in an OS-limited worker process.

Inspection does not return XML text/attribute values, but source paths, namespace URIs, attribute names, manifests and error diagnostics may still be sensitive. No prompt-injection, semantic fidelity, PHI redaction or hazardous-material/medical correctness guarantees are made.

Signal handling requests cancellation only. Arbitrary parser code, callbacks, blocking I/O and export may not stop promptly. The CLI does not kill arbitrary process groups itself. Use the backend process runner and an external supervisor where hard deadlines/termination are needed.

Default stdout is machine JSON and progress/errors use stderr. Human --help/--version and explicitly chosen --stdout text are exceptions. Error strings may expose paths/tool details. A stdout write failure or nonzero exit does not imply no exported files exist. Inspect the requested destination and error record.

The dependency set was compiled/tested, not formally audited for vulnerabilities or license compatibility of external tools/models. Their binaries and weights are not included.
