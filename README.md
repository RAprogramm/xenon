<p align="center">
  <img src="docs/assets/logo-emblem.png" alt="Xenon" width="480" />
</p>

# Xenon on AMD Strix Halo

**Complete, tested management for [Halogen Flash Server](https://github.com/peonist-ai/halogen-flash-server) and its models — the peonist registry on the GPU, the small models on the NPU — from one CLI.**

One binary runs the server, switches models, checks updates, and watches the host. Validated daily on Ryzen AI Max+ 395 · 128 GB · GPU + NPU · CachyOS.

[![Checks](https://github.com/RAprogramm/xenon/actions/workflows/ci.yml/badge.svg)](https://github.com/RAprogramm/xenon/actions/workflows/ci.yml)
[![CodSpeed](https://img.shields.io/endpoint?url=https://codspeed.io/badge.json)](https://app.codspeed.io/RAprogramm/xenon?utm_source=badge)
[![Validated on](https://img.shields.io/badge/validated%20on-Ryzen%20AI%20Max%2B%20395%20%C2%B7%20128%20GB%20%C2%B7%20GPU%20%2B%20NPU-8A2BE2)](https://www.amd.com/en/products/processors/laptop/ryzen/ai-300-series/amd-ryzen-ai-max-plus-395.html)
[![Engine](https://img.shields.io/badge/engine-Halogen%20Flash%20Server-00A67E)](https://github.com/peonist-ai/halogen-flash-server)
[![Plugin](https://img.shields.io/badge/Claude%20Code-plugin%20%2Fxenon-00A67E)](https://github.com/RAprogramm/ccplugins)
[![License](https://img.shields.io/badge/license-MIT-green)](https://github.com/RAprogramm/xenon/blob/main/LICENSE)

---

Local inference can be intimidating at first. So many engines, so many models, each with a thousand different custom quants.

This repo is a single Rust binary, `xenon`, for running the **Halogen Flash** model registry on a Strix Halo machine — Qwen3.8-Flash-Next, Qwen3.8-27B, Qwen4-35B-A3B, and the previews (Inkling, Flint) — through [Halogen Flash Server](https://github.com/peonist-ai/halogen-flash-server), a [high-performance](#performance) server by [Peonist.ai](https://peonist.ai). The binary guides you through every step: setup, start, stop, model switching, NPU sidecars, web search, and updates — and checks the host before it starts (`xenon doctor`).

**Validated on the maintainer's own hardware:** AMD Ryzen AI Max+ 395 (Strix Halo) with 128 GB unified memory — the big model loads on the Radeon 8060S GPU, the NPU sidecars run on the Ryzen AI NPU (`/dev/accel/accel0`), CachyOS with kernel 7.3. Every path in this binary is exercised daily on exactly this machine.

> This is a **management fork**: every improvement lands here, for comfortable day-to-day control of your own Halogen Flash server. Nothing is sent upstream.

---

## Quick start

### Prerequisites

| Requirement | Notes |
|---|---|
| AMD Strix Halo, 128 GB RAM | — |
| 130 GiB free disk | ~110 GiB of model files, resumable download |
| `podman`, a Rust toolchain | `xenon init` checks both and says what is missing |
| Kernel 6.18.4+ with KFD SVM | `xenon doctor` verifies the kernel, the firmware, and the host before a start |

`xenon system` reads the machine at the moment of the call: the processor, the memory, the graphics, the accelerator, the disk, the kernel and the runtime — then says whether the machine meets what Halogen Flash needs, and how to fix it when it does not. The full report opens `xenon init`; `xenon status` carries one line of it — the memory, the free memory, the free disk and the runtime. The start checks the machine before the server comes up.

### Set up and run

```bash
git clone https://github.com/RAprogramm/xenon
cd xenon
cargo build --release
xenon init         # checks the machine, asks a few questions, downloads the weights
xenon doctor       # the host preflight: kernel, KFD SVM, firmware, GTT, memlock, NPU
xenon model use    # starts the server with the model
```

Stop with `xenon stop`. `xenon model use` runs the server detached and waits until it answers.

### Conversations that survive a restart

The prompt cache persists to disk when `HALOGEN_CACHE_DIR` is set — a follow-up turn after a restart or a model switch resumes in seconds instead of re-reading, byte for byte:

```bash
xenon config set HALOGEN_CACHE_DIR ~/models/halogen/cache   # on
xenon config set HALOGEN_CACHE_DIR ""                       # off — RAM only
```

The directory mounts into the server (`/cache`) and holds about 27 KiB per token of context on a halogen checkpoint (0.9 GB at 32k); a Loom program saves its prefix cache into the same folder. `HALOGEN_CACHE_DISK_GIB` (64, `0` unbounded) bounds that directory and the server removes saves to stay under it; `xenon upgrade` weighs the whole xenon cache folder — the prompt cache, the knowledge base, and the upstream registry cache — against the same figure. When the folder is over the budget and `HALOGEN_CACHE_PRUNE_OLD=1` is set, the upgrade deletes the oldest prompt-cache subtrees first until the folder sits under the budget, and the server removes the folders of the older versions and settings at startup. The knowledge base and the registry cache are never deleted. The directory applies on the next start; it must sit on a real filesystem, not a tmpfs. `xenon status` names what the folder holds against its bound and how many requests picked up from it, and `xenon doctor` warns on the folder a Loom program saves into.

### Loom program packages

A Loom program package is a compiled program folder — `model.json` and the files it names — that Halogen Flash runs as a model. Point the checkpoint at the folder and the main-model start path serves it: the folder mounts read-only and nothing downloads, converts, or measures for it.

```bash
xenon config set HALOGEN_CHECKPOINT ~/models/loom/my-package
xenon model use            # or `xenon start` / `xenon restart`; the first start compiles the program
```

The server answers as the id the manifest's `model.id` names, and `HALOGEN_MODEL_ID` overrides it. A package that names no usable id, and an embedding package, refuse the start before the container runs, each naming the setting or the kinds that answer it. The package kinds are text, speech, recognition, image, and mesh; each answers its own kind's routes only.

The Loom knobs are ordinary settings, set with `xenon config set`:

| Setting | What it does |
|---|---|
| `HALOGEN_LOOM_PRESET` | names one of the package's presets; unset takes the card's default |
| `HALOGEN_LOOM_MODE` | `native` runs the package's own chat path, `token` keeps halogen's template and tokenizer; unset picks per the package |
| `HALOGEN_LOOM_SAMPLER` | the sampler overlay for penalties, `logit_bias`, `min_p`, and JSON-schema output; on by default, `0` serves the package as shipped and refuses those controls by name |
| `HALOGEN_KV_SLOTS` | the most requests the program serves at once; unset, the package's preset sets the rows — a text program in `native` mode needs at least two |
| `HALOGEN_CTX` | the context length, only when you shape it; unset, the package's preset sets it |

The cache keys above work the same for a program: its prefix cache saves into `HALOGEN_CACHE_DIR`, bounded by `HALOGEN_CACHE_DISK_GIB`, with `HALOGEN_CACHE_PRUNE_OLD` removing the folders of older versions and presets at startup.

`xenon status` names the program — its kind, the request fields the package refuses, and the KV pool as the program's own; the version it carries names the image, never the program's runtime. `xenon doctor` warns on a one-row serve, names the refusals before a request runs, and warns on the cache folder the program saves into. The weight surfaces hold their hands off a package: the download, the fresh recheck, the quant switch, and the doctor's weight check all say the package serves as-is, with no model files for them. The widget document names the served id in `MODEL=` and the kind in `MODEL_KIND=`; the panel's Model tab carries the kind beside the served id. The MCP tools route by the package's kind — `speak`, `transcribe`, and `generate_image` name the id it serves under — and a 400 the server writes reaches the caller through the tool error with the server's own words.

### Updating

xenon checks the upstream by itself: every command refreshes the cached facts (image tags, model catalog, weight listings) when they are older than a day — in the background, except `xenon model list` and `xenon update`, which wait for the fresh facts before they show anything. When the upstream cannot be reached, `xenon update` warns and answers from the stored cache or the snapshot built into the binary; only a machine with neither answer fails. While a command collects — the status, the model list, the model report, the versions, the NPU checks — a spinner turns on the terminal once the wait passes a few hundred milliseconds; a fast collection shows nothing and a pipe carries no frames. During `xenon update` a spinner names the step that runs and the time it has taken, and each finished step still ends with its own permanent line naming the step and its result — refreshing the registry, refreshing the knowledge base, updating the upstream research, checking Halogen Flash, checking every installed model file, and checking each NPU model file — so the steps stay in the terminal scrollback to copy, and a pipe carries the same lines. The NPU models are checked one at a time: the spinner names the model whose check runs now, and its line prints as its disk check and upstream date finish. With `--json` the step lines and the spinner travel on stderr and the document keeps stdout alone. Each run also keeps the local knowledge base current: the official documentation pages and the upstream research refresh when they grow stale (over 24 hours old), and the community model cards digest again on every run. The availability of a newer engine shows in `xenon status` and `xenon model use`. Applying an update is always your call:

```bash
git pull
xenon version                # versions and the last update dates
xenon update                 # what is new, with the version or date each component carries and the newest one: the CLI, Halogen Flash, every installed model and the named NPU models with the date their files carry and the date the upstream publishes
xenon update --json          # the same report as one JSON document
xenon upgrade                # apply it: download what changed
xenon upgrade --engine --image 0.22.4 --yes   # one scope, exact version, no questions
```

The report replaces nothing on the machine; `xenon upgrade` applies the findings. Every cell of every row carries a value: `CURRENT` the version or date the component carries, `LATEST` the version or date the upstream states for it, and `STATUS` the comparison of those two — a model row reads `CURRENT` as the date of the revision the machine holds and `LATEST` as the date the upstream publishes, so `CURRENT` is never after `LATEST` — with the CLI reading `older than the repository` when its two columns match but the installed binary trails the repository sources and the last release build. Under the table, one dim line names what the two date columns read for a model row — `CURRENT` the date of the model revision this machine holds, `LATEST` the date the upstream last published — and states that `CURRENT` is never after `LATEST`; it prints only when the table holds a model row. Every finding that needs a command then carries a ▲ line naming what to run, one line states the date the registry facts were read, and a closing `Next:` line names the command that applies what is new.

`xenon update --json` prints one document: every component row (component, current, latest, status) plus the top-level `updates_available` boolean, true when any component carries an update to apply — a newer Halogen Flash, a changed model, a stale CLI, or missing NPU files — and `checked`, the date the registry facts were read. The ▲ lines travel as the top-level `action_hints` array, one entry per finding that needs a command; the field stays out of the document when no finding needs one. A model row carries the date of the revision the machine holds as `current` — the `lastModified` stamp of the newest revision when the machine holds it or nothing records the held revision — and the upstream update date — the `lastModified` stamp of the repository's newest revision — as `latest`, reading `not published` when the upstream stays silent. An NPU row reads `current` as the date of the revision the manifest pins for the model and `latest` as the date the upstream publishes for its repository, reading `not fetched` when the machine holds no files for it and `not in the manifest` for a name the manifest holds no entry for. Every installed component carries its own row in the text table and the document alike. The exit code stays 0 when updates exist; the boolean, not the exit code, is the signal.

The update report names the installed GPU models — the stock catalog models and the added models alike, an added model by the repository it came from, author and all — and the configured NPU models, including the NPU models whose files are not on disk; among the GPU models, the ones the machine does not hold are not its subject. What the upstream serves beyond the static catalog — the category and the purpose the strong model classified from the official sources — lives in the knowledge base (`xenon learn`, then ask the `docs` MCP tool, or read `~/.cache/xenon/knowledge/upstream.md`), where the research keeps its timestamps.

---

## What this fork adds over the upstream repo

The upstream [claudejaune/Qwen3.8-Halogen-Flash-Strix-Halo](https://github.com/claudejaune/Qwen3.8-Halogen-Flash-Strix-Halo) is the starting point. This fork keeps its spirit and adds everything below; changes land here only.

| Area | What was added |
|---|---|
| **NPU sidecar** | `xenon model npu`: serve the small NPU models **alone** (the server answers with no big model, the coder model moves in later), `host-check`/`host-install` for the IOMMU + fabric-clock gates, `autostart` at login, `probe` for live timings, `list`/`check`/`fetch`/`update` against the server's own manifest, and NPU manifest checks during `xenon upgrade` |
| **One server, one port, one name** | the model is a *slot* in one server: `xenon model npu serve` fills it with the small models, `xenon model use` takes the port back for the big model — no more port wars |
| **Model registry** | five models (`qwen3.8`, `qwen27b`, `qwen4-35b`, `inkling`, `flint`) from one registry backed by a live upstream catalog: `xenon model use`, `install`, `remove`, `list` share one source, and new peonist models appear without a xenon release |
| **Community models** | `xenon model add <owner>` / `<owner/repo>` / a Hugging Face link: the account (or the one repository) is scanned for `.hgn` checkpoints — the halogen weight format — and every model it carries joins the model list as an added model. The ones that do not fit the machine memory stay out; `--all` keeps them too. `xenon model install <name>` downloads an added model into a folder of its author beside the stock folders, by the key `model list --names-only` shows; `xenon model use <name>` serves it — the folder mounts into the server and the checkpoint the entry names is the one it loads; `xenon model remove <name>` drops the record and the folder. `WATCHED_AUTHORS` names the accounts an upgrade reads for new models — `peonist-ai` by default — so a checkpoint the author publishes after this build joins the list on its own. `xenon update` lists an added model that sits on disk by its author and repository, and `xenon upgrade --models` rechecks it against the files its entry lists |
| **Loom programs** | a compiled program package serves through the main-model start path: the folder mounts read-only, nothing downloads for it, the served id and the knobs are settings, and status and doctor name the kind and the refusals while the widget and the MCP tools carry the served id |
| **Doctor** | `xenon doctor` verifies the host a start depends on: the kernel floor and KFD SVM, the GPU firmware, the BIOS carve-out, the GTT state, memlock, IOMMU, the NPU device and its fabric-clock unit, the host-memory floor the models that would load must keep, a Loom program's chats at once, refusals and cache folder, and the client alias |
| **Lifecycle** | the upstream facts refresh in the background (≤ 24 h stale, offline-tolerant), `xenon version` shows what runs and when it updated, the engine upgrade pulls before it stops the models, `upgrade` records its date, and a crash-loop guard holds a model that keeps failing |
| **Plugin + integrations** | `/xenon` commands for Claude Code and OpenCode run the local binary (no model request needed), with setup-time integration checks/config sync |
| **Web search** | a local SearXNG service your Claude Code searches go through; settings survive plugin updates (machine-level folder) |
| **Settings that outlive updates** | the configuration and the search settings live in a machine-level folder, so a plugin update never loses them; the first run writes the file there |
| **Diagnostics** | `xenon status` with the model, the NPU models, the context, the chats, the KV cache, the cache folder when the server saves one and the search state; a `Params` line when an engine parameter — the context, the chat slots, the KV pool — runs differently now than the next start would, each shown as the running value beside the one the next start would run with; `--detailed` adds the live metrics (tok/s, KV cache, slots) and the decode trend against the journal of the past week (`~/.local/state/xenon/metrics.jsonl`); `xenon log` to follow the server log live (Ctrl-C to stop), start logs pruned to the newest ten; the report closes on a `Next:` line naming the command that runs next — load a model, watch the log, or stop the server |
| **Desktop widget** | `xenon widget` writes the server status and the log as plain files a desktop widget reads: the log holds the whole startup block and the recent events; the bar shows the speed of the window that just ran beside the chats it serves; the panel shows the window speed large for both decode and prefill, with the lifetime average as its caption; `xenon widget --timer` keeps them fresh every 10 seconds |
| **Machine report** | `xenon system` reads the hardware and the kernel at the moment of the call and checks them against what Halogen Flash needs; `xenon init` opens the full report, `xenon status` one line of it, and the start checks it before the server comes up |
| **Quant migrations** | guided v2 / ht43 / legacy w4b handling in `xenon init` and `xenon upgrade --models` |
| **Repo hygiene** | the `pre-push` hook runs the same gate CI runs — formatting, clippy, quality gate, nextest, docs, release build, dependency policy (`cargo deny`), coverage report, benchmarks, licensing, CI lint, typo lint — so a green local push is a green CI run; the changelog and the plugin version are generated after a push to the main branch |

---

## Repository layout

```text
├── src/              the `xenon` binary, one module per concern
│   ├── cli/          arguments, the dispatcher, the handlers
│   ├── config/       config.env as data, fields, images, state, search settings
│   ├── models/       the model registry commands
│   ├── npu/          the NPU sidecar
│   ├── registry/     models, containers, the upstream catalog
│   ├── server/       start, stop, status, switch, the crash guard
│   ├── setup/        onboarding, preflight, config writer
│   ├── system/       the machine report, the requirements, the doctor
│   ├── weights/      Hugging Face weights: checks, sizes, downloads
│   ├── integrations/ Claude Code, OpenCode, the prompt hook
│   └── model_catalog.rs  the task-keyed catalog and its rules
├── assets/           the images and badges the documents name
├── center/           the command center: the live control window for the server
├── mandara/          the Mandara shell plugin: the bar item and the desktop widget
├── crates/
│   ├── xenon-models/ the shared model catalog, status document and telemetry
│   └── xenon-voice/  the voice I/O: capture, echo cancellation, VAD, playback
│                      (the `voice` cargo feature pulls it in)
├── tests/            the integration tests and their stand-ins
├── .githooks/        the pre-push gate git runs before a push
├── .claude/          the /xenon hook
└── .claude-plugin/   plugin manifest and command files
```

The pre-push gate lives in the repository: `.githooks/pre-push` runs the
same checks CI runs, in the same order, and a failed check stops the push
before any bytes leave the machine. Git reads the hooks from `.githooks`
only when the clone points at it — once per clone:

```bash
git config core.hooksPath .githooks
```

The gate needs the cargo tools the CI runner installs: `cargo-nextest`,
`cargo-llvm-cov`, `cargo-deny`, `cargo-quality`, `typos`, plus `reuse`,
`actionlint`, `yamllint`, and the nightly rustfmt.

The benchmarks cover the paths that run on every frame or on every byte:
the voice pipeline (`crates/xenon-voice/benches/voice.rs`) and the SHA-256
check of a downloaded model file (`benches/hash.rs`). CodSpeed runs them on
every pull request and on the main branch, and reports the change against
the main branch on the pull request. To run them under CodSpeed locally,
install `cargo-codspeed` and the [`codspeed` CLI](https://codspeed.io/docs/cli):

```bash
cargo codspeed build -m simulation --workspace
codspeed run -m simulation -- cargo codspeed run -m simulation --workspace
```

The generated files are rebuilt by CI after a push to the main branch:
the plugin version when the payload the marketplace serves changed, and
the changelog section of the current release from the history with
git-cliff.

---

## How it runs day to day

The server needs **no terminal of its own**:

1. **At login the server comes up by itself** — `xenon model npu autostart on` writes a user unit that runs `xenon start` at login, so the machine answers with the last-used model the moment it boots.
2. **For coding, start the last-used model** with `/xenon:start` in Claude Code/OpenCode (or `xenon start` in CLI) — the server comes up with the last-used model loaded. `/xenon:use` switches to a model you name. If no model was selected before, the command shows the model table so you can pick one.
3. **Switch and manage everything from the same chat/CLI**: `/xenon:models`, `/xenon:use <model>`, `/xenon:install <model>`, `/xenon:stop`, `/xenon:restart`, `/xenon:serve` (NPU-only sidecars), `/xenon:npu status`, and `/xenon:status`.
4. **Watch the machine live in the command center** — the `xenon-center` window shows the server state, the memory plan over the unified pool, the specialist models and the journal, and switches models and settings with one click; it wears the colors the Mandara shell writes for its apps, and its own palette when no shell runs.

The Mandara plugin carries the machine at a glance. The bar item shows the machine's state; the panel shows the live figures — the decode and prefill speeds with the lifetime average as their caption, the chats served, the KV pool — and the model and the server log on their tabs.

<img src="docs/assets/widget-bar.png" alt="The Xenon bar item" width="182" />

<img src="docs/assets/widget-panel.png" alt="The Xenon panel" width="392" />

## Command reference

The `/xenon` surface, one row per command file the plugin ships:

<!-- commands:start -->
| Category | Command | Description |
|---|---|---|
| Server | `/xenon:status` | Show the status: the server, the machine, and the models |
| Server | `/xenon:start (run)` | Start the server with the last used model |
| Server | `/xenon:stop` | Stop the server and all models on it |
| Server | `/xenon:restart (reload)` | Restart the running or last used model |
| Server | `/xenon:serve` | Serve the NPU models only — image generation, embeddings, speech — without the big model |
| Server | `/xenon:npu [status\|list\|check\|update\|probe\|host-check\|host-install\|serve\|autostart ...]` | The NPU models: status, list, check, update, probe, serve, stop, autostart |
| Models | `/xenon:install <model>` | Install a model: download the model files and pull the version |
| Models | `/xenon:use [model] [--force] [--log] [--lowvram]` | Switch to a model: stop the current one and wait for the new one |
| Models | `/xenon:models [filter] [--group] [--sort] [--reverse] [--names-only]` | List the main and NPU models in a grouped table |
| Models | `/xenon:installed` | List installed main and NPU models |
| Models | `/xenon:delete <model> [confirm]` | Remove a model and delete its files |
| Setup | `/xenon:init` | Check this machine and set up Xenon when it is missing |
| Help | `/xenon:find <word>` | Find the command a word means |
| Help | `/xenon:schema [command]` | Print the command tree as one JSON document |
| Help | `/xenon:help` | List all Xenon commands with one line each |

<!-- commands:end -->

Direct CLI beyond the commands above: `xenon init` (onboarding), `xenon version` (versions and the last update dates), `xenon doctor` (the host preflight), `xenon update` (check what is new), `xenon upgrade` (apply it; `--cli` rebuilds and installs the binary alone, with the Mandara widget and the completion, keeping the binary it replaces as `~/.local/bin/xenon.prev`; `setup` and `refresh` still work as aliases), `xenon config list|get|set|rotate-key|context` (settings; a set rewrites one key and preserves the rest of the file, `context` reports the context the next start runs with and writes `HALOGEN_CTX` when given a number), `xenon start` (the server with the last used model), `xenon model use --lowvram`, `xenon voice` (talk to the server: the microphone in, the Flash model between, the speaker out; every request is routed by the decider model — plain talk answers at once, tasks run through a bounded tool loop: the models of the machine, the knowledge base, a web search through the engine, one picture from the image model, the speaking voice switch (`«поменяй голос на aiden»` works by voice), and the machine itself — start, stop, switch the served model, read the state (`«включи сервер»` works by voice, with the big model off); each turn speaks the result; after every reply the assistant stays open for a follow-up and the next phrase needs no wake word: `FOLLOW_UP_SECS` (0) keeps the dialogue open until «стоп» — five minutes of absolute silence return it to wake mode — and a positive value sets the classic window; the patience after the last word is `VOICE_SILENCE_MS` (600) — a thinking pause mid-sentence does not cut the phrase — the plain reply streams, spoken sentence by sentence as the model writes it, so the first words sound before the answer is whole — and a turn shorter than `VOICE_MIN_RECORD_MS` (1200) is extended, so a bare wake word is not clipped; `ASR_LANGUAGE` (ru) pins the transcription language, so a lone wake word is not guessed as another language; `BARGE_IN` (off) lets a person talk over the reply: the echo canceller subtracts the assistant's own playback from the capture, so it works on speakers too, and `BARGE_DELAY_MS` (180) covers the speaker's latency; the playback stops and what was said over it becomes the next question, with the syllables said before the onset kept; while the model works the microphone stays open, so a phrase said mid-answer is answered right after the reply — her own echo is subtracted by the canceller and never becomes a turn; a minute of silence (`VOICE_SLEEP_SECS`) puts the daemon to sleep and the wake word — «зенон», «зен», «зено», «ксенон» and the garble the ASR makes of them — wakes it again; a request that carries «подумай» — or a question the decider sends to reasoning — makes the model think first: a short filler is spoken, and only the answer reaches the speaker, the reasoning block never does; a voice switch by voice is written to the config and survives a restart; `xenon voice say <text>`, `xenon voice hear`, `xenon voice daemon` — always-on: the phrase must start with the wake word (`WAKE_WORD`, default `xenon`), the rest is the task, «стоп» ends the daemon; the default voice is `VOICE` in the config), `xenon learn` (fetch the server's official documentation into a local knowledge base the `docs` MCP tool reads offline, and research the upstream: the peonist-ai catalog is read live, the new models are classified by the strong enabled chat model — category, purpose, what they change against the models that run now — and the facts land in the knowledge files with timestamps; the official site (peonist.ai/halogen) is read into the same base as a knowledge page — patch notes, system requirements, measured numbers — so the machine answers them without the internet; the cards of added community models are digested into short pages the same base answers from — the advice the author gives, without the banners; `xenon update` keeps this base current on its own — the official pages and the upstream research refresh when they grow stale (over 24 hours old), and the community cards are digested again on every run — so the readers always work from a local copy that is current; `LEARN_UPSTREAM=off` disables the research step, `LEARN_ANALYST` names another analyst model, `WAKE_WORD` is set the same way), `xenon mcp` (serve the models of this machine over the Model Context Protocol, so Claude Code or OpenCode calls every specialized model by task — images, speech, embeddings, rerank, decisions, moderation — and reads the server log on demand with a level filter (`logs`), the CLI's own journal of every run with level and command filters (`events`), and a description of the machine itself (`about`); the API behind every tool is OpenAI-shaped, and the `route` tool calls any of its paths with any JSON body, so a loop, a batch or a sweep runs as code in one call instead of a tool call at a time; the machine itself is under the same door: `status` reports the machine and the server, `start` and `stop` bring the server up and down, and `config` lists, reads, and writes the settings (`list`/`get`/`set`, a set lands in the settings file and applies on the next start); register once: `claude mcp add xenon -- ~/.local/bin/xenon mcp`, or in OpenCode's `mcp.servers`), `xenon completions <shell>` (shell completion).

### The command tree

`xenon schema` prints the whole command tree as one JSON document, built from the same definition the help is built from. Every command and subcommand carries its arguments with their types and defaults, its aliases, its group, and whether it deletes files or stops something that runs. Name a command to get that one command alone: `xenon schema model list`.

`xenon find <word>` answers the other half — which command a word means. It reads the names, the aliases, and the purposes of every command, matches on substrings and on near misses, and prints the path with one line of purpose beside it. `--json` prints the same hits as a document, and a word that matches nothing exits `4`. `xenon search` is the web search service; `xenon find` finds a command.

### The disk report

`xenon model unused` names what this machine holds and does not use: a second size of the model beside the one the settings run, a model nothing serves, the source a converter keeps beside the model it wrote, and an empty folder. Every line carries the path, the space the artifact takes, and the reason the machine does not use it. The report removes nothing.

### JSON output

`xenon status --json` prints one JSON document on stdout for scripts, with the diagnostics on stderr. The document carries a `schema_version` — an integer that adding fields keeps and renaming or removing a field bumps. The values are raw, with the unit in the field name (`memory_total_bytes`, `checked_minutes_ago`, `decode_tok_s`), and the missing ones are `null`. The `warnings` array holds `{code, message, hint}` objects with stable machine-readable codes such as `binary_outdated` and `kv_cache_high`. The `server.params` block compares each engine parameter between the running server and the next start — `context`, `slots`, and `kv_pool_positions`, each with `running` (what the server reports now), `next_start` (what the next start runs with, `null` when the setting is unset), and `drift` (whether the two differ). Watch mode does not apply to `--json`.

A command that fails with `--json` prints one error document on stdout instead of its report, and exits with the code of the failure's class:

```json
{"error": {"code": "model_not_found", "message": "model not found in registry: qwen4-35", "suggest": ["`xenon model use qwen4-35b`"], "retryable": false}}
```

The `code` is the stable name of the failure, `message` the line the terminal reads, `suggest` the commands the reader could try — a model one letter off from an installed one, a setting one misspelling away from a real key — and `retryable` whether the same command may work when it runs again. The terminal keeps the same advice on stderr as a `Try:` and a `Fix:` line under the error.

### Questions and scripts

`xenon init`, `xenon upgrade`, `xenon model install`, and `xenon model remove` ask before they stop the server, delete files, or start a download. The question goes to stderr, so stdout stays clean, and the answer comes from the terminal.

A run with no terminal — a pipe, a cron job, a detached child — never takes the default answer. It exits `3` and names the question it could not ask:

```
Error: no one can answer "Proceed?". Run it in a terminal, or add --yes.
```

`--yes` is the answer that lets the command through, and `--no-input` refuses the questions on a terminal too, so a script can say "do not ask" without guessing an answer. The deletions an upgrade offers at the end — the older engine versions, the folders the machine no longer reads — are named and left alone when no one can answer, because the upgrade has already changed the machine by then.

### Exit codes

A failure exits with the code of its class, so a script can tell one failure from another without reading the message. clap owns `2` for a usage error; the rest are the classes this tool names.

| Code | Class | What failed |
|---|---|---|
| 0 | — | the command worked |
| 1 | `unexpected` | a failure no class covers |
| 2 | — | a usage error |
| 3 | `argument` | an argument, a setting, a value, or an answer does not fit |
| 4 | `not_found` | the model, the file, the image, or the tool does not exist |
| 5 | `server_down` | the server is not running, or it refused the command |
| 6 | `cannot_run` | the machine cannot run what was asked for |
| 7 | `network` | the network failed; the command may work when it runs again |
| 8 | `permission` | the command has no permission to do what it asks |

`xenon doctor` exits 6 when a host check failed, so a script can gate on it. A command that would ask and finds no terminal exits `3` with the code `input_required`, so a script can gate on it too.

### Shell completion

The model arguments complete themselves: `model use` offers the installed
models, `model install` the ones that are missing, and `model remove` and
`model detail` the installed ones. Every candidate carries the line the shell
shows beside it — the model, the tasks it serves, and the state it is in — and
the list is read from the machine on the TAB, so a model that arrived since the
last install is there without a new script. The shells are bash, zsh, fish,
nushell, elvish and powershell. `xenon upgrade --cli` writes the completion for
the shell it runs in; by hand:

```bash
xenon completions bash            # print the script, source it from the profile
xenon completions install nu      # write the nushell vendor autoload folder
```

Nushell 0.95 and newer load the vendor autoload folder at every start, so no
`config.nu` change is needed.

---

## Using with coding agents (Pi, OpenCode, Claude Code)

Point your coding tool at the address, the port (`http://127.0.0.1:8731/v1` by default), and the API key you chose.

### OpenCode

This repo includes an OpenCode command (`.opencode/commands/xenon.md`) that runs `xenon $ARGUMENTS`.

To install a global `/xenon` command and sync the local Halogen provider/model config:

```bash
xenon integrations install
# or manually:
xenon integrations opencode sync
```

`xenon integrations opencode` registers an `xenon` OpenAI-compatible provider in `~/.config/opencode/opencode.json` (or `OPENCODE_CONFIG`) with one stable model, `xenon/xenon-local`. The server passes that name through to whichever model it loads, so the entry never goes stale when you switch models. `xenon integrations opencode remove <model>` clears a leftover entry from older versions.

### Claude Code

Run `xenon integrations claude` after setup to point Claude Code at this server. It adds the server address, the API key, and the stable model name `xenon-local` to `~/.claude/settings.json`, leaves everything else in that file untouched, and changes nothing when the values already match. The server serves whichever model you load under that one name, so a model switch never rewrites the settings. Restart Claude Code to apply.

The repo ships a `/xenon` integration that answers from the local binary, without a request to the server: `status`, `start`, `stop`, `restart`, `serve`, `npu`, `use`, `models`, `installed`, `install`, `delete`, `init`, and `help`. Open Claude Code in this repo's folder and the commands work as they are (approve the project hook when asked, once).

To use the commands from any folder, install the integration as a plugin from your own marketplace:

```bash
/plugin marketplace add RAprogramm/ccplugins
/plugin install xenon@ra
```

Then the commands are `/xenon:status`, `/xenon:start`, `/xenon:stop`, `/xenon:use <model>`, `/xenon:serve`, `/xenon:npu status`, `/xenon:models`, `/xenon:installed`, `/xenon:install <model>`, `/xenon:delete <model>`, `/xenon:restart`, `/xenon:init`, and `/xenon:help`.

No clone needed: on a machine without Halogen Flash, `/xenon` says so, `/xenon init` starts setup in the background, `/xenon status` shows progress, and `/xenon start` boots the server once it is ready, with the last used model when one was used before. Use `/xenon models` to see installed/running models and pick one.

### Web search for Claude Code

Claude Code's built-in web search answers through a search service of your own: run `xenon search install` once (needs Halogen Flash v0.21.0 or newer). Queries then go to your machine's search service and nowhere else. `xenon search status` shows the state and `xenon search test` runs one live search. The service follows the model: `xenon model use` starts it once the model container is up, every stop takes it down first, and the server queries it per search — no restart needed.

---

## Architecture

```mermaid
flowchart LR
    U["You / Claude Code"] -->|"/xenon commands"| G["xenon hook claude"]
    G --> B["xenon binary"]
    U -->|"OpenAI-shaped API"| S
    B -->|podman| S["halogen-flash-server container"]
    B -->|podman| W["searxng search container"]
    S -->|shares model network| W
    S --> GPU["GPU: big checkpoint slot"]
    S --> NPU["NPU: small model slots"]
    B --> L["registry + config + weights"]
```

One server answers on one port. The big model and the NPU's small models are slots in the same server: `serve` starts with the small models alone so the machine is useful at boot, and `xenon model use` moves the coder model in later.

---

## Saving VRAM

Strix Halo has plenty of VRAM, but you can save some in case you want to run other models while Halogen Flash stays loaded.

### Use the 8-bit KV cache

You can save ~6-7 GB of VRAM by using the 8-bit KV cache instead of the default 16-bit. Expect a slight quality loss.

```bash
xenon model use --lowvram
```

Same model files, nothing to download. Run `xenon model use` without the flag to switch back.

### Use the smaller quant

Halogen Flash also offers a smaller model called `ht43`. It is ~8.4 GB smaller than the full-size `v2` model. Expect a slight quality loss.

```bash
xenon init --lowvram   # selects ht43 + 8-bit KV cache, offers the download
xenon model use
```

---

## Performance

Stable, sustained decode on multi-turn development on *real* codebases — daily-use numbers, no benchmark tricks. Qwen4-35B-A3B decodes at 134–161 tok/s alone and serves eight streams at once; Qwen3.8-Flash-Next holds 65+ tok/s on the same workloads.

<img width="784" height="305" alt="Halogen Flash performance at 68 tok/s" src="docs/assets/performance-68-tok-s.png" />

Need raw numbers anyway? Look at the [official stats](https://github.com/peonist-ai/halogen-flash-server/blob/main/docs/performance.md#measured) or [benchmark it yourself](https://github.com/peonist-ai/halogen-flash-server/blob/main/docs/checkpoint-tools.md#measuring-a-checkpoint).

---

## Documentation

- [Environment flags](https://github.com/peonist-ai/halogen-flash-server/blob/main/docs/FLAGS.md): for advanced users
- [Performance, measured](https://github.com/peonist-ai/halogen-flash-server/blob/main/docs/performance.md): the engine's own numbers
- [Troubleshooting](docs/troubleshooting.md): if you get stuck — including the JSON journal every command writes (`XENON_LOG=debug` for a live view)
- [How it works](docs/how-it-works.md): the details, for the curious
- [Integrations](docs/integrations.md): connect coding agents such as Antigravity CLI, Claude Code, OpenCode, and Zerostack to the local server
- `xenon model npu host-check`: the two host gates the NPU needs, and how to clear them

---

## Credits

- **Halogen Flash Server**: [peonist-ai/halogen-flash-server](https://github.com/peonist-ai/halogen-flash-server) — the real powerhouse; this repo is the management binary around it.
- **Upstream scripts**: [claudejaune/Qwen3.8-Halogen-Flash-Strix-Halo](https://github.com/claudejaune/Qwen3.8-Halogen-Flash-Strix-Halo) — the starting point this fork grew from.

## License

- This repo: MIT — see [LICENSE](LICENSE)
- Halogen Flash: [EULA](https://github.com/peonist-ai/halogen-flash-server/blob/main/LICENSE.md)
