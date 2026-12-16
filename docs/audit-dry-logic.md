# DRY and Logic Audit

Audit date: 2026-12-10. Scope: every Rust file under `src/` (about 23k lines).

## Method

Six parallel read-only reviewers covered `config+core`, `cli+completions`, `registry`,
`weights+models+npu`, `setup+integrations+system+dev`, and `server`. A separate
cross-module pass checked helpers repeated between groups. Every finding below was
read against the current source file and carries a `path:line` reference. Findings
marked **verified** were additionally checked by hand after the reviewers returned.

## Environment constraints

The target machine has **no GRUB** and boots through **systemd-boot**; systemd is
present. GRUB-specific fixes (`NPU-L03`, `SET-D04`, `SET-L01`, `REG-L02`) do not
apply on this machine. The systemd-boot paths (`patch_systemd_boot` in
`src/npu/host.rs` and `apply_kernel_params` in `src/setup/preflight.rs`) are the
ones that matter and were not covered by the original audit. An earlier version
of this document incorrectly claimed there was no systemd and no device groups;
that claim was withdrawn on 2026-12-10 after the user corrected it.

## How to use this checklist

- One checkbox is one fix. One fix is one commit.
- Never uncheck an item before its commit exists.
- Commit message format (no issue number exists, so no `#` prefix):

```text
fix: <short description> (AUDIT <ID>)

Problem: <what is broken, including the user-visible effect>
Found: 2026-12-10 DRY/logic audit, docs/audit-dry-logic.md (<reviewer or manual verification>)
Fix: <what changed and why it now behaves correctly>
```

- Run `cargo +nightly fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings -W clippy::pedantic -W clippy::nursery`, and `cargo nextest run --all-features` before each commit. Long test runs go to the background with a log file.
- Never push. Commit only.

## Summary

Every item below is fixed; the fix log names the commit for each.

| Group | DRY | Logic | Total |
|---|---:|---:|---:|
| `config` + core (`error`, `http`, `hash`) | 11 | 18 | 29 |
| `cli` + `completions` | 6 | 9 | 15 |
| `registry` | 16 | 15 | 31 |
| `weights` | 8 | 9 | 17 |
| `models` | 4 | 5 | 9 |
| `npu` | 6 | 13 | 19 |
| `setup` + `integrations` + `system` + `dev` | 14 | 18 | 32 |
| `server` | 11 | 18 | 29 |
| **Total** | **76** | **105** | **181** |

The manual cross-module pass confirmed these diverged duplicates: `size_number_and_unit`
(`weights/downloader.rs:372` vs `models/table.rs:153`, different unit tables),
`weights_fresh` (`weights/integrity.rs:161` vs `weights/checker.rs:259`, one dead),
`set_permissions` (`config/state.rs:131` vs `config/search.rs:289`),
`pull_image_if_missing` (`server/run.rs:324` vs `server/npu_serve.rs:238`),
`host_memory_gib` (`server/mod.rs:95` vs `registry/npu.rs:393`, identical),
`format_context` (`models/commands.rs:258` vs `models/table.rs:386`, identical), and
the JSON settings helpers in `integrations/claude.rs` and `integrations/opencode.rs`.
They are listed once each in the sections below.

---

## config + core

### DRY

- [x] **CFG-D01** `config/mod.rs:141-152` (medium) — 12 keys are listed twice in `CONFIG_ALLOWED_KEYS` (126 entries, 114 unique), so `from_environment` calls `set_config_field` twice per duplicated key. **Verified.** Evidence: `"HALOGEN_MODEL_ID",` at lines 50 and 141. Fix: delete the second block of true duplicates; keep only genuinely new keys (`HALOGEN_EXTRA_ENV`, `HALOGEN_INKLING_IMAGE`, `HALOGEN_FLINT_IMAGE`, `HF_TOKEN`, `BIND_HOST`, `PORT`, `MODELS_DIR`, checksums).
- [x] **CFG-D02** `config/fields/mod.rs:114-127,143-177,185-220` (medium) — the ordered list of 12 field groups is hand-maintained in `all_keys`, `try_set_all`, `try_get_all`, and the whitelist: four places to update. Fix: one table of groups with `keys`/`set`/`get` accessors; derive all four lists from it Commit: `f04f2d7`.
- [x] **CFG-D03** `config/fields/model.rs:33,81,105` vs `config/fields/core.rs:41,93,120` (medium) — `HALOGEN_QWEN_HF_URL` is handled by two groups; `try_set_all` consults core first, so the `model.rs` arms are dead. Fix: keep one owner, reject cross-group duplicates loudly Commit: `f04f2d7`.
- [x] **CFG-D04** `config/search.rs:189-206` vs `385-401` (medium) — `enable_search_in_config` has zero callers while `cmd_install` re-implements its filter/push/rewrite block inline. Fix: call the helper from `cmd_install`. Commit: `1d2743a`.
- [x] **CFG-D05** `config/search.rs:222-250` vs `257-287` (medium) — `stop_search_container_async` is a line-for-line clone of `stop_search_container` and has no callers. Fix: delete it. Commit: `4267bea`.
- [x] **CFG-D06** `config/search.rs:76-82,176-180,647-653` (medium) — "port + 1, skip 8730/8731" exists three times with `if` in two places and `while` in the third. Fix: one `fn search_port_for(port: u16) -> u16` with the `while` semantics. Commit: `10d0f45`.
- [x] **CFG-D07** `config/state.rs:131-145` vs `config/search.rs:289-302` (low) — two divergent copies of `set_permissions`; the state version sets 0o600 on a directory and then overwrites it with 0o700. Fix: one shared helper with a single `if path.is_dir()` branch. Commit: `9676aa7`.
- [x] **CFG-D08** `config/mod.rs:447-451`, `config/search.rs:22-25,31-34`, `config/state.rs:17-20` (low) — the `dirs::config_dir().unwrap_or_else(...).join("halogen-flash")` chain is repeated four times. Fix: `pub fn base_config_dir() -> PathBuf`. The `integrations/install.rs` copy of the same chain is gone too. Commit: `bb1e843`.
- [x] **CFG-D09** `http.rs:20-27` vs `34-41` (low) — `client()` duplicates `client_with_timeout` with `DEFAULT_TIMEOUT` pasted in. Fix: `client()` delegates to `client_with_timeout(DEFAULT_TIMEOUT)` Commit: `118bafc`.
- [x] **CFG-D10** `config/images.rs:84-85,126-127,138-139,152-153,199-200` (low) — tag extraction plus the "starts with digit" test is copy-pasted five times. Fix: `fn numeric_tag(image: &str) -> Option<&str>`. Commit: `0a5c1c6`.
- [x] **CFG-D11** `config/loader.rs:50-104` vs `111-161` (medium) — the two parse loops (trim, comment skip, `split_once('=')`, key validation, whitelist) differ only in error-vs-warn and env lookup. Fix: one loop parameterized by failure policy and optional env lookup. Commit: `112f3cd`.

### Logic

