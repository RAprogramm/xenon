- When documenting anything, use Microsoft Style Guide. Be direct, crisp, document what the app does, no need to document what the app doesn't do or used to do.

- Keep README.md, CHANGELOG.md, troubleshooting.md, and TODO.md accurate and up to date with the actual code and plugin code. When behavior, commands, configuration, or structure changes, update these files in the same change so they remain truthful.

- You can commit changes when needed, but never push unless the user tells you to

- If in doubt about what the user wants or how to word things, ask the user instead of guessing

- For any text the user sees in the terminal (messages, prompts, errors), follow [MESSAGE_STYLE.md](MESSAGE_STYLE.md)

- No hardcoded facts about a model in the source. A model's architecture, parameter count, quantization, context length, and modalities come from the artifacts that state them: `conversion-manifest.json`, `config.json`, and `tokenizer/generation_config.json` in the weights folder, and the running server's `/v1/models` for the figures it is serving. A curated table in the code, a number scraped out of a prose card, and a constant per model are all wrong, because they disagree with the engine and go stale the moment an author ships a new quantization.

- Every engine parameter carries its own description in the code, and the code never conflates two of them. `HALOGEN_CTX` bounds one request; `HALOGEN_KV_POOL_POSITIONS` is how many attention positions stay resident across all conversations and is the memory knob; `HALOGEN_KV_SLOTS` is how many conversations generate at once. Each gets its own doc comment stating what it bounds, and a value is read from the model the server runs, never assumed from another parameter or from a constant.

- The release follows the work: a batch of commits lands first, then CI raises the plugin version once when the payload the marketplace serves changed — inside `0.*.*` until this is production, and the changelog is regenerated from the history. The pre-push hook (`.githooks/pre-push`, wired with `git config core.hooksPath .githooks`) runs the same gate CI runs; the full gate belongs to the end of the work and to CI. Do not hand-edit `Cargo.toml` versions.
