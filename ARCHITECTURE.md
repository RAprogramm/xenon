# Architecture

High-level architecture of Xenon, a Rust management CLI for the
Halogen Flash Server (local LLM inference on AMD Strix Halo).
One binary runs the server in a Podman container, switches models,
manages NPU sidecars, serves presets, checks updates, provides a
voice loop, and exposes the models over MCP.

## Directory layout

Cargo workspace: root package `xenon` (lib + bin), plus
`crates/xenon-models`, `crates/xenon-voice`, and `mandara`.

- `src/main.rs`, `src/lib.rs` — binary entry and 30 public modules.
- `src/cli/` — argument parsing (`args.rs`, `args/{models,server,tools}.rs`),
  the dispatcher (`main.rs`), per-command `handlers/` (server, models,
  model_table, status_view, npu, machine, preset, doctor, widget, voice,
  search, setup, integrations, config, knowledge, dev, log, version),
  terminal output (`output/`), spinner, reports.
- `src/config/` — `config.env` KEY=value loader/validator (`loader/`),
  declarative field groups (`fields/`), machine state (`state.rs`),
  SearXNG config (`search/`), image references (`images.rs`).
- `src/server/` — container lifecycle: `run/` (preflight, startup,
  signals), `use_cmd/` (model-switch flow), `status/` (health, metrics,
  tables, JSON report), `stop.rs`, `npu_serve.rs`, `crash_guard.rs`,
  `metrics.rs`, `probe.rs`, `search.rs` (SearXNG sidecar).
- `src/registry/` — model registry: `models.rs` (single source of truth
  for model definitions), `upstream/` (live reads of GHCR tags, Hugging
  Face weights, NPU manifests, with cache + embedded fallback),
  `container/` (Podman spec), `npu/` (device/model shapes),
  `state.rs` (last-used model, per-model state).
- `src/weights/` — download engine: `downloader/` (hf tools, `curl`
  fallback), `hf_api.rs` (synchronous `ureq` client), size/freshness
  math, quant rules, progress bars.
- `src/npu/` — NPU sidecar serve/stop, IOMMU/fabric-clock gates
  (`host/`), autostart, probe, manifest cache.
- `src/refresh/` — `upgrade` scopes: engine image pull/prune, model
  quant switch, NPU sidecars, CLI self-rebuild, stale-folder sweep.
- `src/setup/` — `xenon init` bootstrap: preflight, prompts,
  `config.env` writer with backup, weights download, integrations.
- `src/models/` — models table rendering and model commands
  (install/remove/use/detail).
- `src/voice/` — voice talk loop: mic → Flash model → speaker, with
  NPU speech models; the agent tool loop lives in `agent.rs`.
- `crates/xenon-voice/` — the voice I/O library behind the `voice`
  feature: `audio.rs` (capture/playback, `cpal`, echo cancellation via
  `sonora`), `vad.rs` (Silero VAD endpointing, ONNX via `ort`),
  `duplex.rs` (always-open listener thread).
- `src/knowledge/` — local knowledge base of scraped upstream docs
  (fed by `xenon learn`).
- `src/integrations/` — Claude Code / OpenCode plugin wiring, shell
  env, hooks (`claude.rs` syncs the client config after a switch).
- `src/dev/` — git hooks, pre-push checks, CI, changelog, release,
  sync, readme generation.
- `src/testing/` — stand-in binaries so tests run against a binary
  named `podman`/`curl`.
- `src/mcp.rs` — MCP stdio server over the models: dedicated task
  tools plus the `route` tool (any `/v1/...` path, any JSON body — the code
  mode), built on `src/mcp/client.rs`.
- Top-level modules: `observe.rs` (the `tracing` layer: a JSON-lines journal
  under the log directory, an `EnvFilter` from `XENON_LOG`/`RUST_LOG`, stderr
  view when a filter is named),
  `error.rs` (`AppError`/`AppResult`),
  `preset.rs`/`preset_check.rs` (serve presets, TOML), `control.rs`
  (serialized machine control), `completions.rs`, `paths.rs`,
  `http.rs`, `notify.rs`, `podman.rs`, `voice.rs`, `term.rs`
  (terminal detection), `size.rs`, `time.rs`, `hash.rs`, `protocol.rs`.
- `crates/xenon-models/` — shared data-layer crate: model catalog,
  status document, rate-window math, GPU telemetry.
- `crates/xenon-voice/` — the voice I/O library (see above); a
  standalone crate so the audio stack builds and tests on its own.
- `mandara/` — `mandara-hfh`, a cdylib WASM plugin (wit-bindgen)
  rendering server status/log as a bar item / desktop widget; reads
  `status.env`/`log.txt` written by `xenon widget`.
- `docs/` — how-it-works, troubleshooting, audit. `tests/` —
  integration tests using the stand-ins. `.claude-plugin/`,
  `.claude/`, `.opencode/` — agent plugin configs.

## Key types and relationships

No custom `pub trait` definitions exist; abstraction is via enums and
derive macros (`clap`, `serde`, `masterror::Error`, `rmcp` tool macros).