- [x] **CFG-L01** `config/search.rs:341` (high) — `cmd_status` checks search configuration against a fresh `Config::default()`; its `_config` argument is unused, so "pointed" always reports "no". **Verified.** Fix: `is_search_configured(_config)`.
- [x] **CFG-L02** `config/search.rs:489` (high) — `cmd_test` repeats the mistake; `xenon search test` always fails with "not pointed at the service". **Verified.** Fix: pass the real `config` argument.
- [x] **CFG-L03** `config/search.rs:649-651` vs `177-179` (medium) — `get_search_port` skips 8730/8731 with one `if`, `build_search_url` with `while`; for `PORT=8729` the URL says 8732 while the container listens on 8731. Fix: one shared function with `while` semantics and an overflow guard for 65535. Commits: `10d0f45`, `6cc875f`.
- [x] **CFG-L04** `config/search.rs:78-82` (medium) — `_search_port` is computed with a third divergent skip rule and never used. Fix: delete the computation. Commit: `10d0f45`.
- [x] **CFG-L05** `config/loader.rs:157` (medium) — `load_config_ignoring_unknown_keys` never applies environment precedence, so `xenon config list/get` shows file values even when env overrides are active. Fix: apply the same `lookup(key)` as `load_config_with_env`. Commit: `112f3cd`.
- [x] **CFG-L06** `config/mod.rs:390-392` (medium) — `get_bool` treats any present env value as authoritative: `TRUE`, `2`, and typos all become `false` instead of falling back to the file value. Fix: short-circuit only on known bool forms.
- [x] **CFG-L07** `config/mod.rs:324` (low) — `from_environment` discards parse errors with `let _ =`, so `HALOGEN_PORT=abc` is silently dropped while the same value in a file is a hard error. Fix: collect and return the first error, or warn consistently. Commit: `4267bea`.
- [x] **CFG-L08** `config/fields/network.rs:23-29` (medium) — `halogen_api_port`, `halogen_web_search_url`, `halogen_api_key_file`, `halogen_port`, `halogen_bind`, `halogen_engine`, `halogen_access_log` are written but never read; `validate_for_start` only checks the aliases, so `HALOGEN_BIND`/`HALOGEN_PORT` alone parse fine yet the server fails with "PORT not set". Fix: map them to the alias fields or remove the dead keys. Commit: `685b0b7`.
- [x] **CFG-L09** `config/search.rs:155-160` (medium) — `is_search_configured` only inspects `halogen_extra_env` and ignores the dedicated `HALOGEN_WEB_SEARCH_URL` parsed into `halogen_web_search_url`. Fix: check both. Commit: `babc68c`.
- [x] **CFG-L10** `config/images.rs:114-121` (medium) — `resolve_moving_tag`'s success branch is unreachable because `image_version_upstream` always returns `Err("Upstream version check not implemented")`. Fix: implement the lookup via `registry/upstream.rs` or delete the wrapper. Commit: `babc68c`.
- [x] **CFG-L11** `config/search.rs:596-597` vs `17` (low) — `is_search_supported` hardcodes `21` while `MIN_SEARCH_VERSION = "0.21.0"` is never used. Fix: parse the constant into parts and compare against it. Commit: `babc68c`.
- [x] **CFG-L12** `config/search.rs:367-371` vs `385` (medium) — `cmd_install` accepts a machine fallback in its existence check but then loads the local file unconditionally, failing with `ConfigNotFound` when only the fallback exists. Fix: load from whichever path exists. Commit: `babc68c`.
- [x] **CFG-L13** `config/images.rs:276-284` (low) — decimal suffixes are mapped to binary multipliers (`GB` → 1_073_741_824), overcounting a true decimal GB by 7.4%. Fix: confirm podman's base; use 10⁹/10⁶/10³ for decimal rows if it is decimal. Commit: `6a36a57`.
- [x] **CFG-L14** `config/images.rs:240-244,268-272` (low) — `podman image inspect --format {{.Size}}` is parsed with `.unwrap_or(0)`, silently reporting 0 bytes freed. Fix: map parse failure to an error. Commit: `6a36a57`.
- [x] **CFG-L15** `config/state.rs:67` (low) — `write_state` is documented as "(atomic, with backup)" but creates no backup. Fix: implement the backup or correct the doc. Commit: `6a36a57`.
- [x] **CFG-L16** `config/loader.rs:54-56,114-116,202-204` (low) — every `read_to_string` failure (permissions, directory, invalid UTF-8) is flattened into `ConfigNotFound`. Fix: map `ErrorKind::NotFound` only, propagate the rest as I/O errors. Commit: `4267bea`.
- [x] **CFG-L17** `config/mod.rs:379-383` vs `loader.rs:98` (low) — empty env values override the file in the loader but count as unset in `get_string`. Fix: filter empty env values in the loader lookup. Commit: `4267bea`.
- [x] **CFG-L18** `config/search.rs:175-182` vs `386-388` (low) — `build_search_url` always returns `Some`, making its `Option` and the `ok_or_else` branch dead. Fix: return `String` and drop the branch. Commit: `babc68c`.

## cli + completions

### DRY

- [x] **CLI-D01** `cli/output.rs:327-346,362-384` (medium) — `ask_yes_no` and `ask_yes_no_strict` are ~20-line near-identical prompt loops differing only in EOF handling. Fix: one inner loop with a `strict` parameter. Resolved by deleting the strict twin: `ask_yes_no` already rejects anything but y/n. Commit: `30bd31f`.
- [x] **CLI-D02** `cli/handlers/system.rs:14-18`, `cli/handlers/server.rs:25-31`, `cli/handlers/setup.rs:28-36` (medium) — "detect machine → check → print report" is copy-pasted in three handlers. Fix: one shared `print_machine_report` helper. Commit: `3566d6b`.
- [x] **CLI-D03** `cli/handlers/config.rs:36-41` (low) — the labeled-value line re-implements `output::field()` with a hardcoded width of 28. Fix: add a width-aware `field_w`. Commit: `31a0012`.
- [x] **CLI-D04** `cli/handlers/config.rs:91-106` (low) — `source_path()`/`load()` re-implement `main.rs::load_config_for_cmd` and re-read a config that `run()` already holds. Fix: one `config::source_path()` and thread the loaded config through. The copies in `cli/main.rs` and `completions/mod.rs` are gone too. Commit: `0e3f03e`.
- [x] **CLI-D05** `cli/handlers/config.rs:109-115` vs `cli/output.rs:398-406` (low) — two divergent secret maskings: `masked()` shows head 4 + `…`, `mask_secret()` shows head 4 + `...` + tail 4. Fix: one masking implementation. Commit: `56567cd`.
- [x] **CLI-D06** `cli/main.rs:22`, `cli/handlers/server.rs:23`, `cli/handlers/system.rs:14` (low) — three `init_colors()` calls although `output::scheme()` exists. Fix: use `scheme()` everywhere and drop the unused binding. Commit: `d2aae58`.

### Logic

- [x] **CLI-L01** `cli/handlers/server.rs:22` + `cli/args/server.rs:11-17` (high) — `--detailed` and `--watch` are parsed but the handler ignores the whole struct; both flags are silent no-ops. **Verified.** Fix: implement them or remove the fields.
- [x] **CLI-L02** `cli/handlers/config.rs:36-41` (high) — `xenon config list` prints `HALOGEN_API_KEY` in plaintext; `masked()` exists but is only applied in `get`/`set`. **Verified.** Fix: apply masking in `list()`.
- [x] **CLI-L03** `cli/main.rs:121-142` (medium) — the `needs_config` exemption list omits read-only commands (`log`, `stop`, `completions`, `config get/list/path`, `search status`), so a fresh machine gets a written config and generated API key just to read help or logs. Fix: extend the exemption list. Commit: `1885dab`.
- [x] **CLI-L04** `cli/args/mod.rs:196-199` vs `166-167` (medium) — `xenon completions nushell` works but `nu` does not; for `completions install` the reverse holds. `detect_shell` maps `nushell → nu`, acknowledging an alias the parser rejects. Fix: one name set with aliases on both variants. Commit: `b2b21ad`.
- [x] **CLI-L05** `completions/mod.rs:27,73-97,217-231` + `cli/args/mod.rs:177-186,218-230` (medium) — six parallel hand-written shell lists (`SHELLS`, install match, detect match, `ShellKind::as_str`, `CompletionsAction::shell`, subcommand variants) can drift. Fix: make `ShellKind` the single source of truth and generate the rest. Commit: `cf61547`.
- [x] **CLI-L06** `cli/main.rs:180-189` (medium) — the warning blames unknown keys on a path that never fails that way; the fallback is `Config::default()`, silently dropping env configuration. Fix: use `Config::from_environment()` and describe the actual error. Commit: `684bc74`.
- [x] **CLI-L07** `cli/output.rs:388,400` (low) — doc says "shorter than 8 characters" but the condition is `len() <= 8`. Fix: align code and doc. Commit: `56567cd`.
- [x] **CLI-L08** `cli/handlers/log.rs:59-67` (low) — `newest_log` considers directories too; a subdirectory with the newest mtime is selected and `read_to_string` fails with "Is a directory". Fix: filter to files before sorting. Commit: `d2aae58`.
- [x] **CLI-L09** `cli/handlers/setup.rs:139-144` (low) — the engine row wrapped the verdict text in a second "available — run `xenon upgrade --engine`" sentence, so the advice printed twice. Fix: print the verdict the registry gives. Commit: `b1e2f72`.

## registry

### DRY

