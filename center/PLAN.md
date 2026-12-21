# Xenon Command Center (GPUI) — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A native GPUI desktop app that renders the "Xenon — командный центр" mockup pixel-faithfully and drives the real Halogen Flash server through the existing `xenon` library.

**Architecture:** A standalone cargo package `center/` (crate `xenon-center`) with path dependencies on the `xenon` lib (server lifecycle, config) and the shared microcrate `crates/fleet-models` (model catalog, status-document parsing, speed-window math, hardware telemetry — extracted once by the mandara-widget workstream so center and the widget never duplicate it). The split is deliberate: the GUI never drags the engine into the server, and the server knows nothing about the GUI. One immutable snapshot aggregates all state (server status, fleet, machine, config, updates, log); a background thread publishes it as an `Arc<Snapshot>` pointer swap at 1 s cadence; views are pure functions of the snapshot plus a `theme` module holding every design token from the mockup. The UI thread never does IO. User actions (start/stop/restart, model switch, config toggles) run on worker threads.

**Tech Stack:** Rust edition 2024, `gpui = "0.3.0"` (crates.io, default features: wayland + x11 + font-kit), `xenon` + `fleet-models` via path deps, tokio runtime on a background thread for the async APIs, bundled OFL fonts (Onest, JetBrains Mono). Quality gates: `cargo +nightly fmt`, clippy pedantic + nursery, `cargo qual`.

**Spec:** `center/mockup.html` — the decoded HTML mockup (1440×900 canvas, three-column grid). The packed source is `Xenon - Xenon — командный центр.html` in the repo root; `mockup.html` is its readable decode.

## Global Constraints

- Do not modify any file outside `center/` — two workstreams are active in the tree (lib refactor, mandara widget + shared crate); this work is additive only. Any needed change to the `xenon` lib or `crates/fleet-models` goes to the user / owning workstream first.
- Shared layers — model catalog, status-document parsing, speed-window math, hardware telemetry — live in the microcrate `crates/fleet-models` (zero deps except serde, wasm32-wasip2-clean). center consumes them and never reimplements; the extraction lands before center's data tasks start.
- Quality gates for every center commit: `cargo +nightly fmt` (`.rustfmt.toml` turns on nightly-only options), clippy pedantic + nursery at warn, `cargo qual` clean. SOLID layering: views are pure functions of the snapshot, services (poll, actions) stay separate.
- Languages: UI texts are English by default, Russian ships as an optional locale table through the localization layer (`strings.rs`) — never hardcoded strings in views. Repo artifacts (code, doc comments, commits) stay English.
- User-facing strings follow `MESSAGE_STYLE.md`; doc comments use `///`, never `//` outside `#[cfg(test)]`.
- No AI attribution anywhere (RULE ZERO). Commit subject: conventional, no issue number in normal mode.
- Every SPDX-touched source file carries the repo's MIT header (`SPDX-FileCopyrightText: 2026 RAprogramm`, `SPDX-License-Identifier: MIT`), matching `src/lib.rs`.
- Bundled fonts are OFL (JetBrains Mono, Onest) — ship their license text next to the assets, consistent with `REUSE.toml`.
- Commits are scoped: `git add center/ && git commit -m "..." -- center/` — never commit the rest of the tree.

## Design tokens (the fidelity contract)

Every value below is copied from the mockup CSS and inline styles. `theme.rs` owns them; no view hardcodes a color, radius, or size.

