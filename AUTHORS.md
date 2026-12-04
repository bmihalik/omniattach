# Authors

`omniattach` was created and directed by Bela Istvan MIHALIK, with AI-assisted
architecture, implementation and documentation from [Perplexity](https://www.perplexity.ai/).

## Bela Istvan MIHALIK

- **Project owner and architect:** Conceived the project, defined the conversion
  requirements from `ragdbman`, set the direction of the code base (including
  folding the early multi-crate workspace into one library crate and one CLI
  application), reviewed the changes and verified builds and releases.

## Perplexity

- **AI engineering assistant:** Worked out the design under the project owner's
  direction: first a multi-crate workspace, then its consolidation into the single
  `omniattach` crate (documents, backends and model store as feature-gated
  modules sharing one error, limits and format type) and the `omniattach-cli`
  application. Generated the Rust implementation, test suites, CLI interface and
  documentation, and carried out the refactors and cleanups.

Third-party crates, external tools and models retain their own licenses.
See [LICENSE](LICENSE) and [NOTICE](NOTICE).