- [x] **REG-D01** `registry/upstream.rs:612` and `882-888` (medium) — token extraction from JSON with the same error is duplicated in `fetch_registry_token` and `fetch_challenge_token`. Fix: one `extract_token(payload)` helper. Commit: `ec2e2b8`.
- [x] **REG-D02** `registry/upstream.rs:396-399,446-449,766-769` (medium) — the reqwest client builder with 30 s timeout and user agent is copied three times. Fix: one `http_client()` helper. Commit: `ec2e2b8`.
- [x] **REG-D03** `registry/upstream.rs:945-958,966-979,1013-1020,1051-1064,1129-1141` (high) — "extract token after marker" is implemented 4-5 times; two loops in `find_hf_repo` repeat the same character predicate verbatim. **Partly verified.** Fix: one `ident_prefix_len(s, allow_slash)`. Commit: `64bbbe8`.
- [x] **REG-D04** `registry/upstream.rs:402,687-748,771-854` (medium) — manifest → config digest → blob → labels/env is implemented twice, Accept header pasted verbatim, and `refresh` runs the whole flow twice. Fix: generalize `fetch_image_config` and call it once per image. Commit: `6959fc4`.
- [x] **REG-D05** `registry/upstream.rs:498-503` vs `193-198` (low) — newest-tag-with-suffix logic duplicated. Fix: one `newest_tag_with_suffix`. A third copy in `fetch_model` is gone too; the shared helper is `newest_tag`. Commit: `7193e48`.
- [x] **REG-D06** `registry/upstream.rs:389` (low) — `cache_is_fresh()` parses the cache and then `load_cache()` parses it again. Fix: one `fresh_cache() -> Option<UpstreamRegistry>`. Commit: `0dc0cf1`.
- [x] **REG-D07** `registry/container.rs:263-272` vs `455-461` (medium) — NPU env push block duplicated in two constructors. Fix: one `push_npu_env(...)`. Commit: `06636c7`.
- [x] **REG-D08** `registry/container.rs:283-290` vs `462-468` (medium) — NPU volume mount guard duplicated. Fix: one `push_npu_volume(...)`. Commit: `06636c7`.
- [x] **REG-D09** `registry/container.rs:198-219,369-380,430-441` (medium) — API key and `halogen_extra_env` splitting copied into three constructors. Fix: one `push_common_env`. Commit: `06636c7`.
- [x] **REG-D10** `registry/container.rs:309-315` vs `476-482` (low) — `ConfigInvalid { "HALOGEN_IMAGE not set" }` construction copied. Fix: one `image_or_error(config)`. Commit: `06636c7`.
- [x] **REG-D11** `registry/mod.rs:27-44` and `registry/npu.rs:441-457` (medium) — `home_dir().unwrap_or_else(|| PathBuf::from("/")).join(...)` repeated eight times. Fix: one `home_relative(rel)` helper. Commit: `0041aa5`.
- [x] **REG-D12** `registry/mod.rs:104-107`, `registry/npu.rs:237`, `system/check.rs:100`, `system/report.rs:19` (medium) — byte-to-GiB conversion and `1024³` re-implemented four times although `crate::weights::gibibytes` is public. Fix: one shared `gibibytes()`. Commits: `ce942fb`, `79938f5`.
- [x] **REG-D13** `registry/models.rs:200-213` vs `154-159` (medium) — `is_model_key` duplicates the alias list from `FromStr`; a new alias must be added twice. Fix: `ModelKey::from_str(s).is_ok()`. Commit: `c465361`.
- [x] **REG-D14** `registry/mod.rs:160-185` (medium) — `podman ps` is spawned on every iteration of a loop over up to five model keys. Fix: fetch names once and match against them. Commit: `9eaf218`.
- [x] **REG-D15** `registry/models.rs:248` (low) — `by_key` is an unused alias of `from_key`. Fix: delete it. Commit: `afb7720`.
- [x] **REG-D16** `registry/npu.rs:405` (high) — `sha256_file` is a byte-for-byte copy of `hash.rs::verify_file_sha256` (same 1 MiB buffer loop). Fix: call the shared hash helper. Commit: `f383589`.

### Logic

- [x] **REG-L01** `registry/container.rs:293-301` (high) — the kv8 × `COMPOSABLE_CONTEXT` conflict check reads the env vector, but the dedicated `halogen_composable_context` field is never pushed into that vector, so the check is unreachable on the main path and the setting never reaches the container. **Verified.** Fix: check the config field too and push it into the env.
- [x] **REG-L02** `registry/upstream.rs:402` (medium) — `tags.first()` is treated as newest although registry list order is not guaranteed; the code elsewhere uses `version_key` for ordering. Fix: pass the computed newest stable tag, or `None`. Commit: `b23d338`.
- [x] **REG-L03** `registry/upstream.rs:411` (medium) — a partial registry (some models failed) is cached with `fetched_at = now` and trusted for 24 h. Fix: do not update `fetched_at` when any model failed; merge successful entries with the previous cache.
- [x] **REG-L04** `registry/upstream.rs:43,267` (medium) — `EMBEDDED_SNAPSHOT` points at an empty committed snapshot (`"tags": [], "models": {}, fetched_at: 0`) so the offline fallback always returns an empty registry; parse failures are swallowed into an empty registry. Fix: commit a real snapshot and report parse errors. Commit: `b23d338`.
- [x] **REG-L05** `registry/container.rs:356` (medium) — when neither env override nor default image exists, an empty string is used as the image argument instead of an error. Fix: return `ConfigInvalid`, as sibling constructors do. Commit: `da12b38`.
- [x] **REG-L06** `registry/npu.rs:386` (medium) — priority inverted: hardcoded `/dev/accel/accel0` wins over `HALOGEN_NPU_DEVICE`. Fix: `NpuDevice::from_env().or_else(NpuDevice::detect)`.
- [x] **REG-L07** `registry/npu.rs:367` (medium) — `npu_ready` ignores the env override and disagrees with `npu_device_for_container`; it also has no callers. Fix: use the shared resolver or delete it.
- [x] **REG-L08** `registry/npu.rs:304-310` vs `257-265` (medium) — `files_to_fetch` selects by size only while `check_models` also checks sha256; a right-size wrong-hash file is reported "wrong" but is not fetched. Fix: feed check results into the fetch list or hash in `files_to_fetch`. Commit: `282ba34`.
- [x] **REG-L09** `registry/npu.rs:227` (medium) — directory size is computed with non-recursive `read_dir`; subdirectories contribute ~4 KiB instead of their content. Fix: recursive traversal. Commit: `4efd9d1`.
- [x] **REG-L10** `registry/npu.rs:138-146` (low) — manifest parsing pushes a duplicate id into `order` when a model id repeats, silently drops files with unknown ids, and converts non-numeric sizes to 0. Fix: push to `order` only on first insert; reject or warn on the rest. Commit: `43d7fdb`.
- [x] **REG-L11** `registry/container.rs:90` (low) — `BIND_HOST=localhost` and `::1` are rejected because `hostname -I` only lists IPv4 addresses. Fix: allow loopback names explicitly or resolve the name. The published port brackets an IPv6 address, which is the form podman takes. Commit: `1f95a57`.
- [x] **REG-L12** `registry/mod.rs:24-46` (low) — `MODELS_DIR` is honored only for Qwen; other models always mount `~/models/halogen/...`. Fix: apply the override to all keys or rename the key. The override now places the other models next to the folder it names, which keeps the default layout as it was. Commit: `f0a3308`.
- [x] **REG-L13** `registry/mod.rs:175` (low) — a podman error in `server_running` silently becomes "not running". Fix: distinguish the error from a negative result, at least by logging. A `podman ps` that exits with a failure is an error now, not an empty list. Commit: `29c9f18`.
- [x] **REG-L14** `registry/upstream.rs:308` (low) — `engine_update_available` docs say `None` when the cache is stale, but the code returns `Some("not checked yet — run xenon update")`; callers treat `Some` as a hint. Fix: correct the doc or the status representation. The representation went: `EngineUpdate` names the three answers, so a stale cache no longer prints "up to date". Commit: `b1e2f72`.
- [x] **REG-L15** `registry/upstream.rs:79` (low) — `UpstreamModel.context` is parsed from the upstream page and read by nothing, so the container environment and the model table always worked from the built-in default. Fix: read the catalog value and keep the default as a fallback. `ModelRegistry::from_key` now prefers the catalog context, so Inkling reads 1048576 and the Qwen models 262144. Commit: `44d2bc4`.

## weights

### DRY