| Token | Value | Where |
|---|---|---|
| `PAGE_BG` | `#0E0F0C` | page background |
| `PANEL_BG` | `#161814` | `.p` panels |
| `PANEL_BORDER` | `#2C2F28` | `.p` border, dividers, free segment |
| `TEXT` | `#ECE9DD` | primary text, focus outline |
| `MUTED` | `#9A978B` | labels, units, subtitles |
| `JOURNAL_TEXT` | `#C9C6B8` | log lines |
| `BORDER_SOFT` | `#3a3d34` | inactive chip/card borders |
| `BORDER_BTN` | `#4a4d43` | secondary button borders |
| `DIM` | `#6a6d62` | inactive chip dot, system segment, dim endpoint text |
| `GPU` | `#FF7A1A` | iGPU accent, weights segment, primary button |
| `NPU` | `#3DD6C6` | NPU accent, NPU segment |
| `CPU` | `#B7B2A0` | CPU accent |
| `GREEN` | `#7BE07B` | ok states, running dot |
| `AMBER` | `#F5B04A` | update-pending text |
| `WARN_BG` / `WARN_FG` | `#3a1a14` / `#FFB199` | low-memory banner |
| `OK_BG` | `#1D1F1A` | memory banner, normal state |
| `PILL_ON_BG` / `PILL_OFF_BG` | `#1E3A21` / `#2C2F28` | status pill |
| `PILL_OFF_DOT` | `#8a8472` | stopped dot |
| `CHIP_ON_BG` | `#12302E` | active specialist chip |
| `MODEL_ON_BG` | `#2A1A0E` | active model card |
| `TOGGLE_ON_BG` | `#2A2D24` | active toggle |
| `KV_ON_BG` / `KV_ON_FG` | `#ECE9DD` / `#0E0F0C` | active KV preset |
| Segment colors | weights `#FF7A1A`, KV `#E3C04A`, work `#A5502A`, NPU `#3DD6C6`, system `#6a6d62`, free `#2C2F28` | memory bar |
| Radii | panel `14px`, buttons/chips/cards `10px`, bar `6px`, pill `999px` | all |
| Panel padding / gap | `14px` / `10px` (`.p`), page padding `16px`, column gap `12px` | layout |
| Header height | `64px` | top bar |
| Columns | `280px` / `minmax(0,1fr)` / `330px` | main grid |
| Control height | `44px` | all buttons, chips, cards' row |
| Model card min-height | `76px` | GPU model grid |
| Sparkline | viewBox `0 0 280 48`, drawn `width:100% height:40px`, stroke 2, fill-opacity 0.16 | hw cards |
| Memory bar | height `20px` | memory panel |
| Fonts | Onest (400/600/700/800) for UI, JetBrains Mono (400/700) for `.mono` and `.lb` | all text |
| `.lb` label | mono 12px, letter-spacing `0.08em`, `MUTED`, uppercase in source | panel headers |
| KPI value | mono 22px/700, letter-spacing `-0.03em`; unit 12px `MUTED` | top bar |
| Card load value | mono 28px/700 in the device color | hw cards |

## Element inventory — mockup ↔ xenon

Counted at widget granularity (a block, row, card, or button — not each span). Totals: **~84 widgets, 42 clickable**.

| Panel | Widgets | Clickable | Data source in `xenon` (all verified to exist) | Status |
|---|---|---|---|---|
| Top bar | 10: logo, title, subtitle, status pill, version block, 4 KPIs, Restart, Run/Stop | 2 | `server::server_status()` → `StatusOutput` (is_running, version, model, in_flight, queued, decode_tok_s, prompt_tok_s); windowed rates like `cli::handlers::widget::env::current_rates`; `stop_server` + `run_model(RunOptions)`; subtitle from `system::machine::detect()` (MemoryInfo.total, CpuInfo.model) | KPI «КЭШ %» **missing** (prompt-cache hit share is a pending TODO.md item) |
| Left: 3 hw cards | 3 cards × (color swatch, label, load %, spec line, sparkline, 3 stat pairs) | 0 | Specs: `machine::{cpu, gpu, npu}()` (CpuInfo.model/threads, GpuInfo.name/driver, NpuInfo.device/driver) | Load %, clock, power, temp **missing** — new `hwmon` module (sysfs/hwmon/proc readers) + in-app ring buffer for sparklines |
| Left: memory panel | 1 panel: used/total, 6-segment bar, 6-item legend, warn banner | 0 | `model_catalog::memory_gib()`, `MachineInfo.memory` (total/available), `halogen_kv_pool_positions`, selected specialists' `gib` sum | Segment math is new (pure function, tested); «рабочая» work-set GiB not exposed by the engine — estimate constant, banner already says «Оценка, не замер» |
| Center: main model | 1 header, 3 KV presets, 3 toggles, 5 model cards | 11 | `model_catalog::BIG_MODELS` (exactly 5, matches mockup); config fields `halogen_kv_pool_positions`, `halogen_enable_thinking`, `halogen_vision_tower`, cache fields via `config::loader::edit::set_config_field`; switch via `server::use_cmd::use_model(UseOptions)` | Per-card tok/s for non-active models **missing** (only the active model is measured) — show «—» unless active |
| Center: specialists | 1 header (with «N ИЗ M» counter), 4 presets, 8 category rows, 20 chips | 24 | `model_catalog::SMALL_MODELS` (**22 entries, not 20 — render the catalog count, mockup is an example**), `fleet::view()` → `FleetState` (Running/Installed/Partial/Missing) + `active`, `is_custom()` → «◆», `server_status().npu_sidecars` → resident, `rule_violations()` | Category grouping (Task→8 RU categories), presets (Всё выкл/Голос/RAG/Всё), ASR/TTS mutual exclusion: **new pure functions**, tested; image-understanding vs image-generation split has no catalog flag — group by task, revisit if the user wants the mockup split |
| Right: updates | 1 header + count, 5 rows, 1 footnote | 5 | `weights::freshness_for`, `StatusOutput.weights_freshness`/`update_hint`, `registry::upstream::cache` (TTL 1 day, D6), `refresh` module | Applying an update stays a CLI action (`xenon upgrade`) — row buttons either shell out or open a terminal hint; decide at Task 10, default: no in-app apply (D6: applying stays manual) |
| Right: API endpoints | 1 header, 8 rows (dot, endpoint, req/min) | 0 | Nothing per-endpoint exists; `requests_total` is global; `cli::handlers::pretty_log::entries()` parses served requests from the log | **Missing** — recommend deriving per-endpoint counts from the log tail (no engine change); fallback: drop the panel |
| Right: journal | 1 header, N rows (time, tag, message) | 0 | `cli::handlers::widget::log::log_for_widget()` + `pretty_log::format_for_widget()` / `entries()` — the same source as the mandara widget's `log.txt` | Reuse as-is; the machine-readable event journal (TODO.md) can replace it later |

