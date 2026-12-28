# Xenon — decisions & ecosystem research

Working decision record. Captures the halogen / Strix Halo ecosystem research,
the choices made, what was verified live, and the plan. A living document — edit
freely, cross things out, add new decisions at the bottom.

_Last updated: 2026-12-19._

---

## TL;DR

- **xenon stays.** It is the only complete Rust management layer for
  halogen-flash-server. hal0 is Python — not a competitor for a Rust-only
  workflow.
- **hal0 is not adopted**, but its *patterns* are worth porting (stable alias,
  sentinel check, drift detection, persist-before-teardown).
- **Lemonade (AMD) is not a fit** for peonist `.hgn` models — it is
  GGUF / llama.cpp-centric.
- **GUI direction: GPUI (native Rust), not web.** Open niche — no GPUI
  halogen / inference dashboard exists yet.
- **Verified live:** arbitrary model names pass through to the loaded model;
  only known catalog ids that are not loaded get `404`. A stable client-side
  alias therefore removes config drift without a proxy and without a session
  restart.

---

## Context

- xenon was built for convenience: one Rust binary to manage
  halogen-flash-server, the models, the NPU sidecars, and the Claude Code /
  OpenCode integration. TUI and GUI were planned for later.
- hal0 (a more complete Strix Halo platform) was discovered — initially
  discouraging ("someone does it better").
- Resolution: hal0 is **Python**; xenon is **Rust-only by choice**. They are not
  in the same league for this workflow. xenon's niche — a complete Rust halogen
  manager — is uncontested.

---

## Ecosystem landscape

### peonist-ai (the engine + models)

| repo | stars | what |
|---|---|---|
| halogen-flash-server | 1652 | the server itself (the engine xenon manages) |
| halogen-server | 178 | Qwen3.8 27B variant |
| crucible | 19 | MoE expert compression toolkit |

### halogen tooling (third-party, mostly small)

| repo | stars | what |
|---|---|---|
| claudejaune/Qwen3.8-Halogen-Flash-Strix-Halo | 26 | upstream setup xenon grew from |
| johnlockejrr/halogen-scripts | 8 | coding-agent backend scripts |
| Quat3rnion/halogen-dashboard | 42 | realtime web dashboard (monitor only) |
| Quat3rnion/bf16-to-hgn | 10 | BF16 → halogen v2 converter |
| bacarndiaye/halogen-ui | 6 | read-only web monitor + optional chat |
| vjanelle/swamp-halogen-flash-server, zojeda/halogen-hardened, irr/…, Quat3rnion/halogen-scripts | 0 | installers / hardened podman / launchers |

### Strix Halo platforms (the "hal0 class")

hal0 (100★, Python), Lemonade (AMD, GGUF-centric), gufo (1624★), kyojin,
strixite, crucible-strix-halo, rulith, atlas, libosmos, talus/Strata, etc.
Nearly all run **GGUF**, not peonist `.hgn`.

### Rust-native / GPUI (xenon's actual league)

- **xenon** — the most complete Rust halogen manager found.
- Rust TUI monitors: `lhl/amdtop` (109★), `ur-grue/toptop` (22★), `iatop`.
- Rust inference engines (not managers): `talus` (58★), `atlas` (55★).
- GPUI apps exist for coding agents / editors (gentle-shell-gpui 754★,
  pi-gpui 283★, ChatGPUI 40★) and one GPUI llama.cpp GUI (`x-Zer0/llamaGUI`,
  6★) — **but no GPUI halogen / inference dashboard. Niche open.**

---

## Decisions

### D1 — xenon stays, Rust-only

xenon is kept. The criterion is language + focus: Rust, single-model,
single-port, lightweight. hal0 is rejected on language (Python), not on merit.

### D2 — port hal0's *patterns*, not its *architecture*

Take the targeted improvements (below). Do NOT take the platform architecture
(see "What not to port"). The discipline: every feature must serve the core
(one model, one port, easy, Rust) or it does not go in.

### D3 — stable alias for clients (the pain-killer)

Put a stable, non-catalog alias in the Claude / OpenCode configs instead of the
physical model id. Verified: an arbitrary name is served by whatever model is
loaded, so `switch` no longer rewrites client configs and the session does not
restart. (Open sub-decision: client-side alias vs server-side
`HALOGEN_MODEL_ID` — see Open questions.)