- [x] **WGT-D01** `weights/progress.rs:12` (medium) — `const GIB: f64 = 1_073_741_824.0` re-implements `weights::gibibytes`, and does it incorrectly (see WGT-L01). Fix: delete the constant and call the shared helper.
- [x] **WGT-D02** `weights/downloader.rs:100-246` (high) — `download_with_hf_cli`, `download_with_uvx_hf`, and `download_with_podman_hf` are the same ~45-line spawn/drain/wait/error body three times. Fix: one `run_hf_child(cmd, progress, on_fail)`; each method only builds its command.
- [x] **WGT-D03** `weights/downloader.rs:372-410`, `models/table.rs:153-190`, `config/images.rs:277` (medium) — three human-size parsers; the first two have already diverged in unit tables (downloader knows GB/MB/KB/G/M/K, the table only KiB). **Verified.** Fix: one `parse_human_size` in a shared module. Commit: `ab1c405`.
- [x] **WGT-D04** `weights/hf_api.rs:99-117` vs `182-198` (medium) — the tree JSON walk is duplicated and the copies diverge: only the network path validates a 64-char hex sha256. Fix: one `parse_tree_json` with one validation policy. Commit: `b2e72b1`.
- [x] **WGT-D05** `weights/hf_api.rs:52`, `weights/downloader.rs:284,334,458` (medium) — repo id and tree URL literals duplicated while `weights/mod.rs:30-34` already exports constants, and `HfApi::resolve_url` exists. Fix: initialize `HfApi::new()` from the constants and use the resolver. Commit: `fdcf53e`.
- [x] **WGT-D06** `weights/integrity.rs:161` (high) — a second public `weights_fresh` with the same signature as `weights/checker.rs:259`; `mod.rs:16` re-exports only the checker version, so this one is dead and uses a different verification policy (full hashing vs size-only). **Verified.** Fix: delete it and fold `verify_all_weights` into the checker path. Commits: `7b54e43`, `d50b6b3`.
- [x] **WGT-D07** `weights/quant.rs:12-128` (high) — the whole `Quant`/`QuantFiles` API is an unused parallel of the string-based twins in `weights/mod.rs:154,223,253`; `models/commands.rs:291-300` adds a third hardcoded size table. Fix: delete the dead API and route size estimates through `quant_download_gib`. Commit: `0fee34f`.
- [x] **WGT-D08** `weights/mod.rs:147,170,227,263,243-244` (medium) — overlay/MTP filenames spelled as literals although the constants exist in `quant.rs` and are re-exported here. Fix: use the constants. Commit: `0ff66f1`.

### Logic

- [x] **WGT-L01** `weights/progress.rs:58` (high) — `f64::from(u32::try_from(current).unwrap_or(u32::MAX)) / GIB` clamps every byte count through u32, so a 48-62 GiB download displays "4.0 GiB" once it passes 4 GiB. Fix: `crate::weights::gibibytes(current)`.
- [x] **WGT-L02** `weights/progress.rs:44` (medium) — the pipe throttle skips on `percent < previous - 9`, false for any increasing percentage, so every update prints. Fix: skip while `percent < previous + 10`.
- [x] **WGT-L03** `weights/downloader.rs:117` (high) — stdout and stderr are piped, but stderr is read only after `wait()` and stdout only when a progress callback exists; a child filling the 64 KiB pipe buffer blocks forever. Fix: drain both pipes concurrently with `wait()`.
- [x] **WGT-L04** `weights/downloader.rs:124` (medium) — progress is parsed from stdout, but `hf download`/tqdm writes progress bars to stderr. Fix: drain and parse stderr.
- [x] **WGT-L05** `weights/downloader.rs:358` (medium) — `parse_hf_progress` indexes `parts[1]` of a `|`-split tqdm line, which is the bar segment; `cur/tot` is in another part. Fix: find the segment containing `/`.
- [x] **WGT-L06** `weights/downloader.rs:430-434` (medium) — a hash-mismatched existing file is kept and resumed with `curl -C -`; a corrupt prefix can never produce a valid file. Fix: delete the file before re-downloading.
- [x] **WGT-L07** `weights/mod.rs:141` (low) — `quant_floor_gib` has no arm for `VISION_FILE`, so the "below floor" check in `checker.rs:209-215` can never trigger for the vision sidecar. Fix: add a floor arm or mark floor-less files explicitly Commit: `1530885`.
- [x] **WGT-L08** `weights/checker.rs:133` (low) — the mode parameter is `_mode`; `CheckMode::Remote` without a remote table silently downgrades to a local-floor check. Fix: honor the mode or remove the parameter. The parameter and the `CheckMode` enum are gone: the listing's presence is the whole decision. Commit: `e19a8ac`.
- [x] **WGT-L09** `weights/checker.rs:259` (low) — the live `weights_fresh` twin; see WGT-D06. Fixed with WGT-D06: the twin in `integrity.rs` is gone, one owner left.

## models

### DRY

- [x] **MDL-D01** `models/commands.rs:258` vs `models/table.rs:386` (low) — `format_context` is byte-identical. **Verified.** Fix: keep one shared function Commit: `1d1582d`.
- [x] **MDL-D02** `models/commands.rs:236` vs `models/table.rs:446,486` (low) — `"huggingface.co/peonist-ai/halogen-{}"` duplicated three times. Fix: `ModelKey::source_repo()` names the repository once Commit: `4a2372f`.
- [x] **MDL-D03** `models/table.rs:411-454` (medium) — `main_model_displays` and `preview_model_displays` build the same `ModelDisplay` with identical fields, differing only in keys/group. Fix: one `display_for_keys(...)`. Commit: `46ec03c`.
- [x] **MDL-D04** `models/table.rs:153` (medium) — the size parser copy; see WGT-D03. Fixed with WGT-D03. Commit: `ab1c405`.

### Logic

- [x] **MDL-L01** `models/commands.rs:89` (low) — `_ => {}` swallows `DownloadResult::FailedUvx` and `NoTool` and still prints "is installed."; `NoTool` is also a dead variant. Fix: match every variant and fail on non-success Commit: `cbebc34`.
- [x] **MDL-L02** `models/table.rs:75` (low) — `collect_model_displays` runs before the `Remote` early return, so `model list remote` pays for and can fail on local state collection it never uses. Fix: move the `Remote` branch up Commit: `af7cd7c`.
- [x] **MDL-L03** `models/table.rs:533` (low) — every NPU sidecar is hardcoded to `key: ModelKey::Qwen, label: ModelLabel::Inkling`, so `--names` repeats `qwen` and mislabels non-Inkling sidecars. Fix: the row carries only the name it prints, and the name order follows it Commit: `0d0d1b0`.
- [x] **MDL-L04** `models/table.rs:601` (medium) — `podman image inspect` status is never checked; an empty digest equals the default-empty cached digest, so a stale `npu-manifest.txt` survives even when the image is gone. Fix: check status and treat an empty digest as a miss. Commit: `cce7307`.
- [x] **MDL-L05** `registry/models.rs:59` (medium) — the source repository was built from the model key, and the catalog names four of the five models differently, so the shown addresses pointed at repositories that do not exist; the catalog key of the main model (`qwen`) differs from the command-line key (`qwen3.8`), so its entry was never found. Fix: `upstream_key()` names the catalog key and the catalog entry supplies the repository Commit: `b25c8f9`.

## npu

### DRY

- [x] **NPU-D01** `npu/host.rs:79,280,332,336,362,464-465` (low) — `"amd_iommu=off"` repeated six times next to an existing constant. Fix: use one constant everywhere. `PARAM_IOMMU_OFF` in `system::check` now owns the switch; the same literal in `setup/preflight.rs` and `system/check.rs` goes through it too. Commit: `bfa16b6`.
- [x] **NPU-D02** `npu/host.rs:141-166` (low) — the "find first `card*` under `/sys/class/drm`" walk is duplicated for `pp_dpm_fclk` and `power_dpm_force_performance_level`. Fix: one `first_card_sysfs_file(name)`; note both currently pick the first card, which may not be the NPU. `card_dirs()` in `system::machine` owns the walk now, connectors left out, and the graphics report reads it too. Commit: `2cf4918`.
- [x] **NPU-D03** `npu/manifest.rs:97-134` vs `models/table.rs:583-642` (medium) — the podman-inspect + `podman run cat /opt/halogen/npu/models.txt` + cache-file flow is duplicated with divergent error handling and cache-dir derivation. Fix: keep one manifest loader. Commit: `7632c61`.
- [x] **NPU-D04** `npu/check_fetch.rs:24-33` vs `88-97`, plus `npu/mod.rs:81` and `npu/host.rs:55` (medium) — the "config ids → split → trim → filter" block is copied four times. Fix: one `configured_npu_ids(config)`. Commit: `9f1ea5a`.
- [x] **NPU-D05** `npu/mod.rs:87-97` vs `npu/check_fetch.rs:53-63` (low) — the per-model result line is duplicated with different widths (28 vs 26). Fix: one `print_model_check_results(results, colors, width)`. One owner now; the caller passes its indent, the name column is 26 wide. Commit: `b73bd28`.
- [x] **NPU-D06** `npu/autostart.rs:84-87` vs `17-22` (low, systemd) — the unit directory derivation is duplicated. Fix: one `unit_dir()`. Systemd is present on the target machine; the autostart path applies. Commit: `05d1d5f`.