Not in the program at all (new work): the app itself, `theme`, `assets` (fonts + logo SVG), `snapshot`, `poll`, `hwmon`, all views, `actions`. The logo exists as PNGs in `docs/assets/`, but the mockup's inline SVG (rounded rect + three dots + curve) ports directly as an `Svg::data()` string — no asset needed.

## File structure

```
center/
  Cargo.toml            # xenon-center; deps: gpui, xenon (path), fleet-models (path), serde, chrono
  PLAN.md               # this file
  mockup.html           # decoded mockup, the spec
  assets/
    fonts/              # Onest + JetBrains Mono TTFs + OFL license texts
  src/
    main.rs             # Application::new().run, open_window 1440×900, title
    theme.rs            # every design token above
    assets.rs           # AssetSource over assets/, font families registered
    strings.rs          # locale layer: English default, Russian locale table
    snapshot.rs         # Snapshot struct + build functions (pure, tested)
    poll.rs             # background thread: tokio runtime, 1s tick, Arc<Snapshot> swap → UI
    actions.rs          # start/stop/restart/switch/config-set on worker threads
    widgets.rs          # Panel, Lb, Chip, PressedButton, SegBar, Sparkline
    views/
      topbar.rs         # logo, title, pill, version, KPIs, buttons
      hardware.rs       # 3 hw cards + memory panel
      models.rs         # KV presets, toggles, GPU model cards
      specialists.rs    # presets, category rows, chips
      side.rs           # updates, endpoints, journal
```

Views are `RenderOnce` components (stateless — they take `&Snapshot` and closures for clicks). `CenterView` in `main.rs` owns the latest `Snapshot` and the busy/error state.

## Tasks

### Task 1: Scaffold — window opens with the page theme

**Files:**
- Create: `center/Cargo.toml`, `center/src/main.rs`, `center/src/theme.rs`

**Interfaces:**
- Produces: `theme` module with every token as `pub const` (`Color`, `Pixels`, font families as `SharedString`); `CenterView` implementing `Render` and returning a full-bleed `PAGE_BG` div.