- `Cli { command: Option<Commands> }` — `src/cli/args.rs`. `Commands`
  enum: Status, Start, Stop, Model, Search, System, Init, Version,
  Doctor, Preset, Update, Upgrade, Log, Widget, Voice, Mcp, Learn,
  Completions, Config, Integrations, Hook, Dev. `effective_command()`
  defaults to Status.
- `Config` (`src/config/model.rs`, ~100 `Option<T>` fields) — loaded
  from `config.env` with environment overrides; holds bind host/port,
  image/API key/model id, context, NPU settings, sampling knobs,
  engine tuning, `hf_token`, `source_path`.
- `AppError` (`src/error.rs`) — error enum (`ConfigNotFound`,
  `ModelNotFound`, `PodmanError`, `DownloadFailed`,
  `InsufficientResources`, ...). `code()` feeds `--json` output;
  `AppResult<T>` is the crate-wide result alias.
- `ModelKey` (`src/registry/models.rs`) — enum of the models
  (Qwen, Inkling, Flint, Qwen27B, Qwen4_35B); a `clap::ValueEnum`
  with label/image/context/serve-name lookups. `MODEL_KEYS` is the
  catalog list; `ModelRegistry::from_key` merges built-in defaults
  with the upstream catalog. `ModelState`/`model_state`
  (`registry/state.rs`) reports weights-on-disk vs catalog.
- `crates/xenon-models` — `Model`/`MODELS` (catalog.rs: model,
  task, endpoint, size), `Task` enum (Chat, Decide, Embed, Rerank,
  Moderate, Guard, ...), `StatusDocument` (status.rs: parsed from the
  widget's `status.env`), `Telemetry`/`GpuTelemetry` (telemetry.rs:
  amdgpu sysfs reads). Shared by the main crate and MCP server.
- `McpServer` (`src/mcp.rs`) — holds `Arc<Config>` and an
  OpenAI-shaped `LocalServer` HTTP client; `#[tool_router]` macro
  implements rmcp's `ServerHandler`.

## Control flow

Entry gates in `src/main.rs::main` (tokio), in order:

1. Restore SIGPIPE default (safe piping under `panic = "abort"`).
2. Dynamic shell completions (`clap_complete`) — exits if invoked as
   a completer.
3. Test stand-in mode: argv[0] of `podman`/`curl` → test double
   (`src/testing/`).
4. Dev hooks mode: invoked as a git hook → run the hook
   (`src/dev/hooks.rs`).
5. Normal CLI: parse `Cli`, call `xenon::cli::main::run`.

`cli/main.rs::run` loads `Config` per command, refreshes the upstream
registry cache in the background (unless the command refreshes it
itself), then dispatches to `handlers/*`. Non-terminal runs raise a
desktop notification on error (`notify.rs`).

**Start** (`handlers::server::start`): resolve autoload model from
`registry::state` (last-used, gated by `halogen_autoload_model`),
check `model_state`; if weights exist, Start is a wrapper over the
`model use` flow, otherwise start the server bare (`npu_serve.rs`).

**Model Use** (`handlers::models::run` → `server::use_model`,
`src/server/use_cmd/switch.rs`): resolve target key (reject
ambiguity), crash-guard, then either detached
`server::run::run_model` (preflight, weights check, container start,
wait for endpoint) or attached flow (`ModelRegistry::from_key`,
`ensure_installed`, `prepare_switch` stopping the old model,
`launch::spawn_start`, poll until the engine answers). On success:
`set_last_used_model` and `integrations::claude::sync_claude_config`.

## Data flow

- Config: `config.env` (data, never evaluated) at `~/.config/xenon/`
  (`XENON_CONFIG` overrides the path), with environment taking
  precedence; serve presets are TOML (`preset.rs`) and apply on the
   next start. `config set` rewrites one key atomically. Runtime
   machine state lives separately in `state.env`. Reads of the
   machine-level file are tolerant: an unknown key warns and is
   skipped; the strict loader that refuses one exists for callers
   that must reject an invalid file outright.
- Registry: upstream (GHCR tags, HF weights, NPU manifests) is read
  live with a ≤24 h cache and an embedded build-time snapshot
  fallback; merged into `ModelRegistry` definitions.
- Weights: HF API (`ureq`, synchronous) resolves quant/checkpoint
  metadata; downloads via hf tools or `curl` fallback; sha2 checksums
  verify; sizes computed against the host-memory floor.
- Server: Podman container on a fixed port (8731) serving the
  OpenAI-shaped API behind a stable model alias, so client configs
  never change on a model switch.
- Widget: `xenon widget --timer` writes `status.env`/`log.txt`; the
  Mandara WASM plugin parses them via `xenon_models::StatusDocument`.