### D4 — GUI in GPUI, not web

The planned GUI is native Rust (GPUI), not a web dashboard. On-ethos (Rust,
native) and an open niche. Borrow "what to show" from halogen-dashboard /
halogen-ui / toptop, not their web stack.

### D5 — skip #6 and #7 (decided 2026-12-18, after live verification)

- **#6 RestartPreventExitStatus + stop_grace:** the containers carry no restart
  policy (`--rm`, no `--restart`), so there is no auto-restart to prevent. The
  existing stop grace already covers shutdown.
- **#7 image digest pinning:** pins conflict with `xenon upgrade --engine`,
  which pulls by tag; a pinned digest would silently block engine updates.

Recorded so a later reader mistakes neither for an oversight.

### D6 — updates check themselves, applying stays manual (2026-12-19)

The upstream registry cache (GHCR tags, model catalog, weight listings, TTL
one day) refreshes in the background from every command, so the facts the CLI
reports are never older than a day without anyone running `xenon update`.
`xenon init` alone holds briefly for a first fetch when no cache exists.
The engine image is never pulled, never replaced, and the server never
restarts on its own: a newer engine surfaces as a hint in status and model
use, and `xenon upgrade` applies it when the user says so.

### D7 — the haiku tier stays on the big model (2026-12-19, revised)

The first attempt pointed the Claude Code haiku tier at `qwen3.5-2b` on the
NPU to keep side calls (topic titles, compaction summaries) off the GPU
slots. It failed its live test: Claude Code routes WebFetch and WebSearch
summarisation through the haiku tier on `/v1/messages` — the official docs
call the tier "background functionality" — and no shipped NPU model serves
`/v1/messages`. The engine refuses with a capability error even on 0.23.8
(`'qwen3.5-2b' is a generation model: it answers on /v1/chat/completions,
not on /v1/messages`). The tier is back on [`CLIENT_MODEL_ALIAS`], and the
lesson is recorded: verify the client's contract before rerouting a tier.
The NPU path returns only when an `/v1/messages`-capable small model exists
(an LFM3 checkpoint the user supplies — the engine converts and serves it)
or when web tools move into xenon's MCP layer. The NPU set keeps
`qwen3.5-2b` — it is still the fast lane for direct chat requests, it reads
text only, calls no tools, takes a prompt of up to 16,384 tokens (verified
live: a 30,013-token prompt refuses with `400 context_length_exceeded` and
the counts named), and `flux2-klein-4b` stays opt-in for image generation.

### D8 — the NPU catalog is data, and the profile owns a memory budget
(2026-12-19)