### Logic

- [x] **NPU-L01** `npu/host.rs:36` (high) — `host_check` builds `Config::default()` instead of using the loaded config, so `npu_device_for_container` always returns `None` and the device is always reported missing. Fix: pass the real `&Config` from `execute_npu`.
- [x] **NPU-L02** `npu/host.rs:283` (medium) — `patch_grubby` extracts the kernel from the args line instead of the preceding `kernel=` entry, so `--update-kernel` receives an args string or `None`. Fix: capture the path from the `kernel=` line. Commit: `6111fe7`.
- [x] **NPU-L03** `npu/host.rs:373` (medium) — `patch_grub` strips the parameter but only writes if `GRUB_CMDLINE_LINUX_DEFAULT="` exists; otherwise it still returns `Ok(true)` and host install reports success with nothing changed. Fix: always write modified content and report `Ok(true)` only after a write.
- [x] **NPU-L04** `npu/manifest.rs:72` (medium) — the disk-cache branch requires `cached_digest` from the in-memory field, which is `None` in a fresh process; cache files are written every load but never read. Fix: read the digest from `cache_image_path` on disk. Commit: `7632c61`.
- [x] **NPU-L05** `npu/check_fetch.rs:179-201` (high) — on resume, a 200 response (Range ignored) is accepted and the full body is appended to the existing `.part`, producing a corrupt file of `resume_from + total` bytes. Fix: require 206 when resuming; on 200 truncate and rewrite.
- [x] **NPU-L06** `npu/check_fetch.rs:205-214` (medium) — on wrong size the corrupt `.part` is left on disk (only the checksum path deletes it), so the next run resumes from the corrupt base. Fix: delete `.part` on any size/status failure.
- [x] **NPU-L07** `npu/check_fetch.rs:110` (medium) — `files_to_fetch` selects by size only while `check_models` flags right-size/wrong-hash files as "wrong"; check reports N wrong, fetch finds no tasks and returns success. Fix: hash existing right-size files or reuse the check results. Commit: `282ba34` (same fix as REG-L08).
- [x] **NPU-L08** `npu/check_fetch.rs:200` (medium) — `response.bytes()` buffers the entire multi-GiB file in RAM and the 120 s client timeout covers the whole body read. Fix: stream with `response.chunk()` and use an idle timeout.
- [x] **NPU-L09** `npu/check_fetch.rs:139` (low) — `if !success` is unreachable because `check_npu_models(...)?` errors first; no retry ever happens. Fix: drop the flag or retry failed tasks. The failed files are collected and fetched once more; the check stays the verdict. Commit: `05b6f88`.
- [x] **NPU-L10** `npu/mod.rs:81` (low) — with no `HALOGEN_NPU_MODELS`, `ids` is `""`, `"".split(',')` yields `[""]`, so `!model_ids.is_empty()` is true and the fallible "On disk" block runs with an empty configuration. Fix: filter empty ids via the shared helper. Commit: `9f1ea5a`.
- [x] **NPU-L11** `npu/probe.rs:219` (low) — `make_probe_call` never checks HTTP status, so a 4xx/5xx body is returned as a successful answer with a timing. Fix: check `status().is_success()`. Commit: `6f1dee7`.
- [x] **NPU-L12** `npu/autostart.rs:122-134` (low, **systemd**) — `systemctl --user enable/start` statuses are never checked, so success is announced even if both commands fail. Fix: check status; honor the environment constraint by detecting a missing systemd first. A missing user systemd is detected before anything is promised. Commit: `05d1d5f`.
- [x] **NPU-L13** `npu/host.rs:170` (low) — the fabric clock verdict reads the marker of the level in use as a prefix, while `pp_dpm_fclk` trails it, so "held at" was unreachable; the walk also stopped at a connector entry, so the control read failed and the report claimed "no control under /sys/class/drm" on a machine that has it. Fixed with NPU-D02: the control is read off the first card that has it, and the marker is found wherever it sits. Commit: `2cf4918`.

- [x] **ENV-01** (logic, high) — `patch_systemd_boot` crashed on unreadable `/boot/loader/entries/` and `apply_kernel_params` skipped entry files while reporting success. Fixed: both now gracefully handle permission errors and patch entry files when readable. Commit: `4d6b6e5`.

## setup + integrations + system + dev

### DRY

- [x] **SET-D01** `setup/preflight.rs:137` (medium) — hand-rolled kernel release parsing duplicates `system/check.rs::kernel_version` and hardcodes the minimum. Fix: share the parser and `MINIMUM_KERNEL`. Commit: `f38b4c6`.
- [x] **SET-D02** `setup/preflight.rs:86` (medium, **groups**) — `/dev/kfd` + `/dev/dri/render*` probing duplicates `system/check.rs::access_requirement`. Fix: one `device_access()` deciding from file permissions; do not rely on group names. Commit: `096dcb6`.
- [x] **SET-D03** `setup/preflight.rs:181,270` and `system/check.rs:269` (medium) — kernel parameter strings (`ttm.pages_limit=31457280`, `amdgpu.gttsize=122880`, `iommu.passthrough=1`) repeated as literals. Fix: one constant per parameter used in messages and inserts. Commit: `e395287`.
- [x] **SET-D04** `setup/preflight.rs:274-279,302-307` (low) — timestamped-backup + write block duplicated between GRUB and systemd-boot branches. Fix: one `backup_and_write(path, content)` Commit: `2a20fb4`.
- [x] **SET-D05** `setup/weights.rs:20-29,86-95,31,43` (low) — `models_dir` extraction duplicated and `selected_checkpoint` computed twice in one function. Fix: one `models_dir(config)` helper and compute the checkpoint once Commit: `f467133`.
- [x] **SET-D06** `integrations/claude.rs:39-76` vs `integrations/opencode.rs:40-77` (high) — `settings_path`, `read_settings`, `write_settings`, and `backup_settings` are near-verbatim copies, differing only in path/env name and error text. Fix: one shared JSON-file module parameterized by tool name. Commit: `b9c8d2e`.
- [x] **SET-D07** `integrations/opencode.rs:156` (low) — fallback context limits duplicate the values in `known_models()`. Fix: name defaults as constants used in both places. DEFAULT_CONTEXT and DEFAULT_OUTPUT name them; the table and the fallback read from there. Commit: `7c20d5a`.
- [x] **SET-D08** `integrations/install.rs:184` (medium) — third hand-rolled PATH search next to `dev::have` and `dev/git_cliff::find_on_path`. Fix: one shared `which()`. Commit: `b09895b`.
- [x] **SET-D09** `integrations/hook.rs:69` (low) — `repo_root` pointer path rebuilt inline instead of using `install.rs::repo_pointer()`. Fix: expose and reuse it. Install.rs owns repo_pointer() and the hook reads it. Commit: `15f76f7`.
- [x] **SET-D10** `system/report.rs:167,208-212` (low) — the "N of M requirements unmet" heading built twice. Fix: one `unmet_heading(result, colors)`. One unmet_heading over MachineCheck::failures(); the green line needs an empty list, so xenon init and xenon status now agree. Commit: `c495fa2`.
- [x] **SET-D11** `system/report.rs:19` vs `system/check.rs:100` (low) — `gibibytes()` exists but `check.rs` inlines the division. Fix: make it `pub(crate)` and use it in both checks. Already gone with REG-D12: both sites read crate::registry::gibibytes, no inline division left. Commit: `79938f5`.
- [x] **SET-D12** `dev/ci.rs:38` (medium) — fifth ad-hoc "run git in repo_root" helper; `prepush.rs`, `changelog.rs`, and `hooks.rs` each inline their own. Fix: promote one `dev::git`/`dev::git_output`. Commit: `c499e3c`.
- [x] **SET-D13** `dev/git_cliff.rs:70` (low) — fourth PATH search reimplementation. Fix: reuse the shared helper. Already gone with SET-D08: git_cliff::find_on_path is deleted, the search goes through the which crate. Commit: `b09895b`.
- [x] **SET-D14** `dev/readme.rs:230-232` vs `199-200` (low) — `run(check=true)` builds the command table, then `readme_matches()` rebuilds the identical table. Fix: pass the precomputed table in. Readme_matches takes the table as an argument; one build per run. Commit: `49577df`.

### Logic