- Observability: every command spans a `command` run in the JSON journal
  (`~/.local/state/xenon/logs/xenon.jsonl.*`); failures carry their stable
  `code` field, and a panic hook writes one line by hand because the binary
  aborts. The CLI message helpers (`src/cli/output/text.rs`) and the voice
  crate's notes record every line they print on the terminal into the journal
  as well; the stderr view leaves those targets out, so no line prints twice.
  `XENON_LOG=debug` adds a readable stderr view. The MCP `events`
  tool (`src/mcp/events_tool.rs`) reads the journal back for the agent; the
  doctor warns when request records would keep the prompt text.
- MCP: agents call `models` first for discovery, then task tools that
  post JSON to the local engine routes; control tools call into the
  crate's own modules. `--json` CLI output uses `schema_version`,
  raw units in field names, and stable error codes.

## Design decisions

See `DECISIONS.md` (D1–D11). Highlights:

- Rust-only; patterns ported from hal0, not its architecture.
- Stable client-side model alias — switches never rewrite client
  configs (D3).
- Settings are env-var, startup-only; precedence environment >
  preset > settings file.
- Single model, single port; no multi-slot arbitration, no SQLite
  registry, no web dashboard (D10).
- NPU catalog is data; presets own a memory budget —
  sum(NPU sizes) + weights + KV pool + host reserve ≤ RAM (D8).
- Stop/start switching with 60 s grace; `--rm` containers, no digest
  pins (D5, D9).
- Upstream facts auto-refresh in the background; applying updates is
  always manual (D6).
- One check gate everywhere: terminal, git hooks, and CI all run
  `xenon dev check` (rustfmt nightly, clippy `-D warnings`,
  `cargo test --all-features`, `cargo doc`; the `--full` run adds
  `cargo deny check`, coverage, and the tool gates).
- Blocking work never runs on runtime threads: signal forwarding uses
  `libc::kill`, and podman/health probes go through `spawn_blocking`
  (`running_model_key_async`).
- Conventional commits generate CHANGELOG.md (git-cliff), the plugin
  version, and releases (`xenon dev release`).
- Message style discipline per `MESSAGE_STYLE.md`; terminology:
  "Halogen Flash", "Xenon", "model".

## Dependencies

- `clap` + `clap_complete`/`clap_complete_nushell` — CLI parsing and
  dynamic completions.
- `tokio` — async runtime; `reqwest` (rustls) for async HTTP;
  `ureq` for synchronous HF API calls (works inside and outside
  tokio).
- `rmcp` — MCP stdio server (`src/mcp.rs`); `schemars` for tool
  parameter schemas.
- `podman` via subprocess (wrapped in `src/podman.rs`,
  `registry/container/`) — server and SearXNG sidecar containers.
- `masterror` — error infrastructure (`AppError`).
- `serde`/`serde_json`/`toml` — config, presets, JSON contracts.
- `cpal`, `hound`, `sonora`, `rubato`, `ort` — the `xenon-voice`
  crate: capture, WAV I/O, playback/resampling, ONNX inference.
- `libc` — direct syscalls (`statvfs`, `kill`) without subprocesses.
- `scraper` — doc scraping for the knowledge base.
- `comfy-table`, `indicatif` — tables, progress bars.
- `sha2`, `hex` — weight checksums; `notify-rust` — desktop error
  notifications; `which` — locate external binaries (through
  `cli::output::have`); `num-traits` — lossless byte→gibibyte casts;
  `dirs`, `tempfile`, `url`, `flate2`, `tar` — paths, temp files,
  archives.
- Release profile: LTO, `codegen-units = 1`, strip, `panic = "abort"`;
  MSRV 1.100; nightly rustfmt (max_width 99).

## Entry points

- **CLI**: `src/main.rs` → `cli/main.rs::run` (default command is
  Status). Setup via `xenon init`, then `xenon start`/`stop`,
  `xenon model use`.
- **MCP server**: `xenon mcp` → `src/mcp.rs::run`, stdio transport.
- **Voice loop**: `xenon voice` → `src/voice.rs` + `crates/xenon-voice`.
- **Widget runtime**: Mandara loads the `mandara` WASM cdylib
  (`mandara/src/lib.rs`), which reads files produced by
  `xenon widget`.
- **Tests**: integration tests in `tests/` run against the
  `src/testing/` stand-ins selected by argv[0].

## Instructions for agents

When you discover new architectural information about this
codebase, add it to this file so future explorations start
with the full picture. Keep the document under ~300 lines
of code total. Keep entries concise and link to specific source files.

### Module size

A logical submodule holds 150 to 200 pure lines. Pure lines exclude
doc blocks and `#[cfg(test)]` tests, so the measure is
`cargo qual lines <path>` and never `wc -l`. Cut by cohesion rather
than by length: a submodule owns one concern, and a submodule below
the floor is right when a second concern would drag in something
incoherent.

A file past the ceiling splits into a folder named after it. The
split parts move into that folder; the named file keeps the general
part and the `mod` declarations, which sit after the import block.

`cargo qual split --pure-lines` drafts the cut, but it clusters by
size and names modules `functions` and `small_items`. Its own
defaults are 1000, 500 and 300 lines and say nothing about this
target, so the draft is re-cut and renamed by hand.