Verified against NPU.md: every NPU model named in `HALOGEN_NPU_MODELS` is
fetched and served **at startup** — there is no lazy per-request loading, and
the models are not unloaded. Their files sit in unswappable host memory and
fill "as used, up to about the size of the files"; the server adds the named
set up at startup and warns, and a request that no longer fits answers 503
`host_memory` past `HALOGEN_NPU_HOST_FLOOR_GIB` (4). A profile's NPU list
must therefore fit as a whole, and the profile owns the arithmetic:
sum(NPU model sizes) + Flash weights + KV pool + `HOST_RESERVE_GIB` ≤ host
memory, with the per-model sizes from NPU.md as data. The type rules xenon
validates, straight from main NPU.md: **one big model** is structural (one
checkpoint per server process); **at most one speech model** ("One speech
model is served at a time. Name `qwen3-asr-0.6b` or `qwen3-asr-1.7b` in
`HALOGEN_NPU_MODELS`, not both") and **at most one text-to-speech model**
("One text-to-speech model is served at a time") are documented exclusions;
**one image model** is moot today — the catalog carries only
`flux2-klein-4b`, and no one-image rule exists, so the budget governs until
upstream ships a second. Decisions, embeddings and the rest coexist by
design (the d3 pair is even measured together, with d3-nano's picture
questions up to 25 % slower beside d3-lite), so the budget rules them, not
a type count. Dependency rules to warn on and offer to fix (the docs say
the partner's files are shared or "fetched with it"): `qwen3-reranker-0.6b`
and the guards (`qwen3guard-gen-0.6b`, `qwen3guard-stream-0.6b`,
`halogen-spotter-0.6b`) sit on `qwen3-embedding-0.6b`'s device files;
`qwen3-reranker-4b` on `qwen3-embedding-4b`; `wemm-embedding-4b` on
`decider-4b`'s programs. A speech model, images above 512x512,
`embeddinggemma-2` and `wemm`'s pictures take turns at the NPU's memory; a
request that cannot fit 503s (256x256 and 512x512 always fit, the server
closes idle parts and retries, and `amdxdna` "Failed to alloc dev bo
memory" lines in dmesg are the driver turning down a first try). Open
question, treat as a warning in `profile check` until verified live: the
documented one-at-a-time rules are about the vendor pairs (the two ASR
sizes, the two TTS sizes); whether the server counts a speech-capable custom
path (`LFM3-Audio-2B`, `LFM3-Omni-2B`) in either group is undocumented, so
naming one beside `qwen3-asr-*` or `qwen3-tts-*` warns rather than refuses.
The NPU runs in the single-container topology only.
Catalog facts worth keeping: `flux2-klein-4b` ≈ 8 GB (7.6 live), ASR 1.6/4
GB, TTS 4/5 GB, `embeddinggemma-2` 1.1 GB, twelve models ≈ 43 GB;
`qwen3.5-2b` serves `/v1/chat/completions`; `halogen-spotter-0.6b` is the
agent guard's tool-result reader; ASR takes a WAV up to 20 min or 25 MiB, TTS
up to 4,096 characters, flux 256–1024 with edits at 512x512 (1024 with one
picture). Preview big models (Flint 40B MoE with ~2.5B active, Inkling-2-Mini
1M) ship as separate image tags picked by `HALOGEN_SERVE_MODEL` — the
registry already carries this. `halogen quant` (0.22.1+) turns a fine-tune
into a checkpoint.

### D10 — the manager knows the models, the tools route by task
(2026-12-19)

The program must know everything about every model: its tasks, parameters
(context, architecture, quantization), and which one is active right now —
the task catalog (D8's data) plus the live state `/health` reports. A chat
model cannot route a "draw me a picture" request on its own: the routing is
the tool layer. The deferred `xenon mcp` server is the shape — it exposes
`generate_image`, `transcribe`, `speak` and the rest as tools bound to the
catalog entries, so a client (Claude Code) sees the models' abilities and
the model calls the right endpoint by task. Until then a client has to name
the `model` field itself.

### D11 — lifecycle practices the manager still owes (2026-12-19)

Comparing xenon with what mature local-inference managers treat as hygiene,
the base is kept (atomic writes, backups, checksums, rootless isolation,
standard contracts), and the gap is the lifecycle over time: blue-green
engine upgrades (pull before stop), a metrics history with trends, a
machine-readable journal of manager actions, proactive notifications from
the background refresh, a crash-loop guard, and a dry-run mode for
destructive operations. Recorded as the lifecycle checklist in TODO.md.

### D9 — safe switching and the host floor (2026-12-19)

The switch stays stop + start (the engine reads its checkpoint once); the
stop grace stays at 60 s — the engine flushes the last turn to the disk cache
when it stops, and a shorter grace loses exactly what the cache is for. The
GTT leak that strands a host until reboot (issues #34/#79) is guarded by the
engine itself since 0.11.9: it reads the driver counters before the start and
refuses or names the state; xenon adds no duplicate, it surfaces the log
line. Host facts verified live on this machine (CachyOS kernel 7.3.9): the
gfx1151 floor is Linux 6.18.4 with `CONFIG_HSA_AMD_SVM` (SVM bit `0x08000000`
set on the KFD node with `gfx_target_version` 110501, and
`cwsr_size = ctl_stack_size + (simd_count / 2) * 479232` holds), the BIOS
UMA carve-out is 2 GiB (the minimum, not the Auto-64 GiB trap), and
`amd_iommu` is on — NPU works; turning it off would buy 13–16 % of prefill
and take the NPU away (`iommu=pt` keeps the NPU but has no measured prefill
gain). After any unclean exit, check
`mem_info_gtt_used` before the next start. Upgrades leave the previous
build's prompt-cache subtree behind and the 64 GiB bound is per current
subtree; the mount landed, the whole-directory budget and the prune hint
after a successful upgrade stay on the lifecycle list. CachyOS host
notes from NPU.md: the packages are `xrt` and `xrt-plugin-amdxdna` with the
libraries in `/usr/lib`; only the image's own XRT (2.27) is needed unless
the NPU driver refuses it — then each of the three libraries
(`libxrt_coreutil.so.2`, `libxrt_core.so.2`, `libxrt_driver_xdna.so.2`) is
mounted twice, at `/opt/xilinx/xrt/lib/` and at its own system path, and an
`/opt/xilinx/xrt` holding only symlinks is never mounted (they dangle inside
the container). Doctor items beyond the hardware checks: probe the client
alias against the running server (the pass-through of unknown names is
verified live but is not a contract; the server-side fallback is
`HALOGEN_MODEL_ID`), keep the alias clear of NPU model ids and OpenAI names
— on `/v1/moderations` an unknown or OpenAI name goes to the moderation
model, which is that endpoint's contract, while chat passes unknown names to
the Flash model — and keep the existing `ModelMismatch` status warning as
the running check of the same drift.

---

## Verified findings (live, 2026-12-18)

### Server routing (curl, max_tokens=1, against the running qwen4 server)

| request model | result |
|---|---|
| `definitely-not-my-model` (chat/completions **and** messages) | **200**, served by `halogen-qwen4-35b-a3b` |
| `halogen-definitely-not-real` | **200** |
| `halogen-qwen3.8-flash-next` (old incident id) | **404** `model_not_found` |

Conclusion: the engine 404s **only** on a recognized catalog id that is not
loaded; arbitrary names pass through to the loaded model. A stable alias works
with no proxy. (Since 0.23.5 — before that, wrong names were served too, which
is why "yesterday worked, today broke".)

### xenon code claims (confirmed in source)

| # | claim | status |
|---|---|---|
| 2 | `switch.rs` persists last-used **after** stopping the old container (`prepare_switch` ~L103 → `set_last_used_model` ~L107); a crash between them resurrects the old model | confirmed |
| 4 | `probe.rs` treats **any 2xx** on `/v1/models` as ready (`get_ok` → `status().is_success()`); no output check | confirmed |
| 5 | `switch.rs` runs `sync_opencode_config` (~L109) **before** `spawn_start` (~L122); claude-sync is after `wait_for_answer` (~L124) | confirmed |
| 3 | no drift detection in `src/server` (no live-container-env vs config check) | confirmed — new feature |

### hal0 code claims

The line-level references (manager.py, router.py, v1.py, halogen.py, drift.py)
come from a sub-agent reading hal0's source; **not independently line-audited
here**. The architecture is consistent with hal0's public docs (slots,
dispatcher, per-slot aliases, autoload, drift), so the picture is plausible.

---

## Plan — waves (by value and risk)

| wave | items | why |
|---|---|---|
| **1 — safe, do now** | #2 persist-before-teardown · #5 opencode-sync timing · #6 RestartPreventExitStatus + stop_grace · #7 image digest pinning | small, low-risk, fix real bugs — each a separate commit with a test and a green gate |
| **2 — the pain** | #1 stable alias | closes config drift; needs the client-vs-server decision first |
| **3 — honest status** | #4 sentinel output-check · #3 drift detection | additive features, each tested |
| **not now** | #8 stall semantics (timeout ≠ death) | only matters if a resident serve mode appears |

### The eight patterns (from hal0)

| # | pattern | effort | effect on xenon |
|---|---|---|---|
| 1 | stable alias instead of physical id in client configs | S | switch stops touching configs; no session restart |
| 2 | persist intent before teardown | XS | closes the crash window that resurrects the old model |
| 3 | drift: live container env vs rendered config | S–M | status says "container runs an old model, restart needed" |
| 4 | sentinel output check after transport-ready | S | one chat-turn probe (~60 s, thinking off); "output-proof", not just "transport-proof" |
| 5 | honest loading-window UX | S | switch configs only once the target answers; align opencode-sync timing |
| 6 | RestartPreventExitStatus=(1,2) + stop_grace 120 s | XS | no auto-restart after an engine fail-exit |
| 7 | image digest pinning (@sha256) | XS | protects against a silently moved tag |
| 8 | stall semantics (timeout ≠ death, strike ceiling) | M | only if a resident serve mode appears |

---

## What NOT to port

- SQLite registry with an id⇄name bridge (xenon has an enum and one port).
- Multi-slot anything: GPU arbiter, preload/evict, capacity admission, reaper
  with priority/LRU — all of that solves *several* models competing; xenon holds
  one.
- systemd units + reconciliation with `systemctl`.
- The routing ladder and omni_router.
- A full web dashboard + metrics DB + ComfyUI / agent board.
- hal0's back-compat alias layer.

Reason: xenon is single-model, single-port, lightweight by design. Porting the
platform turns it into hal0-lite.

---

## Honest caveat

Even with a stable alias, a switch **kills the in-flight request** and gives a
**minutes-long availability window** (model load). That is inherent to the
one-container-one-port model. hal0 smooths it with `503 + Retry-After` and a
stable alias, but does not remove it. The alias removes the *daily* pain
(config drift, session restarts), not the *physics* of swapping.

---

## Open questions

1. ~~**Alias placement (#1)**~~ — **decided: client-side.** Implemented and
   verified live 2026-12-18 (a curl under the alias name got 200, served by the
   loaded model); the Claude and OpenCode configs were migrated to it. One
   caveat: sessions started *before* the migration still hold the physical id in
   their environment — on a model switch they get a 404 until restarted. New
   sessions are immune.
2. **GPUI GUI:** how far to invest? GPUI is Zed's framework — real and used
   outside Zed, but young (thinner docs/ecosystem than egui/iced). A polished
   GUI is genuine work vs the current CLI + widget.
3. **TUI first?** A Rust TUI (ratatui) is a smaller step than a GPUI GUI and
   could precede it.

---

## Next steps

- [x] Wave 1: #2 persist-before-teardown — done 2026-12-18
      (`fix: persist the model choice before the old container stops`).
      #5 became moot with #1: a switch no longer touches the OpenCode config.
      #6, #7 skipped — see D5.
- [x] Alias placement decided (client-side) and #1 implemented — done
      2026-12-18 (`feat: give clients one stable model name that follows the
      server`); live configs migrated, backups kept.
- [x] Wave 3: #4 sentinel (`fix: call the server ready only when it completes
      a request`) and #3 drift (`fix: warn when the running model is not the
      selected one`) — done 2026-12-18.
- [x] Legacy cleanup: the old `hfs` names are gone from code, docs, and links
      (`chore: drop the legacy hfs names from code, docs, and links`).
- [ ] Decide the GUI direction (GPUI vs TUI-first) and sketch what it shows —
      deferred; TUI-first is the cheaper step if it ever happens.

---

## Halogen model settings — study

Research into how Halogen Flash configures a model, for a future xenon function
that changes model settings (context, KV, slots, thinking, …). Study only — no
code written; implementation is a separate task, not this document's concern.

### The rule behind everything

Halogen reads every setting from an environment variable **once, at startup**.
There is no runtime knob — "change a setting" always means "restart the server
with new env". Any xenon function for model settings must say so plainly: the
change lands on the next start, not now.

### The three knobs that are not one

| flag | default | what it controls |
|---|---|---|
| `HALOGEN_CTX` | 262144 | the most context **one request** may use (the model's full native context); bounds a request, not an allocation |
| `HALOGEN_KV_POOL_POSITIONS` | 2×CTX | **the memory knob** — attention positions resident across all conversations, ~29.5 KiB each (default checkpoint, scratch included; 24.7 on Qwen4-35B-A3B, 14.1 with KV8); decides how many conversations fit |
| `HALOGEN_KV_SLOTS` | 4 (8 on Qwen4-35B-A3B, since 0.23.3) | how many conversations generate **at once**; a latency policy, not memory (~115 MB a slot, half that since 0.20.5) |

Sizing rule: `pool >= sessions × (prompt + max_tokens)`; a request reserves its
prompt plus `max_tokens` positions on admission. Companions: `HALOGEN_KV8`
(8-bit cache, nearly halves memory, **NUMERIC** — answers can differ),
`HALOGEN_MAX_TOK` (prefill chunk / working memory: 32768 → 12.6 GiB, 16384 →
8.1 GiB), `HALOGEN_HOST_RESERVE_GIB` (RAM left for the OS and the n-gram table).

### Per-model defaults differ

Qwen4-35B-A3B: id `halogen-qwen4-35b-a3b`, **native context 1M** (262144 is the
shipped default `HALOGEN_CTX`, not a model limit; past 262k needs no YaRN on
this model — YaRN is for Flash-Next and 27B), **8 slots** by default (since
0.23.3; images 0.23.0–0.23.2 served 4), sampling default = Qwen thinking-mode
(temperature 1.0, top_p 0.95, top_k 20; `HALOGEN_TEMPERATURE=0` → greedy),
thinking levels `low / high / xhigh / off` (medium maps to high), vision
optional (`vision.hgn` + `HALOGEN_VISION_TOWER=1`), draft head `drafter-v2.hgn`
plus an optional block drafter (`qwen4-35b-a3b-dflash2-mixed.hgn`, 0.23.6+,
`HALOGEN_DF2_FILE=none` turns it off). Memory at defaults ≈ 17 GiB weights +
25 GiB KV pool / working memory.

### Some opt-ins are a different model, not a faster model

These change the arithmetic or the answers, so a settings function must warn,
not silently set:

- **1M context on Flash-Next / 27B** — `HALOGEN_ROPE_YARN=4
  HALOGEN_CTX=1048576`: rescales RoPE, quality cost on short prompts; past the
  native 262k the server caps `HALOGEN_MAX_TOK` at 16384. On Qwen4-35B-A3B 1M
  is native: set `HALOGEN_CTX` alone, no YaRN.
- **`HALOGEN_INDEXER_BUDGET=4096/8192`** — attends more tokens, different
  answers on long prompts.
- **`HALOGEN_KV8`** — 8-bit cache, NUMERIC.
- **`HALOGEN_COMPOSABLE_CONTEXT=1`** — preview; reused answers close to, not
  byte-identical with, fresh ones.

### Where xenon already stands

Every configured `HALOGEN_*` key reaches the container (`spec.rs`
`push_configured_env`): the wired specials (`HALOGEN_CTX`, `KV_SLOTS`,
`KV8`, `KV_POOL_POSITIONS`, `REASONING_EFFORT`, `COMPOSABLE_CONTEXT`,
`MODEL_ID`, `VISION_TOWER`) keep their dedicated handling, and the rest —
`MAX_TOK`, sampling defaults, thinking budget, and the other engine flags the
config layer owns — ride the generic pass. Changeable via `xenon config set` +
restart; `--lowvram` is KV8 + ht43. `HALOGEN_API_PORT` now drives the
container's listening port, separate from the host `PORT`.

Every documented engine flag now has a config key (`HALOGEN_DF2_FILE` landed
2026-12-19) and the three host-path keys mount automatically (`CACHE_DIR`,
`RECORD_DIR`, `CHAT_TEMPLATE`) — the cache doubles as the
conversations-survive-a-restart switch: set to enable, empty to remove.
1M YaRN, `INDEXER_BUDGET`, and `PROMPT_CACHE` became config keys earlier.
No per-model profile exists. Every engine parameter lives in `config.env` as
a `HALOGEN_*` key, and parameters apply at container start — halogen reads
env once at startup, so there is no runtime knob. Semantic validation of
parameter writes lives in the shared module `src/config/validation/`
(commit 18aea59): context past native without documented YaRN, pool below
context, cap violations, answer-changing opt-ins (KV8, composable context,
indexer), and the D8 budget — sum of NPU model sizes plus weights, pool,
and host reserve must fit host memory.

The preset approach is superseded: it was removed as a mistaken
implementation. Profiles were renamed to presets on 2026-12-22; commit
18aea59 added the shared validation module above, and af5a22c removed the
preset subsystem entirely — CLI commands, the overlay wiring in start and
switch, the `ACTIVE_PRESET` state key, the modules, and the docs. The
machine's preset files and `ACTIVE_PRESET` are deleted from the machine
config dir. The requirement stands: the future function that changes model
settings must respect rules 1–5 below.

### What a future function must respect

1. Settings apply on restart, never live — the UI must say so.
2. Answer-changing opt-ins (1M on Flash-Next/27B, indexer, KV8, composable)
   carry a warning; on Qwen4-35B-A3B 1M is native and needs no YaRN.
3. Context, memory, and concurrency are three knobs; a "context" change that
   also needs the pool resized must say so (`pool >= sessions × (prompt +
   max_tokens)`).
4. Per-model profiles are the natural shape (hal0 has them; xenon does not).
5. The settings own a memory budget: NPU models load at startup and are not
   unloaded, so sum(NPU sizes) + weights + pool + host reserve must fit
   (D8, enforced in `src/config/validation/`); the pool auto-fit may lower
   what was asked — show what the server actually chose.

---

## Changelog of this document

- 2026-12-18 — created: ecosystem research, decisions D1–D4, verified findings,
  wave plan, what-not-to-port, open questions.
- 2026-12-18 — waves 1–3 landed (alias, persist-before-teardown, sentinel,
  drift) plus the legacy cleanup; D5 records why #6/#7 are skipped; open
  question 1 closed (client-side alias, verified live).
- 2026-12-18 — added: Halogen model settings study (startup-only env, the three
  knobs CTX / KV_POOL_POSITIONS / KV_SLOTS, per-model defaults, answer-changing
  opt-ins, what xenon wires vs not). Study only — no code.
- 2026-12-18 — wave 1 (wiring) landed: every configured engine flag reaches the
  container; `HALOGEN_API_PORT` split from `PORT`; "Where xenon already stands"
  updated to match.
- 2026-12-19 — study verified against upstream docs on main (FLAGS.md,
  configuration.md, qwen4-35b-a3b.md): corrected Qwen4-35B-A3B native context
  (1M, not 262144), per-model position costs, KV_SLOTS 8 since 0.23.3, the
  block drafter and `HALOGEN_DF2_FILE`; marked YaRN / indexer / prompt-cache
  keys as now present in code.
- 2026-12-19 — D6 added: automatic background registry refresh from every
  command; applying updates stays manual.
- 2026-12-19 — D7 added: Claude Code haiku tier to the NPU generate model;
  the default NPU set gained `qwen3.5-2b`, `flux2-klein-4b` stays opt-in.
- 2026-12-19 — D8 added: the NPU catalog as data and the profile's memory
  budget (startup loading, no lazy load, 503 host_memory, single-container
  only); D9 added: safe switching (60 s grace, engine-side GTT guard) and the
  verified host floor (kernel/SVM, UMA carve-out, amd_iommu trade).
- 2026-12-19 — corrected against main NPU.md: one speech model and one
  text-to-speech model at a time are hard exclusion groups (D8); `qwen3.5-2b`
  is text-only, no tools, 16,384-token prompt cap and a 400 past it (D7);
  CachyOS XRT mounts, `iommu=pt`, and the alias doctor items recorded (D9).
- 2026-12-19 — honesty pass: the 400-past-16k behavior of `qwen3.5-2b` is
  undocumented, not verified (D7); LFM3-Audio/Omni membership in the speech
  groups is an open question, warn in `profile check` (D8). Live checks
  pending the next server restart.
- 2026-12-19 — profiles landed: TOML storage under the machine config dir,
  the task-keyed model catalog, `profile list/show/check/use/unset`, and the
  overlay at start (environment beats profile, profile beats the settings
  file; a profile written for another model carries only its NPU set).
- 2026-12-19 — live checks closed the open questions: the server restarts
  with `qwen3.5-2b` in and `flux2-klein-4b` out; `qwen3.5-2b` answers chat;
  a 30k-token prompt refuses with `400 context_length_exceeded` and the
  counts named (D7).
- 2026-12-28 — the preset approach recorded as superseded and removed as a
  mistaken implementation: 18aea59 added the shared validation module
  (`src/config/validation/`), af5a22c removed the preset subsystem. "Where
  xenon already stands" now describes the present: parameters live in
  `config.env`, apply at container start, and validate on write.