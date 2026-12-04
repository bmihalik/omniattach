# Authors

`omniattach` was created and directed by Bela Istvan MIHALIK, with AI-assisted
design, implementation and documentation from [Perplexity](https://www.perplexity.ai/).

## Bela Istvan MIHALIK

- **Project owner and architect:** Conceived omniattach as a local converter that
  turns documents and media into structured, source-traceable input for LLM and
  RAG pipelines, and defined its conversion requirements from `ragdbman`.
- **Product direction:** Chose the formats and features to support, including the
  requirement that PDF to Markdown keeps the visual line structure so downstream
  de-hyphenation can rejoin words, and started the PDF floating-element work that
  became the table and equation extractors.
- **Design decisions:** Set the shape of the code base: one library crate with
  feature-gated modules, a separate CLI application, a small and explicit API, and
  a compact documentation set.
- **Validation and releases:** Tested the converters on real documents and ebooks,
  reported the problems found, reviewed the changes, and owns formatting,
  versioning and releases.

## Perplexity

- **AI engineering assistant:** Under the project owner's direction, designed and
  wrote the Rust implementation: the conversion facade with explicit routes and
  policy, the in-process parsers (Office, ODF, ebooks, PDF text, tables, equations
  and images, HTML, CSV, JSON, XML), the external tool adapters, the model store
  and the `omniattach-cli` application.
- **Quality and documentation:** Wrote the test suites, the evaluation and corpus
  tools, the source code comments and the documentation, and carried out the API
  reviews and refactors the project owner asked for.

Third-party crates, external tools and models retain their own licenses.
See [LICENSE](LICENSE) and [NOTICE](NOTICE).
