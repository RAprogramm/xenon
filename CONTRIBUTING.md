# Contributing

Thank you for your interest in Xenon. The project welcomes contributions of every size — bug fixes, new commands, documentation, and tests. The maintainers, the developers and engineers behind the project, are open to help: open an issue with your question and you will get an answer.

## Getting set up

The build needs the Rust toolchain pinned in `rust-toolchain.toml` and the cargo tools the gate runs: `cargo-nextest`, `cargo-llvm-cov`, `cargo-deny`, `cargo-quality`, and `typos`. Install the licensing and workflow linters too: `reuse`, `actionlint`, `yamllint`, and the nightly rustfmt. Then point the clone at the repository hooks, once per clone:

```bash
git config core.hooksPath .githooks
```

## Before you commit

Run these checks locally:

1. `cargo +nightly fmt --check`
2. `cargo clippy --all-targets --all-features -- -D warnings -W clippy::pedantic -W clippy::nursery`
3. `cargo qual check`
4. `cargo nextest run --all-features`
5. `cargo doc --no-deps --all-features`
6. `cargo build --release --all-features`
7. `cargo deny check`
8. `reuse lint`

The `.githooks/pre-push` hook runs the full gate in the same order as CI — these checks plus coverage, benchmarks, `actionlint`, `yamllint`, and `typos` — so a green local push is a green CI run. A failed check stops the push before anything leaves your machine.

## Commits and releases

- Use conventional commit subjects: `fix`, `feat`, `chore`, `docs`, `ci`, `refactor`, or `test`, with a colon after the type. For example: `fix: keep the replaced binary as a recovery anchor`.
- Never hand-edit the version in `Cargo.toml` or the changelog in `CHANGELOG.md`. When the plugin payload changes, CI raises the plugin version once, and the changelog is regenerated from the commit history.
- Do not create new git tags. Releases are driven by the version commits CI makes on the main branch.

## Code conventions

- Comments in Rust code use `///` or `//!` only. `//` comments are not allowed outside `#[cfg(test)]` modules.
- Keep modules small: aim for 150–200 pure lines per logical submodule, excluding docs and unit tests. Split a module when it grows past that.
- Keep `README.md`, `CHANGELOG.md`, `troubleshooting.md`, and `TODO.md` truthful. When behavior, commands, configuration, or structure changes, update these files in the same change.
- Follow `MESSAGE_STYLE.md` for every text the user sees in the terminal: messages, prompts, and errors.
- Never hardcode facts about a model — architecture, parameter count, quantization, context length, or modalities. They come from the artifacts that state them: the conversion manifest, the model config, and the running server's model list.
- Every engine parameter carries its own doc comment stating what it bounds. Do not conflate parameters or share one comment across several.
- New files carry SPDX license headers. The project is MIT-licensed; `reuse lint` runs in the gate and fails on a missing header. Markdown files are covered by `REUSE.toml` and need no header.

## Testing

The test suite runs with `cargo nextest run --all-features`. Integration tests in `tests/cli.rs` run the real binary against the stand-ins in `xenon::testing`, each in its own sandbox directory — follow that pattern for new CLI tests. Bug fixes land red-to-green: add a test that fails before the fix, then fix the bug.

## Questions

Open an issue. The maintainers read every issue and are glad to help you land your change.