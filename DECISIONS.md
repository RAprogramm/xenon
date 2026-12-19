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

### D7 — client side calls go to the NPU (2026-12-19)

Claude Code's haiku-tier calls (topic titles, compaction summaries) named the
same big model as the main chat, so every side call generated beside it and
roughly halved its speed. The Claude integration now points the haiku tier at
`qwen3.5-2b` when the machine serves it on the NPU: the NPU takes no GPU KV
slot, so a side call costs the main chat nothing. The default NPU set gained
`qwen3.5-2b`; `flux2-klein-4b` stays opt-in and is named only when the user
asks for image generation.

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

Still out: host-path keys (`CACHE_DIR`, `RECORD_DIR`, `CHAT_TEMPLATE`) wait
for mount support; `HALOGEN_DF2_FILE` (0.23.6) has no config key yet. 1M YaRN,
`INDEXER_BUDGET`, and `PROMPT_CACHE` became config keys after this paragraph
was first written. There is no per-model profile (a named set of settings per
model — hal0's "profile") and no single command to show or change the current
model's settings.

### What a future function must respect

1. Settings apply on restart, never live — the UI must say so.
2. Answer-changing opt-ins (1M, indexer, KV8, composable) carry a warning.
3. Context, memory, and concurrency are three knobs; a "context" change that
   also needs the pool resized must say so (`pool >= sessions × (prompt +
   max_tokens)`).
4. Per-model profiles are the natural shape (hal0 has them; xenon does not).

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