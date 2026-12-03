# MinerU and Marker facade integration

Enable omniattach's backends feature. Register configured adapters with `OmniAttach::builder().mineru(backends::MinerU::default())` or `.marker(backends::Marker::default())`, then `build()`. Use `.runner(...)` to inject a runner for tests or services. Registration does not probe, install or start tools. `external_tools()` and the document routes do not include these model-based routes.

The mineru and marker routes accept PDF with Extract, Markdown, PdfLayout or PdfScientific goals. Goal names do not certify model accuracy. They do not produce canonical Table objects. Select .with_route("mineru") or .with_route("marker") and set Context::default().with_external(true). Multiple permitted routes remain an ambiguity error; no automatic fallback or region-level hybrid dispatch is added. Configure all model/tool options on the backend instance. Nonempty request.options, including dehyphenation, are rejected.

Unlike generic ExternalAdapter, the dedicated adapter copies each result/path to layout/result/path. It retains Markdown/JSON/image bytes and relative paths, validates transferred lengths and SHA-256 hashes, and keeps files alive after the backend workspace drops. It leaves the existing generic adapter and legacy Office exports unchanged.

The omniattach/layout-package/1 payload provides markdown_artifact and backend-to-export artifact mappings with hashes. Generated Markdown TextFragment.location also identifies its base artifact. Resolve image links relative to that Markdown file, not the export root or concatenated plain_text(). The nested omniattach-backends/0.1 payload remains backend-relative; the new mapping is the facade file interface. Source identity at the facade level refers to the original input.

Use the example without a custom wrapper:

```sh
cargo run -p omniattach --features backends --example layout_pdf -- mineru-sdk book.pdf new-export /opt/mineru/bin/python
cargo run -p omniattach --features backends --example layout_pdf -- mineru-legacy book.pdf legacy-export /opt/mineru/bin/mineru
cargo run -p omniattach --features backends --example layout_pdf -- marker book.pdf marker-export /opt/marker/bin/marker_single
```

The CLI has no flags for these routes; use the library builder or the example. Install the matching upstream package/models yourself. The current SDK and historical CLI contracts are distinct; see the backend guide. Upstream processes may download models or use configured network services. No real-tool/GPU compatibility or layout quality is certified. Producer JSON is opaque, not a normalized universal region schema.

Tests: `cargo test -p omniattach --features backends --test layout_commands` (tool commands) and `--test layout_backends` (facade routes); they use fake runners, not real inference.

## Tool commands

MinerU and Marker are explicit PDF-to-Markdown adapters with relocatable output packages. The facade builder provides `mineru(...)` and `marker(...)` and preserves their packages through export (see above). Use those dedicated registrations rather than the generic ExternalAdapter, which retains its independent asset-renaming contract. Native PDF defaults are unchanged.

### Explicit invocation profiles

MinerU::default() uses python3 with mineru.parser.parse and ParseResult.save(FileBasedDataWriter). Set tool.program to the interpreter in the installed MinerU environment. This uses the complete SDK-save package, not the budgeted mineru parse command. MinerU::new(MinerUProfile::LegacyPipeline) uses historical mineru -p INPUT -o OUT -b pipeline. Profiles are explicit contracts, not universal version detection or automatic fallback.

Marker::default() invokes marker_single INPUT --output_dir OUT --output_format markdown. Optional Fast/Balanced mode and force_ocr map to corresponding flags; no use_llm flag is enabled. Match these options to the installed version. Configure runtime/model environment with Tool.env. No registration invokes a process or downloads models; conversion invokes upstream code, which may download models or access configured services. Configure offline behavior upstream and use OS isolation as needed.

### Output contract

Exactly one Markdown file must exist under out/, unless output.markdown_path explicitly selects one. All accepted Markdown is validated. Markdown, JSON and common raster image files are copied under result/ with the relative tree intact. Unsupported/debug files (including generated PDFs, SVGs, binaries and logs) are skipped with a count diagnostic. JSON is syntax-validated and retained verbatim, not interpreted as a universal layout schema; JSON-internal references and semantics are not validated.

Markdown inline/reference images and links, HTML img src and anchor href are checked with percent decoding. Missing local assets, output-root escapes, unsafe URI schemes, remote images, srcset and unsupported resource-bearing media tags fail explicitly. Normal HTTP(S)/mailto/tel hyperlinks remain without fetching. This is not HTML/CSS sanitization or arbitrary embedded-resource extraction. Image MIME types follow extensions, not decoding. Sanitize untrusted rendered output downstream.

metadata.layout_package.markdown_asset gives the Markdown base path; sha256 records retained-file hashes. Resolve relative images from that artifact's directory. Generated text/producer JSON do not invent authoritative original page/region provenance. Original input hashes are preserved. The facade adds a separate exported-path mapping and verifies hashes during copying.

Symlinks, nonregular output and nonportable names are rejected. Depth is capped at 32; scan entries at 4 * artifact_count + 32; accepted bytes/count obey artifact limits. These are postprocess acceptance bounds, not live disk/RAM quotas, a race-proof filesystem sandbox or a whole-job CPU deadline. Cancellation is checked during scanning/Markdown processing; subprocess invocation retains existing runner limits.

Injected-runner tests cover command contracts, nested images/JSON, export lifetime, references/HTML, empty/missing/ambiguous output, path rejection, symlinks, budgets, cancellation and process failures. Facade tests cover exported relative links, source identity, permissions and explicit selection. Fixture image bytes validate copying, not image decoding. Real MinerU/Marker inference is not part of the test suite.