- [x] **SET-L01** `setup/preflight.rs:257` (medium) — if `GRUB_CMDLINE_LINUX_DEFAULT="` is absent, all inserts are silently skipped but the file is rewritten, GRUB rebuilt, and success reported. Fix: error or warn when the key is missing. Commit: `23e18f3`.
- [x] **SET-L02** `setup/interactive.rs:144` (medium) — declining the API key stores `Some("")`, which `prompt_api_key` treats as "already set" forever, and `claude.rs:110` then reports "Run xenon init first". Fix: keep `None` or re-prompt on an empty key.
- [x] **SET-L03** `setup/interactive.rs:151,110,200` (medium) — prompts use hardcoded defaults and ignore current config, so re-running setup and pressing Enter silently resets port, models dir, vision, and slots. Fix: seed defaults from config.
- [x] **SET-L04** `setup/interactive.rs:227` (low) — the `u32::try_from(slots)` error branch is unreachable because `slots` is already range-checked to 1..=64. Fix: collapse to one conversion before the range check. One u32 conversion ahead of the range check; the error branch is reachable now. Commit: `a32b979`.
- [x] **SET-L05** `setup/interactive.rs:80` (low) — option 2 claims "requires an API key" but nothing enforces it; 0.0.0.0 + declined key stores an empty key with only a warning. Fix: require the key or explicit confirmation. Commit: `ee29653`.
- [x] **SET-L06** `integrations/claude.rs:124` and `opencode.rs:236` (medium) — base URL hardcodes `127.0.0.1` and ignores `config.bind_host`, so a custom bind address yields settings pointing at a dead address. Fix: map `0.0.0.0`/unset to loopback, otherwise use the configured host.
- [x] **SET-L07** `integrations/claude.rs:143` (low) — `XENON_REPO_DIR` is inserted only when `repo_root` is `Some`, so a stale path from a previous install is never removed. Fix: remove the entry when `None`. The entry is removed when nothing is recorded, and the removal is reported. Commit: `b68c85a`.
- [x] **SET-L08** `integrations/opencode.rs:270` (medium) — `sync_opencode_config` always rewrites settings and rebuilds the provider skeleton even when nothing changed, discarding user edits; `Remove` also prints success when it found nothing. Fix: skip writes when unchanged, report "not present" accurately Commit: `5d01146`.
- [x] **SET-L09** `integrations/install.rs:203-212` (low) — both `claude` invocations discard their output, so a failed install still prints success. Fix: check exit status and warn on failure. Run_claude checks the status and stderr; proven with a claude that refuses. Commit: `9c6d569`.
- [x] **SET-L10** `integrations/install.rs:167` (low) — `status()` rebuilds settings paths inline and ignores `CLAUDE_SETTINGS`/`OPENCODE_CONFIG` overrides. Fix: call the `settings_path()` helpers. Status reads claude::settings_path() and a shared opencode_command_path(); OPENCODE_CONFIG names the configuration file, not the command file, so nothing to honor there. Commit: `3299123`.
- [x] **SET-L11** `integrations/hook.rs:92` (low) — returning `current_exe()` whenever it succeeds makes the `target/release`, `target/debug`, and PATH fallbacks unreachable. Fix: pick one policy and delete the dead branches. The hook runs the binary it is running in; the dead probes are gone. Commit: `89daef5`.
- [x] **SET-L12** `system/check.rs:253` vs `system/machine.rs:372` (medium, **groups**) — the check accepts `iommu=pt` but `machine::kernel()` only captures parameters starting with `iommu.passthrough`, so such a machine is always reported as missing; preflight accepts a third form (`iommu=passthrough`). Fix: one capture list shared by all three sites. Commit: `9b19092`.
- [x] **SET-L13** `dev/ci.rs:109-116` (medium) — `git add` and `git commit` results are discarded, so a failed commit is reported as made and `bump_version` announces success with nothing committed. Fix: check both statuses.
- [x] **SET-L14** `dev/release.rs:140` (medium) — a non-object `plugin.json` silently skips the version insert, the file is rewritten, and success is reported. Fix: error when the manifest is not an object Commit: `1c0178f`.
- [x] **SET-L15** `dev/release.rs:48` (low) — `Bump::parse` accepts any string with two dots as an exact version without numeric validation. Fix: validate three `u64` components. Three u64 parts, checked by is_exact_version; 1.2.x and a.b.c are refused now. Commit: `77d97b5`.
- [x] **SET-L16** `dev/changelog.rs:58` (low) — `matches_history` only checks tracked modifications; an untracked CHANGELOG.md passes the gate. Fix: also require the path to be tracked. Git ls-files --error-unmatch runs first; an untracked CHANGELOG.md is refused. Commit: `12af79a`.
- [x] **SET-L17** `system/check.rs:54` (low) — two doc comments sit on `MINIMUM_KERNEL`, and the first describes a minimum the constant does not carry. Fix: keep the accurate line. Commit: `97f3c12`.
- [x] **SET-L18** `integrations/opencode.rs:39` (medium) — the `OpenCode` limits carry their own context numbers (Inkling 524288, Flint 131072) while the server serves 1048576 and 262144, so the client budgets a window the model does not have. Fix: take the limits from the model registry. The three limits now equal the registry context. Commit: `df5988c`.

## server

### DRY

- [x] **SRV-D01** `server/npu_serve.rs:260`, `server/use_cmd.rs:364`, `server/mod.rs:187` (high) — three `server_answers` definitions; the local copies shadow the canonical `http::get_ok`-based one and have already diverged in error semantics. Fix: keep the `mod.rs` version, delete the others. Commit: `1bbcf4e`.
- [x] **SRV-D02** `server/npu_serve.rs:238` vs `server/run.rs:324` (medium) — `pull_image_if_missing` and its inline `podman image exists` probe duplicated, including the same error construction. **Verified.** Fix: one helper in `podman.rs` with a parameterized progress message. Commit: `d810932`.
- [x] **SRV-D03** `server/npu_serve.rs:274`, `server/run.rs:139-151`, `server/use_cmd.rs:260-268` (medium) — timestamped log-file creation copied three times with different ad-hoc prefixes. Fix: one `new_log_file(prefix)`. Commit: `96c0a7d`.
- [x] **SRV-D04** `server/npu_serve.rs:32,160`, `status.rs:219`, `run.rs:371`, `use_cmd.rs:193`, `mod.rs:210` (low) — `config.get::<u16>("PORT", "PORT", 8731)` and the api-key fallback repeated six times. Fix: `Config::server_port()` / `api_key_or_empty()` and a shared default constant. Config::server_port(), Config::api_key_or_empty() and Config::DEFAULT_PORT now answer every reader, eleven port reads and six key reads included; the integrations keep their get::<u16>("PORT", "PORT", 0) probe because 0 there means 'not configured', not a default. Commit: `4332ed1`.
- [x] **SRV-D05** `server/npu_serve.rs:162-185` vs `use_cmd.rs:319-361` (low) — spawn-then-poll answer loops duplicated with the same broken deadline arithmetic (SRV-L02, SRV-L07). Fix: one `wait_until_answers`. Server::wait_until_answers answers for both starts and reports why the wait ended (answered, starter stopped, time out), server::ready_timeout reads READY_TIMEOUT for both, and three tests cover the three outcomes. Commit: `64a1640`.
- [x] **SRV-D06** `server/use_cmd.rs:380`, `status.rs:287,344-352` (medium) — URL + client builder + Bearer header block duplicated three times although `http.rs:48-56` provides `get`. Fix: route through `http` helpers. Commit: `82f7b19`.
- [x] **SRV-D07** `server/use_cmd.rs:409` vs `status.rs:147-151` (low) — the `weights_fresh(...)` call block duplicated. Fix: one `weights::freshness_for(config, dir)`. Weights::freshness_for(config, dir) reads the vision flag and the selected checkpoint itself, and the status, model status, update and start-hint reports call it. Commit: `c760ef1`.
- [x] **SRV-D08** `server/run.rs:235` vs `130` (low) — `halogen_npu_models.clone().filter(|s| !s.is_empty())` computed twice with a divergence risk. Fix: compute once and pass it in. Run_model reads registry::npu::npu_models once and hands the same list to the container and the report, and the status asks npu_wanted. Commit: `bb3c661`.
- [x] **SRV-D09** `server/run.rs:228,347,348` (low) — `"halogen-flash"` literal used three times while `npu_serve.rs:24` has `MAIN_CONTAINER` and `ModelKey::Qwen.container_name()` is the source of truth. Fix: use the constant or registry helper. MAIN_CONTAINER in the registry derives the name from ModelKey::Qwen::container_name(), and the five literal copies plus the private constant in npu_serve.rs now read it. Commit: `931ea0e`.
- [x] **SRV-D10** `server/status.rs:71,158-183,186-211` (medium) — three ~25-line `StatusOutput` struct literals differing only in model, container status, and sidecars. Fix: an `idle(port)` base constructor and override the differing fields Commit: `1f7b25c`.
- [x] **SRV-D11** `server/mod.rs:95` vs `registry/npu.rs:393` (low) — `host_memory_gib` is byte-for-byte identical. **Verified.** Fix: delete the local copy and call the public registry helper. The server copy is deleted; the preflight calls the registry helper. Commit: `e389a88`.

