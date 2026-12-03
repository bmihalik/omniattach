# Security and fidelity boundary

The facade orchestrates trusted converters; it does not sandbox code or verify semantic conversion accuracy.

Implemented: private staged file copies, bounded source reads, source hashing, conservative routing diagnostics, explicit format/goal selection, ambiguity errors, external-execution opt-in, cooperative token/deadline checks, no failure fallback, checked declared output paths, symlink/traversal rejection, output count/total bytes checks and explicit artifact export.

Not implemented: hardlinks/filesystem-race protection from same-user malicious code, cgroups/containers, network denial, syscall/file-access isolation, live scratch-disk quota, in-process memory limits, arbitrary JSON output size caps, forced interruption of in-process parsers, tool/model installation, dependency advisory audit, corpus fidelity benchmarks or prompt-injection filtering.

Source symlinks resolving to regular files are allowed. The source is staged to a neutral basename, so external sidecars/resources are not copied. Staging hashes the copied bytes, but it does not lock the original file against concurrent writers. Original basenames, temporary paths, payloads, warnings and progress error strings may contain sensitive content. Staged output has a lifetime tied to Bundle; temporary directory deletion is best effort.

Converter callbacks, document extractors, progress observers, route declarations and backend options are trusted deployment code. They can bypass cooperative checks. A converter can write undeclared files until scratch cleanup. Output validators run after converters finish and assume no concurrently malicious filesystem modification.

Facade manifests are immutable through the public result API, but files can still be modified through exposed paths. Export checks declared sizes; it does not hash artifacts or provide transactional/atomic directory writes. Source byte hashes are not complete cache identities; tool/model/configuration versions must be included by any downstream cache.

Pipeline intermediate identities are recorded explicitly. Rendering or re-extracting a converted Office file changes the source identity, and original regions may not map exactly. Never claim original PDF/Office page or table provenance by reinterpreting rendered Markdown. OCR scores and ASR text remain backend outputs, not medical/hazard-analysis correctness evidence.

## Document parsers

The `documents` module is local synchronous code, not an OS sandbox.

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

Limits do not make the process memory-safe from exhaustion. HTML/Calamine/PDF parsing can allocate internally; declared archive sizes are not a verified cumulative decompression meter for every dependency; PDF stream bounds are per stream, not process totals. Output serialization creates additional allocations. There is no deadline, cancellation, global output-byte cap or process memory budget in this release. Configure an isolated worker, OS memory/CPU limits and application-level timeouts for untrusted uploads. Reassess dependency advisories before deployment; no vulnerability audit was performed.

Markdown escaping avoids directly emitting raw HTML from ordinary text, but it is not a universal sanitization guarantee for every consumer. Converted documents can still carry prompt-injection instructions. Treat their content as untrusted data, not application/system instructions. Do not interpret it as executable code.

Feature `office` parses macro-enabled workbooks as data but never executes macros. Rendered CSV can expose formulas as text from malicious input; enable presentation escaping when opening exported data in spreadsheet applications, and retain canonical values separately.

## External tools

This is an execution library, **not an OS sandbox**.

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