- [ ] **Step 1:** Create the package. `center/Cargo.toml`: edition 2024, `gpui = "0.3.0"`, `xenon = { path = ".." }`, and `fleet-models = { path = "../crates/fleet-models" }` once the microcrate lands (comment it out until then — Tasks 1–2 do not need it). If the `xenon` lib does not compile mid-refactor, comment that dependency out too; do not fix lib files.
- [ ] **Step 2:** Write `theme.rs` with the full token table above as constants, plus `#[cfg(test)] mod tests` asserting the exact hex values (`#0E0F0C`, `#161814`, `#2C2F28`, `#ECE9DD`, `#9A978B`, `#FF7A1A`, `#3DD6C6`, `#B7B2A0`, `#7BE07B`, `#F5B04A`).
- [ ] **Step 3:** `main.rs`: `Application::new().run`, open one window titled «Xenon — командный центр», bounds 1440×900, root view = `PAGE_BG` div with one `.p`-styled panel. Verify the exact `open_window`/`WindowOptions` signature against `cargo doc` for gpui 0.3.0 — do not trust older snippets.
- [ ] **Step 4:** Run `cd center && cargo test` — theme tests pass. Run `cargo run` — the window opens, dark, with one panel. This step de-risks the whole plan: if gpui 0.3.0 does not build on this Linux box, stop and report which backend (wayland/x11) failed.
- [ ] **Step 5:** Commit: `git add center/ && git commit -m "feat: scaffold the gpui command center window" -- center/`

### Task 2: Assets, fonts, locale

**Files:**
- Create: `center/assets/fonts/` (Onest, JetBrains Mono TTFs + `OFL.txt`), `center/src/assets.rs`, `center/src/strings.rs`