### Logic

- [x] **SRV-L01** `server/npu_serve.rs:36,127-130` (high) — when a checkpointless server already runs, `ensure_port_free` prints "already running" and returns `Ok(())`, then `serve()` force-removes that same container and starts a replacement. Fix: return an outcome and stop in the already-running branch.
- [x] **SRV-L02** `server/npu_serve.rs:175` (high) — `deadline = now + 300s` compared via `deadline.elapsed() >= 300s` fires at 600 s while the error says 5 minutes. Fix: `Instant::now() >= deadline` (or `start.elapsed()`).
- [x] **SRV-L03** `server/npu_serve.rs:156` (medium) — search service is started immediately after spawning, before the container is up, and its failure is swallowed; `run.rs:479-490` waits up to 60 s first. Fix: share the wait-then-start helper Commit: `f0f41c8`.
- [x] **SRV-L04** `server/use_cmd.rs:230,143-145` (high) — `prepare_switch`'s "already running (no changes)" path returns only from `prepare_switch`; the caller still marks last-used, prints "Starting…", and spawns a start that force-restarts a healthy server (registry) or dies with "container already exists" (Qwen) while the parent reports success. Fix: return an outcome and stop in the already-running branch.
- [x] **SRV-L05** `server/use_cmd.rs:220-227` (high) — `Qwen`, `Qwen27B`, and `Qwen4_35B` share the `halogen-flash` container, but the "already running" check never compares `running_model_key()` with `target`: switching between them is misdetected as a no-op and the wrong model is recorded as last-used. Fix: compare the resolved running key and fall through to restart when it differs.
- [x] **SRV-L06** `server/use_cmd.rs:239` (medium) — "target container running but not answering yet" matches no branch, so a duplicate start is spawned; a loading registry server gets force-restarted. Fix: add an explicit branch that waits or stops before starting.
- [x] **SRV-L07** `server/use_cmd.rs:347` (medium) — `deadline = now + 300s` compared against `ready_timeout` makes the loop wait `300 + ready_timeout` seconds and report the wrong number; the env var cannot shorten the wait below 300 s. Fix: compare `started.elapsed()` with `ready_timeout`.
- [x] **SRV-L08** `server/use_cmd.rs:104` (medium) — zero prefix matches produce "`foo` is ambiguous:  — name the model in full" with an empty list. Fix: an explicit `0 =>` arm with an "unknown model" error Commit: `5404e9a`.
- [x] **SRV-L09** `server/run.rs:352` (medium) — the pre-start status probe builds its report from `Config::default()`, querying port 8731 with no API key; a custom port/key yields wrong status or an unrelated health-check error. Fix: thread the real `config` through.
- [x] **SRV-L10** `server/run.rs:184-188` (medium) — `check_start_preflight` is reached only for `ModelKey::Qwen` because registry models return earlier, so the memory checks for Inkling/Flint/Qwen27B/Qwen4_35B are dead in production. Fix: call preflight before the dispatch Commit: `7417ea7`.
- [x] **SRV-L11** `server/use_cmd.rs:299`, `server/npu_serve.rs:128-130` (low) — `podman rm -f` failures are swallowed with `let _ = ...status()`, surfacing later as a confusing pull/run error. Fix: check status and return `PodmanError`. Commit: `cbd946f`.
- [x] **SRV-L12** `server/run.rs:31` (low) — `RunOptions::explicit_model` is written and defaulted but never read anywhere. Fix: remove the field or implement its promised behavior. The field is removed from RunOptions, its default, and the detached start that set it. Commit: `d4d747f`.
- [x] **SRV-L13** `server/run.rs:497` (low) — the signal-handler `Mutex<Option<u32>>` is never cleared after `child.wait()`, so a late signal can hit a reused PID; the forwarded `kill` result is swallowed. Fix: clear the guard and report kill failures. SignalGuard clears the pid as soon as the child is waited on, forward_signal reports a refused or failed kill, and two tests cover the guard and a real forwarded signal. Commit: `9d4e32a`.
- [x] **SRV-L14** `server/status.rs:436` (low) — `is_running()` treats the empty string (container disappeared between probe and status query) as running, showing an empty green cell and failing with a network error. Fix: treat empty as not running, or use a typed status. Is_running() reads an empty status as not running, server_status returns the stopped report when the container is gone before its status is read, and a test covers the three statuses. Commit: `1ac9369`.
- [x] **SRV-L15** `server/status.rs:597` (low) — 61-119 minutes prints "checked 1 hours ago". Fix: singularize 1 hour and 1 day. Checked_ago owns the wording; 60-119 minutes read 1 hour, 1440-2879 read 1 day. Commit: `377b4c3`.
- [x] **SRV-L16** `server/mod.rs:219` (medium) — `served_sidecars` documents that errors degrade to an empty list, but the second HTTP call propagates its error, failing the whole `xenon status`. Fix: map the fetch failure to an empty list.
- [x] **SRV-L17** `server/mod.rs:222` (low) — when `/health` fails, `main_model` becomes `None`, so every served id differs from it and the main model is reported as an NPU sidecar. Fix: return an empty sidecar list when health is unreadable.
- [x] **SRV-L18** `server/status.rs:57,138,160` (low) — `npu_wanted_but_no_device` is computed and stored on `StatusOutput` and never read, so the flag looks like a shown warning and is none. Fix: drop the dead field; the machine report already names a missing accelerator. Commit: `423540c`.

---

## Fix log

