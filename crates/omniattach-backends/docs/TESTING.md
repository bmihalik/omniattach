# Testing

```sh
cargo test -p omniattach-backends
cargo clippy -p omniattach-backends --all-targets -- -D warnings
# Native smoke tests: need ffmpeg, ffprobe, pdftotext and LibreOffice on PATH.
cargo test -p omniattach-backends --test native_tools -- --ignored --test-threads=1
```

The default run uses injected runners and real local Unix programs; the five
native-tool tests are ignored unless asked for.

Native smoke coverage:

1. FFmpeg normalizes a generated stereo 44.1 kHz tone; FFprobe confirms mono 16 kHz PCM s16le.
2. Scene-cut extraction of generated black/white video returns frame times 0 and 1000 ms.
3. Interval extraction returns 0, 500, 1000 ms under a three-frame cap and reports the cap diagnostic.
4. Poppler extracts text from a generated two-page PDF and preserves a blank second page.
5. LibreOffice Impress converts a generated flat OpenDocument presentation to PDF in a private profile; Poppler confirms the text survives.

Generated media/PDF documents here are deterministic **test fixtures**, not measurements or corpus benchmarks. They establish command/data plumbing, not general conversion accuracy. Writer conversion (RTF, DOC) has no native smoke test.

Contract tests use injected runners for LibreOffice expected-output failure/success, whisper.cpp model/argv/JSON handling, Tesseract language/TSV handling and custom Markdown/transcript/file results. These are not actual OCR or ASR inference runs. No Whisper model was downloaded and no speech recognition accuracy is claimed. Actual Tesseract word recognition was not executed. No native Marker/MinerU/faster-whisper or Windows/macOS run was performed.

Process tests execute real local Unix programs to check argument literalness, dual-stream capture, failures/missing tools, pipe-byte caps, cancellation before/during execution, timeout with inherited pipes, descendant cleanup, strict UTF-8 and environment overrides. Shell is used **only as an explicitly selected test program**, not by production adapter command construction.

Artifact tests verify private lifetime/cleanup, source staging, export without source leakage, input/individual/total output limits, relative path enforcement, symlink rejection, final size validation, registry duplicate handling and explicit selection. This is regression coverage, not proof of hostile input isolation.