**Interfaces:**
- Produces: `pub fn asset_source() -> Arc<dyn AssetSource>`; `theme::UI_FONT` / `theme::MONO_FONT` resolve through it; `pub const LOGO_SVG: &str` (the mockup's inline SVG markup, verbatim); `strings::t(key) -> String` — the locale layer, English by default, Russian table carrying the mockup's texts.

- [ ] **Step 1:** Download the full TTF families from Google Fonts (the subsets packed in the mockup may be incomplete). Place under `assets/fonts/` with the OFL license text.
- [ ] **Step 2:** Implement `assets.rs` over an `AssetSource` (in-memory or `PathAssetSource`); register both families; unit test: loading `fonts/onest-regular.ttf` through the source returns non-empty bytes, and an unknown path returns an error.
- [ ] **Step 3:** Implement `strings.rs`: a key→text map with English as the default and a Russian table; every key the views use exists in both locales (test asserts key parity); unknown key falls back to English.
- [ ] **Step 4:** Wire the asset source into the app (`AssetSource` on `Application` or via the platform API for 0.3.0 — verify in docs) and set `.font(UI_FONT)` / `.font(MONO_FONT)` on the root; the window text renders in the new fonts.
- [ ] **Step 5:** Commit: `feat: bundle the fonts, the logo, and the locale layer`

### Task 3: Snapshot — one struct over the xenon lib

**Files:**
- Create: `center/src/snapshot.rs`

**Interfaces:**
- Consumes: the shared microcrate `fleet-models` — model catalog (tasks, device classes, sizes), status-document parsing into a typed snapshot, speed-window math (`rate_since`, `prompt_window`, compact moments) — and the `xenon` lib for what stays server-side: `server::{server_status, StatusOutput}`, `fleet::{view, FleetModel, FleetState}`, `system::machine` (specs), `config::Config`, `weights::freshness_for`, `cli::handlers::pretty_log::entries`. No catalog, window-math, or sysfs code lives in center.
- Produces:
  ```rust
  pub struct Snapshot {
      pub taken_ms: u64,
      pub status: server::StatusOutput,        // clone; StatusOutput is the source of truth
      pub fleet: Vec<FleetModel>,
      pub machine: MachineInfo,
      pub config: Config,
      pub kpis: Kpis,                          // decode, prefill, in_flight, queued, cache_hit: Option<...>
      pub mem: MemPlan,                        // segments: Vec<Seg{label, gib, color}>, used_gib, total_gib, low: bool
      pub updates: Vec<UpdateRow>,
      pub log: Vec<LogRow>,                    // time, tag, message
      pub rates: Rates,                        // windowed decode/prompt from the fleet-models window math
  }
  pub fn build(config: &Config) -> AppResult<Snapshot>;   // async, runs on the poll thread
  ```
  Plus pure helpers, each with tests: `kpis_of(&StatusOutput) -> Kpis`, `mem_plan(&Config, &StatusOutput, &MachineInfo, &[FleetModel]) -> MemPlan` (weights = catalog gib of active big model; KV = positions × per-position bytes; npu = sum of selected gib; system = total − available; `low = free < 10`), `updates_of(...) -> Vec<UpdateRow>` (freshness → row kind: update/ok/pinned/own, matching the mockup's five states), `log_rows(entries) -> Vec<LogRow>` (tag → color map: serve_api/flash_serve → GPU, kv pool → `#E3C04A`, npu → NPU, health → GREEN, else MUTED).

- [ ] **Step 1:** Write the failing tests first: `mem_plan` splits 128 GiB into the six segments with the mockup's labels and colors; a down server (`StatusOutput` down-shape) yields `low=false`, system-only memory, «—» KPIs; `updates_of` maps each freshness state to the right row kind.
- [ ] **Step 2:** Implement against the real lib APIs; `Config` loads via `xenon::config::load_machine_settings()` fallback chain — reuse whatever `main.rs` of the CLI uses.
- [ ] **Step 3:** `cargo test` green. Commit: `feat: aggregate the center snapshot from the xenon lib`

### Task 4: Poll and action threads

**Files:**
- Create: `center/src/poll.rs`, `center/src/actions.rs`

**Interfaces:**
- `poll::spawn(interval, builder, tx)` — a std thread owning a `tokio::runtime::Runtime`, looping the snapshot builder and publishing each result as an `Arc<Snapshot>` (pointer swap — the UI thread never blocks on IO); 1 s cadence; on error it sends nothing and retries next tick (the UI keeps the last good snapshot and dims, like the mockup's stopped states). The builder is a closure parameter so tests do not touch the real server.
- `actions::run(handle, kind)` — spawns a worker thread per action; `Action` enum starts with `Switch(ModelKey)` and `SetConfig { key, value }` (used by Tasks 8–9); `Start`, `Stop`, `Restart` are added in Task 11. The app side: `CenterView` holds the latest `Arc<Snapshot>`; each poll delivery calls `cx.notify()`.

- [ ] **Step 1:** Unit test: `poll::spawn` with a fake builder sends two snapshots and stops on channel close.
- [ ] **Step 2:** Wire poll into `main.rs`; window shows stale-dimmed panels until the first snapshot arrives.
- [ ] **Step 3:** Commit: `feat: poll the xenon state on a background thread`

### Task 5: Shared widgets

**Files:**
- Create: `center/src/widgets.rs`

**Interfaces:**
- Produces (all `RenderOnce`):
  - `Panel` — `.p`: `PANEL_BG`, 1px `PANEL_BORDER`, radius 14, padding 14, flex column, gap from param.
  - `Lb(&str)` — `.lb`: mono 12, tracking 0.08em, `MUTED`.
  - `PressedButton { label, active, accent, on_click }` — 44px, radius 10; active = `accent` border + state bg, inactive = `BORDER_BTN`; used for KV (bg `KV_ON_BG`/fg `KV_ON_FG`), toggles (`TOGGLE_ON_BG`), presets.
  - `Chip { name, dot_color, dot_fill, active, on_click }` — 44px, radius 10, 9px dot + mono name; colors per the mockup's chip states.
  - `SegBar { segments: &[Seg] }` — 20px-tall radius-6 row, widths proportional to gib.
  - `Sparkline { points: &[(f64, f64)], color }` — `Canvas` with `prepaint`: area polygon at fill-opacity 0.16 + 2px stroke polyline, viewBox math 280×48 stretched to the element width.

- [ ] **Step 1:** Test the pure part: `sparkline_points(values: &[f64], w: f64, h: f64) -> Vec<(f64,f64)>` maps n values to n x-positions and y = h − v·h; test with 2, 30, and 1 values.
- [ ] **Step 2:** Build the six widgets; a compile-and-render smoke test in a hidden debug window is not required — visual check happens in Task 6+.
- [ ] **Step 3:** Commit: `feat: add the shared center widgets`

### Task 6: Top bar

**Files:**
- Create: `center/src/views/topbar.rs`, wire into `main.rs`

**Interfaces:**
- Consumes: `Snapshot`, widgets. Produces: `pub fn top_bar(s: &Snapshot, cx: ...) -> impl IntoElement`.

Layout per mockup lines 503–518: logo `Svg::data(LOGO_SVG)` 34px; title 19px/800 + subtitle 12px `MUTED` (total memory in GiB + CPU model); status pill (dot 10px + 14px/600 text, `PILL_ON_BG`/`PILL_OFF_BG`, running/stopped texts from the locale layer); version block (label / `v{version}` 15px/700 / note 12px amber-update-available or green-current from `update_hint`/freshness); 4 KPIs (decode, prefill, in-flight/queued, cache % — the last shows «—» until the cache counter exists); Restart (secondary) and Run/Stop (primary: `GPU` bg when stopped, transparent when running) buttons, both disabled while an action is busy. Every user-visible string comes from `strings` — English default, Russian table carries the mockup texts.

- [ ] **Step 1:** Implement; KPI strings format like the mockup (comma decimal separator, «—» for missing).
- [ ] **Step 2:** Verify with the real server: start it, watch the pill, KPIs, and version note update within 5s; stop it, all fields fall to stopped states. Screenshot both states.
- [ ] **Step 3:** Commit: `feat: render the command center top bar`

### Task 7: Hardware column

**Files:**
- Create: `center/src/views/hardware.rs`

**Interfaces:**
- Consumes: hardware telemetry (per-device load, clock, power, temperature) from the shared `fleet-models` telemetry module — written once for center and the mandara widget; center adds no sysfs reader of its own. Center-side: a `History` ring buffer (30 samples) per metric in `CenterView`, appended each poll tick.
- Memory panel: `MemPlan` → `SegBar` + legend rows (9px swatch, «label NN,N» GiB) + banner (`WARN_BG/WARN_FG` when `low`, else `OK_BG`/`MUTED`; texts from the locale layer, Russian values per the mockup).

- [ ] **Step 1:** Failing tests: `History` pushes drop the oldest past 30; `mem_plan` banner flips at free < 10 GiB.
- [ ] **Step 2:** Cards consume the telemetry readings; where a device exposes no source (NPU load has no sysfs on this kernel) the NPU card shows the model count as its first stat (mockup already does) and its load % is replaced by the model count until a source exists. A missing reading shows «—» and a flat baseline sparkline.
- [ ] **Step 3:** Build the three cards (28px load in device color, spec line from `machine` info, 3 stat pairs ЧАСТОТА/МОЩН./ТЕМП.) + sparklines from `History`; memory panel below.
- [ ] **Step 4:** Verify live: cards move while the server generates; memory bar matches `xenon status` figures. Screenshot.
- [ ] **Step 5:** Commit: `feat: add the hardware column with live telemetry`

### Task 8: Main model panel

**Files:**
- Create: `center/src/views/models.rs`

**Interfaces:**
- Consumes: `Snapshot.fleet` (BIG_MODELS entries with `FleetState`/`active`), config values. Produces: header («iGPU · ГЛАВНАЯ МОДЕЛЬ» + «chat · messages · responses · порт {status.port}»), 3 KV `PressedButton`s, 3 toggles (● /○ prefix per mockup), 5 model cards (name, sub + « · preview» for `is_custom`, speed line: measured tok/s when active else «—»), each card `on_click` → `actions::run(handle, Action::Switch(key))`.

- [ ] **Step 1:** KV presets map to `halogen_kv_pool_positions` values 262144 / 524288 / 1048576 — confirm against `docs/how-it-works.md` before wiring; toggles write `halogen_enable_thinking`, `halogen_vision_tower`, and the cache field via `set_config_field`, then mark the button with the applies-on-restart notice from the locale layer (the config layer's restart semantics, per TODO.md).
- [ ] **Step 2:** Model switch: confirm with the user's existing `use_model` flow; the card shows a busy ring while the switch runs, then the active state moves.
- [ ] **Step 3:** Verify live: clicking a card switches the served model; KV/toggle clicks land in the config file (`xenon config list` shows them). Screenshot.
- [ ] **Step 4:** Commit: `feat: add the main model panel with switching`

### Task 9: Specialists panel

**Files:**
- Create: `center/src/views/specialists.rs`

**Interfaces:**
- Produces pure, tested functions:
  - `categories(fleet: &[FleetModel]) -> Vec<Category>` — groups NPU-device models into 8 categories: Decision, Embedding, Rerank, Moderation+Guard, Text, Image, Speech (SpeechToText+TextToSpeech), Ocr; each row: locale label + endpoint string from the mockup table (Russian values: Решения, Эмбеддинги, Реранк, Модерация, Текст, Зрение · омни, Речь, Документы · картинки).
  - `presets(fleet) -> Vec<Preset>` — Всё выкл = empty; Голос = Speech tasks; RAG = Embedding+Rerank+Moderation+Guard; Всё = all except the largest ASR/TTS variant (mockup exclusion).
  - `exclusion_toggle(current, id, fleet) -> HashSet<String>` — selecting an ASR or TTS model clears the other variant of the same task (mockup `grp` behavior).

- [ ] **Step 1:** Tests for all three functions against a fixture fleet (both sizes: installed, missing, running, active).
- [ ] **Step 2:** Render: header counter «N of M loaded» (locale key, Russian per the mockup) from fleet states, «◆» suffix from `is_custom`, chip dot per `FleetState` (Running = filled NPU, Installed = hollow NPU border, Missing = grey), chips write `halogen_npu_models` through the config layer and re-snapshot.
- [ ] **Step 3:** Verify live: toggling a chip changes `xenon model list` resident/installed state; a preset applies in one click. Screenshot.
- [ ] **Step 4:** Commit: `feat: add the specialists panel with presets`

### Task 10: Right column — updates, endpoints, journal

**Files:**
- Create: `center/src/views/side.rs`

**Interfaces:**
- Updates: rows from `Snapshot.updates` (name, sub with arrow «0.21.0 → 0.23.4» amber or «current» green, 92px action button); header counter pending/all-current; footnote from the locale layer. All texts are locale keys. Row action per D6: opening `xenon upgrade` in a terminal is out of app scope — the button is inert status, or copies the command; decide with the user, default inert.
- Endpoints: 8 rows, dot green when the serving task is resident/running else grey, endpoint string, req/min — derived from `pretty_log::entries()` counts over the tail window (recommendation) or «—» until then.
- Journal: `Snapshot.log` rows (time `MUTED`, tag colored by panel, message `JOURNAL_TEXT`), mono 12, auto-scroll to bottom, keep the last 7+ visible.

- [ ] **Step 1:** Test `endpoint_counts(entries) -> HashMap<&str, u32>` on fixture log lines.
- [ ] **Step 2:** Render all three panels; verify live against `xenon status` and the real log file. Screenshot.
- [ ] **Step 3:** Commit: `feat: add the updates, endpoints, and journal panels`

### Task 11: Actions — start, stop, restart

**Files:**
- Modify: `center/src/actions.rs`

**Interfaces:**
- Extends the Task 4 module: `Action` gains `Start`, `Stop`, `Restart`; `run` reports progress into `CenterView.busy: Option<String>` and errors into `CenterView.error: Option<String>` (strings in MESSAGE_STYLE voice, one line + the follow-up command), and forces an immediate re-snapshot on completion. Lifecycle calls: `run_model(RunOptions)`, `stop_server()`, `use_model(UseOptions)`, `set_config_field` + rewrite.

- [ ] **Step 1:** Test the error-to-message mapping as a pure function (podman missing → «Docker/Podman not found. Run `xenon doctor`.»-style strings).
- [ ] **Step 2:** Wire the top bar buttons and model cards; disable all action buttons while `busy` is set; surface `error` as a one-line banner under the top bar until dismissed or the next success.
- [ ] **Step 3:** Verify live: Stop from the app stops the container (`podman ps` empty), Start brings it back with the pill flipping within 5s; Restart = stop + start. Screenshot the busy state during a start.
- [ ] **Step 4:** Commit: `feat: drive the server lifecycle from the app`

### Task 12: Fidelity pass and docs

**Files:**
- Modify: `center/src/views/*.rs`, root `README.md`, root `CHANGELOG.md` (single scoped commits per file group)

- [ ] **Step 1:** Open `center/mockup.html` in a browser at 1440×900 side-by-side with the app; walk every panel top-to-bottom; fix spacing, radii, font weights, and colors until indistinguishable at a glance. Log every deviation found and fixed in the commit message body.
- [ ] **Step 2:** README: a «Command center» section — what it is, how to run (`cd center && cargo run`), that it reads the same state as the CLI. CHANGELOG entry per repo conventions.
- [ ] **Step 3:** Final screenshots (running + stopped) attached to the commit or saved under `center/docs/`.
- [ ] **Step 4:** Commit: `docs: document the command center`

## Review focus

- Server down or mid-start: every panel must render stopped/«—» states without panics — pinned by Task 3 tests (`StatusOutput` down-shape) and Task 6 live check.
- Long actions (`run_model` waits for engine boot, minutes): UI must stay responsive and show busy — pinned by Task 11 step 3.
- Non-Strix host (no NPU, no amdgpu sysfs): `hwmon` readers return `None`, cards degrade to specs-only, app never crashes — pinned by Task 7 fixture tests.
- Config changes that apply on restart: toggles must say so, not silently pretend — pinned by Task 8 step 1.
- Missing fonts at runtime (assets not found): fall back to the system stack rather than failing to open the window — pinned by Task 2 error-path test.
- Another agent's in-flight lib refactor breaks the `xenon` path dependency: Tasks 1–5 must build with the dep commented out; only Tasks 3+ need the lib — stated in Task 1 step 1.

## Open decisions (recommendation given; user confirms at review)

1. Endpoints req/min source — recommend log-derived counts (Task 10); drop the panel only if the log lacks endpoint info.
2. Update row buttons — recommend inert status (D6 keeps applying in the CLI); an alternative is copying the `xenon upgrade` command to the clipboard.
3. NPU card load % — recommend model-count substitution until a kernel source exists.
4. Window resize — recommend resizable with the 280/1fr/330 grid (side columns fixed, center flexes), min size 1280×800.

## Kit migration (open workstream, 2026-12-21)

Replace the hand-written widget layer with the component kit
(`gpui-component` 1.0.0), styled by the Mandara palette alone. Steps,
each green and committed before the next:

1. [x] Theme bridge — `kit_theme.rs` feeds the live palette into the
      kit registry (`24f2236`).
2. [x] `PressedButton` draws through the kit `Button`; the builder API
      is unchanged, plus an `id` for buttons that share a label.
3. [x] `Chip` draws through the kit `Toggle` (`outline()` variant); the
      builder API is unchanged, plus an `id` per chip.
4. [x] `Lb` → kit `Label` (Styled, keeps the mono family and colour).
5. [x] `Sparkline` → kit `AreaChart`: the polygon fill at 0.16 maps,
      the line runs straight segments, no axes, no grid, no hover;
      the stroke width stays the kit's own.

## View-model refactor (2026-12-21)

The window state moved off globals into the view entity, closing the
eventing gap the first audit found: clicks and command outcomes now
repaint the same frame instead of waiting for the next poll tick.

- `app.rs` owns `CenterView` (snapshot, load histories, `UiState`),
  `UiState` (busy, stale, forced panels, pending switch, update marks,
  the queued config changes, the last command error), and `UiHook`, the
  handle every click acts through; it updates the state and asks for the
  repaint in one step. `main.rs` is the launcher only.
- `actions.rs` carries commands away on threads and reports their
  outcomes as `Event::Command`; the poll thread reports
  `Event::Snapshot(Ok/Err)`. A failed tick no longer freezes the page:
  the last snapshot stays up dimmed with a stale banner, and the last
  command error shows in a banner under the top bar.
- The GPU telemetry (`fleet_models::telemetry::GpuTelemetry`) rides in
  the snapshot; views read it from there and never touch sysfs, so the
  UI thread does no IO.
- Known platform limit: gpui 0.3.0 exposes no letter-spacing, so the
  mockup's `0.08em` / `-0.03em` tracking cannot render; the dead
  `LB_TRACKING`/`KPI_TRACKING` tokens are kept out of the code.

## Licensing decision (2026-12-21)

The user allows relicensing the center to GPL-3.0-or-later and reusing
Mandara's code. Decision recorded, not yet applied: the center stays on
`gpui-component` (Apache-2.0, compatible either way) because
`mandara-ui` is the shell's layer-screen surface, not a standalone
component library — reusing it drags the whole shell workspace and the
vendored patched gpui fork into the build. The Mandara integration
contract stays data-only (`$XDG_RUNTIME_DIR/desktop-colors.toml`,
version 1, thirteen roles, verified against the writer in
`mandara-theme/src/desktop_colors.rs`). Any future reference or pin
names the upstream repository `theHamdiz/mandara` on GitHub, never the
personal fork.