| ID | Commit | Date |
|---|---|---|
| CFG-L01, CFG-L02 | `8740b50` | 2026-12-10 |
| WGT-L01, WGT-D01 | `c85c766` | 2026-12-10 |
| WGT-L02 | `600e51a` | 2026-12-10 |
| NPU-L05 | `1b57c36` | 2026-12-10 |
| NPU-L01 | `7c843c9` | 2026-12-10 |
| CLI-L02 | `f1f3cdd` | 2026-12-10 |
| SRV-L02 | `244107e` | 2026-12-10 |
| SRV-L07 | `00f69d0` | 2026-12-10 |
| REG-L06 | `248d9c7` | 2026-12-10 |
| REG-L07 | `702dabd` | 2026-12-10 |
| CFG-L06 | `6798ca9` | 2026-12-10 |
| REG-L01 | `7efefd9` | 2026-12-10 |
| NPU-L06 | `eb327b8` | 2026-12-10 |
| WGT-L03, WGT-D02 | `df0941a` | 2026-12-10 |
| WGT-L04, WGT-L05 | `967e33f` | 2026-12-10 |
| SRV-L01 | `7359e23` | 2026-12-10 |
| SRV-L04, SRV-L05, SRV-L06 | `3f7346b` | 2026-12-10 |
| SET-L13 | `3c00bb4` | 2026-12-10 |
| SRV-L09 | `1e61a64` | 2026-12-10 |
| WGT-L06 | `9ab0815` | 2026-12-10 |
| NPU-L08 | `77d8772` | 2026-12-10 |
| SRV-L16, SRV-L17 | `505281b` | 2026-12-10 |
| SET-L02 | `567d898` | 2026-12-10 |
| SET-L03 | `8343ec7` | 2026-12-10 |
| CLI-L01 | `2a0d046` | 2026-12-10 |
| REG-L03 | `4b42f29` | 2026-12-10 |
| NPU-L03 | `6485dd3` | 2026-12-10 |
| SET-L06 | `451259e` | 2026-12-10 |
| CFG-D01 | `a5a5be3` | 2026-12-10 |
| ENV-01 | `4d6b6e5` | 2026-12-10 |
| WGT-D07 | `0fee34f` | 2026-12-10 |
| REG-D03 | `64bbbe8` | 2026-12-10 |
| REG-D01 | `ec2e2b8` | 2026-12-10 |
| REG-D02 | `ec2e2b8` | 2026-12-10 |
| REG-D04 | `6959fc4` | 2026-12-10 |
| REG-D06 | `0dc0cf1` | 2026-12-10 |
| REG-D15 | `afb7720` | 2026-12-10 |
| REG-D13 | `c465361` | 2026-12-10 |
| REG-D11 | `0041aa5` | 2026-12-10 |
| REG-D14 | `9eaf218` | 2026-12-10 |
| REG-D12 | `ce942fb` | 2026-12-10 |
| CFG-D04 | `1d2743a` | 2026-12-10 |
| REG-D16 | `f383589` | 2026-12-10 |
| REG-D07 | `c355819` | 2026-12-10 |
| REG-D08 | `c355819` | 2026-12-10 |
| REG-D09 | `c355819` | 2026-12-10 |
| REG-D10 | `c355819` | 2026-12-10 |
| CFG-L08 | `685b0b7` | 2026-12-10 |
| CFG-L09 | `babc68c` | 2026-12-10 |
| CFG-L10 | `babc68c` | 2026-12-10 |
| CFG-L11 | `babc68c` | 2026-12-10 |
| CFG-L13 | `6a36a57` | 2026-12-10 |
| CFG-L14 | `6a36a57` | 2026-12-10 |
| CFG-L15 | `6a36a57` | 2026-12-10 |
| CFG-L12 | `babc68c` | 2026-12-10 |
| CFG-L18 | `babc68c` | 2026-12-10 |
| CFG-D05 | `4267bea` | 2026-12-10 |
| CFG-L07 | `4267bea` | 2026-12-10 |
| CFG-L16 | `4267bea` | 2026-12-10 |
| CFG-L17 | `4267bea` | 2026-12-10 |
| SET-L05 | `ee29653` | 2026-12-10 |
| SRV-L11 | `cbd946f` | 2026-12-10 |
| CFG-D01 | `a5a5be3` | 2026-12-10 |
| SET-L06 | `451259e` | 2026-12-10 |
| NPU-L03 | `6485dd3` | 2026-12-10 |
| CLI-D05 | `56567cd` | 2026-12-10 |
| CLI-L07 | `56567cd` | 2026-12-10 |
| CLI-D03 | `31a0012` | 2026-12-10 |
| CLI-D06 | `d2aae58` | 2026-12-10 |
| CLI-L08 | `d2aae58` | 2026-12-10 |
| REG-D07, REG-D08, REG-D09, REG-D10 | `06636c7` | 2026-12-12 |
| REG-D12 | `79938f5` | 2026-12-12 |
| SRV-D01 | `1bbcf4e` | 2026-12-12 |
| WGT-D06, WGT-L09 | `7b54e43`, `d50b6b3` | 2026-12-12 |
| SET-D06 | `b9c8d2e` | 2026-12-12 |
| CFG-D06, CFG-L03, CFG-L04 | `10d0f45`, `6cc875f` | 2026-12-12 |
| CLI-D01 | `30bd31f` | 2026-12-12 |
| SRV-D03 | `96c0a7d` | 2026-12-12 |
| SRV-D06 | `82f7b19` | 2026-12-12 |
| SRV-D02 | `d810932` | 2026-12-12 |
| WGT-D04 | `b2e72b1` | 2026-12-12 |
| WGT-D05 | `fdcf53e` | 2026-12-12 |
| WGT-D03, MDL-D04 | `ab1c405` | 2026-12-12 |
| SET-D01 | `f38b4c6` | 2026-12-12 |
| SET-D03 | `e395287` | 2026-12-12 |
| SET-D08 | `b09895b` | 2026-12-12 |
| SET-D12 | `c499e3c` | 2026-12-12 |
| REG-L05 | `da12b38` | 2026-12-12 |
| REG-L09 | `4efd9d1` | 2026-12-12 |
| REG-L02, REG-L04 | `b23d338` | 2026-12-12 |
| REG-L08 | `282ba34` | 2026-12-12 |
| NPU-L07 | `282ba34` | 2026-12-12 |
| NPU-D04, NPU-L10 | `9f1ea5a` | 2026-12-12 |
| NPU-L11 | `6f1dee7` | 2026-12-12 |
| MDL-L04 | `cce7307` | 2026-12-12 |
| WGT-D08 | `0ff66f1` | 2026-12-12 |
| CLI-D02 | `3566d6b` | 2026-12-12 |
| CLI-L06 | `684bc74` | 2026-12-12 |
| CFG-D11, CFG-L05 | `112f3cd` | 2026-12-12 |
| SET-L01 | `23e18f3` | 2026-12-12 |
| CLI-L03 | `1885dab` | 2026-12-12 |
| CLI-L04 | `b2b21ad` | 2026-12-12 |
| CLI-L05 | `cf61547` | 2026-12-12 |
| SET-D02 | `096dcb6` | 2026-12-12 |
| MDL-D03 | `46ec03c` | 2026-12-12 |
| NPU-D03, NPU-L04 | `7632c61` | 2026-12-12 |
| NPU-L02 | `6111fe7` | 2026-12-12 |
| SET-L12 | `9b19092` | 2026-12-12 |
| SRV-L08 | `5404e9a` | 2026-12-12 |
| SRV-L10 | `7417ea7` | 2026-12-12 |
| SET-L14 | `1c0178f` | 2026-12-12 |
| SET-L08 | `5d01146` | 2026-12-12 |
| SRV-L03 | `f0f41c8` | 2026-12-12 |
| SRV-D10 | `1f7b25c` | 2026-12-12 |
| CFG-D02, CFG-D03 | `f04f2d7` | 2026-12-12 |
| CFG-D09 | `118bafc` | 2026-12-12 |
| SET-D04 | `2a20fb4` | 2026-12-12 |
| SET-D05 | `f467133` | 2026-12-12 |
| MDL-L02 | `af7cd7c` | 2026-12-12 |
| MDL-L01 | `cbebc34` | 2026-12-12 |
| WGT-L07 | `1530885` | 2026-12-12 |
| MDL-D01 | `1d1582d` | 2026-12-12 |
| MDL-D02 | `4a2372f` | 2026-12-12 |
| MDL-L05 | `b25c8f9` | 2026-12-12 |
| MDL-L03 | `0d0d1b0` | 2026-12-12 |
| CFG-D07 | `9676aa7` | 2026-12-12 |
| CFG-D08 | `bb1e843` | 2026-12-12 |
| CFG-D10 | `0a5c1c6` | 2026-12-12 |
| CLI-D04 | `0e3f03e` | 2026-12-12 |
| REG-D05 | `7193e48` | 2026-12-12 |
| REG-L10 | `43d7fdb` | 2026-12-12 |
| REG-L11 | `1f95a57` | 2026-12-12 |
| REG-L12 | `f0a3308` | 2026-12-12 |
| REG-L13 | `29c9f18` | 2026-12-12 |
| REG-L14, CLI-L09 | `b1e2f72` | 2026-12-12 |
| NPU-D06, NPU-L12 | `05d1d5f` | 2026-12-12 |
| WGT-L08 | `e19a8ac` | 2026-12-12 |
| NPU-D05 | `b73bd28` | 2026-12-12 |
| NPU-D01 | `bfa16b6` | 2026-12-12 |
| NPU-D02, NPU-L13 | `2cf4918` | 2026-12-12 |
| NPU-L09 | `05b6f88` | 2026-12-12 |
| SET-D07 | `7c20d5a` | 2026-12-12 |
| SET-D09 | `15f76f7` | 2026-12-12 |
| SET-D10 | `c495fa2` | 2026-12-12 |
| SET-D11 | `79938f5` | 2026-12-12 |
| SET-D13 | `b09895b` | 2026-12-12 |
| SET-D14 | `49577df` | 2026-12-12 |
| SET-L04 | `a32b979` | 2026-12-12 |
| SET-L07 | `b68c85a` | 2026-12-12 |
| SET-L09 | `9c6d569` | 2026-12-12 |
| SET-L10 | `3299123` | 2026-12-12 |
| SET-L11 | `89daef5` | 2026-12-12 |
| SET-L15 | `77d97b5` | 2026-12-12 |
| SET-L16 | `12af79a` | 2026-12-12 |
| SRV-L15 | `377b4c3` | 2026-12-12 |
| SRV-D11 | `e389a88` | 2026-12-12 |
| SRV-D09 | `931ea0e` | 2026-12-12 |
| SRV-D04 | `4332ed1` | 2026-12-12 |
| SRV-D05 | `64a1640` | 2026-12-12 |
| SRV-D07 | `c760ef1` | 2026-12-12 |
| SRV-D08 | `bb3c661` | 2026-12-12 |
| SRV-L12 | `d4d747f` | 2026-12-12 |
| SRV-L13 | `9d4e32a` | 2026-12-12 |
| SRV-L14 | `1ac9369` | 2026-12-12 |
| SET-L17 | `97f3c12` | 2026-12-12 |
| SRV-L18 | `423540c` | 2026-12-12 |
| REG-L15 | `44d2bc4` | 2026-12-12 |
| SET-L18 | `df5988c` | 2026-12-12 |
