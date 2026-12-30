// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The update report: the table that states what the upstream has — the CLI,
//! the engine, the installed models, and the local upstream research. The
//! CLI row reads CURRENT as the installed CLI's version and LATEST as the
//! repository's.

use std::{
    fs::read_to_string,
    io::{Write, stdout},
    process::Command,
    thread
};

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

use super::npu_rows::npu_model_rows;
use crate::{
    cli::{
        output::{
            UpdateRow, ago_text, hint, hint_stderr, ok, print_json_result, scheme,
            update_document, warn
        },
        spinner::Spinner
    },
    config::Config,
    error::{AppError, AppResult},
    install::{installed_path, staleness},
    knowledge::{
        self, community,
        upstream::{Step, refresh_if_stale}
    },
    npu::configured_npu_ids,
    registry::{
        model_dir, model_state,
        upstream::{
            EngineUpdate, EngineVersions, UpstreamRegistry, embedded, engine_versions, load_cache,
            needs_refresh_at, refresh
        }
    },
    repo::repo_root,
    time::now_secs,
    weights::{freshness_for, update_date_for}
};

/// The dash a version cell carries when nothing answers it.
const UNKNOWN: &str = "—";

/// The next-step hint the report closes with.
const NEXT_STEP: &str = "Next: apply what is new. Run `xenon upgrade`, or name one scope: `xenon upgrade --engine --yes`";

/// The four header cells of the update table.
fn header() -> Vec<Cell> {
    ["COMPONENT", "CURRENT", "LATEST", "STATUS"]
        .iter()
        .map(|name| {
            Cell::new(name)
                .fg(Color::Cyan)
                .add_attribute(comfy_table::Attribute::Bold)
        })
        .collect()
}

/// Check the CLI itself, the engine, the installed models, and the NPU
/// sidecars for updates.
///
/// The upstream registry cache is refreshed; the report reads it and states
/// what is new. Every model that sits on disk is listed with its verdict —
/// current, or changed upstream — and the update date the upstream
/// publishes for it. The NPU models the configuration names are listed
/// with their disk state; they carry no upstream date of their own, so
/// their LATEST column stays a dash. Every installed component carries its
/// own row: the text table and the `json` document both list them all.
/// Models that are not installed are not listed: the command reports the
/// machine, not the catalog. Nothing on the machine is replaced. The knowledge
/// base keeps itself current here: the local upstream research and the official
/// documentation pages refresh when they grew stale, and the cards of the
/// added models are digested again, so the notes the table shows are
/// current.
///
/// When the upstream cannot be reached, the failure warns and the report
/// answers from the stored cache or the snapshot built into the binary; the
/// closing line states the verdict of the answer the report used and how old
/// it is, once. With `json`, one document prints instead of the report:
/// every component row, the `updates_available` boolean, and the
/// `action_hints` resolve lines. The command exits 0 when the report prints,
/// updates or not — the boolean is the signal.
///
/// # Errors
///
/// Returns an error when the registry cannot be reached and neither the
/// cache nor the snapshot answers in its place.
pub async fn update(config: &Config, json: bool) -> AppResult<()> {
    let installed: Vec<crate::registry::models::ModelKey> = crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| model_state(*key, config).on_disk())
        .collect();
    let npu_ids = configured_npu_ids(config);
    let spin = Spinner::start("Refreshing the registry...");
    let (registry, refreshed) = match refresh().await {
        Ok(registry) => (registry, true),
        Err(error) => {
            warn(&format!(
                "The upstream did not answer: {error}. The report answers from the facts this machine holds."
            ));
            match fallback_registry(load_cache(), embedded()) {
                Some(registry) => (registry, false),
                None => return Err(error)
            }
        }
    };
    let now = now_secs();
    refresh_knowledge(config, now, &spin).await;
    spin.stage("Updating the upstream research...");
    let step = |message: &str| spin.stage(message);
    refresh_upstream_research(config, now, Some(&step)).await;
    let mut action_hints: Vec<String> = Vec::new();
    let cli = cli_row(&mut action_hints);
    let engine = engine_row(engine_versions(config), &mut action_hints);
    let models = model_rows(config, installed, &spin, &mut action_hints).await?;
    let npu = npu_model_rows(config, &spin, &npu_ids, &mut action_hints).await;
    drop(spin);
    if json {
        let mut documents: Vec<UpdateRow> = vec![cli.0, engine.0];
        documents.extend(models.into_iter().map(|(row, _)| row));
        documents.extend(npu.into_iter().map(|(row, _)| row));
        print_json_result(Ok(update_document(&documents, &action_hints)))?;
        hint_stderr(NEXT_STEP);
        return Ok(());
    }
    let colors = scheme();
    {
        let mut out = stdout().lock();
        let _ = writeln!(out, "{}", colors.colorize("light_blue", "Update report"));
        let mut table = Table::new();
        table
            .load_style(presets::UTF8_FULL_CONDENSED)
            .set_content_arrangement(ContentArrangement::Dynamic)
            .set_header(header());
        let mut rows: Vec<(UpdateRow, Color)> = vec![cli, engine];
        rows.extend(models);
        rows.extend(npu);
        for (row, color) in &rows {
            table.add_row(vec![
                Cell::new(&row.component).fg(Color::White),
                Cell::new(&row.current).fg(Color::DarkGrey),
                Cell::new(&row.latest).fg(Color::DarkGrey),
                Cell::new(&row.status).fg(*color),
            ]);
        }
        let _ = writeln!(out, "{table}");
    }
    for text in &action_hints {
        warn(text);
    }
    let (fresh, line) = registry_freshness(
        refreshed,
        load_cache().map(|cache| cache.fetched_at),
        registry.fetched_at,
        now_secs()
    );
    if fresh {
        ok(&line);
    } else {
        warn(&line);
    }
    hint(NEXT_STEP);
    Ok(())
}

/// One line for the report's registry: the verdict of the answer the report
/// used, and how old it is, stated once.
///
/// The verdict reads fresh only when the refresh call answered and its answer
/// sits inside the fresh window. The line never infers the source of the
/// report from the cache: a refresh that answered keeps its verdict even when
/// the store step failed to save, and the store step reports its own
/// failure. A timestamp of zero reads as never checked — the machine holds no
/// record of when a check answered.
///
/// # Arguments
///
/// * `refreshed` — whether the refresh call returned an answer.
/// * `stored` — the timestamp of the stored answer, `None` when no cache is
///   stored on this machine.
/// * `used` — the `fetched_at` of the registry the report answers from.
/// * `now` — the clock the age is measured against.
///
/// # Returns
///
/// The line, and whether it reads as good news: `true` for the `ok` marker,
/// `false` for the `warn` marker.
#[must_use]
fn registry_freshness(
    refreshed: bool,
    stored: Option<u64>,
    used: u64,
    now: u64
) -> (bool, String) {
    if refreshed && !needs_refresh_at(Some(used), now) {
        return (
            true,
            format!(
                "Registry fresh, checked {}.",
                ago_text(now.saturating_sub(used) / 60)
            )
        );
    }
    let checked = stored.filter(|at| *at > 0).map_or_else(
        || String::from("never checked"),
        |at| format!("checked {}", ago_text(now.saturating_sub(at) / 60))
    );
    let answer = if stored.is_some() {
        "The upstream did not answer fully; the stored catalog filled the gaps."
    } else {
        "The upstream did not answer; the snapshot built into this binary answered instead."
    };
    (
        false,
        format!("{answer} The registry was {checked}. Run `xenon update` again later.")
    )
}

/// The registry the report falls back to when the refresh failed: the
/// stored cache when there is one, the snapshot built into the binary
/// next, and nothing when neither answers.
#[must_use]
fn fallback_registry(
    cached: Option<UpstreamRegistry>,
    snapshot: AppResult<UpstreamRegistry>
) -> Option<UpstreamRegistry> {
    cached.or_else(|| snapshot.ok())
}

/// The version the repository's `Cargo.toml` carries, when a repository
/// answers. A machine with no repository has no source for a published
/// latest, and the cell stays a dash.
fn repo_version() -> Option<String> {
    let manifest = read_to_string(repo_root().join("Cargo.toml")).ok()?;
    let parsed: toml::Value = toml::from_str(&manifest).ok()?;
    parsed
        .get("package")?
        .get("version")?
        .as_str()
        .map(String::from)
}

/// The version the installed CLI prints for `--version`, when the binary
/// answers. The binary at `installed_path()` prints `xenon <version>`; the
/// second word is the version. A machine with no installed CLI — or a binary
/// that fails — has no version to state, and the cell stays a dash.
fn installed_version() -> Option<String> {
    let output = Command::new(installed_path())
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .nth(1)
        .map(String::from)
}

/// The CLI row: the installed CLI's version, the repository's version, and
/// the staleness verdict.
///
/// `staleness()` measures the installed binary against the local repository
/// and the last release build, never against a published version. The
/// current column carries the installed CLI's own version — the binary at
/// the install path, not the binary the report runs from — and the latest
/// column carries the repository's own version when a repository answers.
/// A staleness reason names the command that resolves it; the
/// report pushes it under the subject `The CLI is`, so the warning line
/// under the table reads on its own rather than as a bare fragment.
///
/// # Arguments
///
/// * `action_hints` — collects the resolve command when the binary is stale.
fn cli_row(action_hints: &mut Vec<String>) -> (UpdateRow, Color) {
    let (status, color, up_to_date) = staleness().map_or_else(
        || (String::from("up to date"), Color::Green, true),
        |reason| {
            action_hints.push(format!("The CLI is {reason}"));
            let short = if reason.starts_with("not installed") {
                "not installed"
            } else {
                "older than the repository"
            };
            (short.to_string(), Color::Yellow, false)
        }
    );
    (
        UpdateRow {
            component: String::from("CLI"),
            current: installed_version().unwrap_or_else(|| UNKNOWN.to_string()),
            latest: repo_version().unwrap_or_else(|| UNKNOWN.to_string()),
            status,
            up_to_date
        },
        color
    )
}

/// The Halogen Flash row: the configured image and the newest version the
/// upstream publishes.
///
/// A verdict that names a newer image carries the command that applies it,
/// and the row hands it to the report as a line under the table like every
/// other finding that needs a command. The other verdicts ask for nothing:
/// the configured image is current, ahead, or not checked.
///
/// # Arguments
///
/// * `versions` — the two versions the verdict reads.
/// * `action_hints` — collects the engine command when an update is available.
fn engine_row(versions: EngineVersions, action_hints: &mut Vec<String>) -> (UpdateRow, Color) {
    let (status, color, up_to_date) = match versions.verdict() {
        EngineUpdate::Current => ("up to date".to_string(), Color::Green, true),
        EngineUpdate::Available(text) => {
            action_hints.push(text);
            ("update available".to_string(), Color::Yellow, false)
        }
        EngineUpdate::Ahead(text) => (text, Color::Green, true),
        EngineUpdate::NotChecked => ("not checked".to_string(), Color::DarkGrey, true)
    };
    (
        UpdateRow {
            component: String::from("Halogen Flash"),
            current: versions.current.unwrap_or_else(|| UNKNOWN.to_string()),
            latest: versions.latest.unwrap_or_else(|| UNKNOWN.to_string()),
            status,
            up_to_date
        },
        color
    )
}

/// Check every installed model against the catalog, all checks running at
/// once, and name the model on the line as each check lands. The line
/// always names a model the checks still run for, so it never pretends a
/// parallel check finished in order. The state is read here, after the
/// registry refresh, so the rows never argue with the freshness the same
/// table prints. Every row carries the upstream update date of its model
/// as well, fetched in the same task as the freshness check and at the
/// same time, so a catalog that stays silent costs one timeout per model
/// instead of two; a date that does not arrive stays a dash.
///
/// The rows come back in the order the models were given.
///
/// # Arguments
///
/// * `config` — the configuration the checkpoints come from.
/// * `installed` — the models on disk, in table order.
/// * `spin` — the guard the check names its stage on.
/// * `action_hints` — collects the finish command of every partial model and
///   the update command of every model the upstream changed.
///
/// # Errors
///
/// Returns an error when a check cannot run.
async fn model_rows(
    config: &Config,
    installed: Vec<crate::registry::models::ModelKey>,
    spin: &Spinner,
    action_hints: &mut Vec<String>
) -> AppResult<Vec<(UpdateRow, Color)>> {
    let mut pending: Vec<crate::registry::models::ModelKey> = installed;
    if let Some(first) = pending.first() {
        spin.stage(&format!("Checking the model files for {first}..."));
    }
    let mut set = tokio::task::JoinSet::new();
    let mut rows: Vec<(usize, crate::registry::models::ModelKey, UpdateRow, Color)> = Vec::new();
    for (index, key) in pending.iter().copied().enumerate() {
        let partial = model_state(key, config) == crate::registry::ModelState::Partial;
        if partial {
            action_hints.push(format!(
                "`{key}` is partial. Run `xenon model install {key}` to finish."
            ));
        }
        let config = config.clone();
        set.spawn_blocking(move || {
            let (freshness, date) = thread::scope(|scope| {
                let date = scope.spawn(move || update_date_for(key));
                let freshness = if partial {
                    Ok(None)
                } else {
                    freshness_for(&config, key, model_dir(key, &config).as_path())
                };
                let date = date.join().map_err(|error| AppError::Generic {
                    message: format!("the model date check was interrupted: {error:?}")
                });
                (freshness, date)
            });
            (index, key, freshness, date, partial)
        });
    }
    while let Some(joined) = set.join_next().await {
        let (index, key, freshness, date, partial) =
            joined.map_err(|error| AppError::Generic {
                message: format!("the model check was interrupted: {error}")
            })?;
        let freshness = freshness?;
        let date = date?;
        let (status, color, up_to_date) = if partial {
            (String::from("partial"), Color::Yellow, false)
        } else {
            match freshness.as_deref() {
                Some("changed") => {
                    action_hints.push(changed_model_line(key));
                    ("changed upstream".to_string(), Color::Yellow, false)
                }
                Some("current") => ("up to date".to_string(), Color::Green, true),
                _ => ("not checked".to_string(), Color::DarkGrey, true)
            }
        };
        rows.push((
            index,
            key,
            UpdateRow {
                component: key.to_string(),
                current: String::from("installed"),
                latest: date.unwrap_or_else(|| UNKNOWN.to_string()),
                status,
                up_to_date
            },
            color
        ));
        pending.retain(|pending_key| *pending_key != key);
        if let Some(next) = pending.first() {
            spin.stage(&format!("Checking the model files for {next}..."));
        }
    }
    rows.sort_by_key(|(index, ..)| *index);
    Ok(rows
        .into_iter()
        .map(|(_, _, row, color)| (row, color))
        .collect())
}

/// The line under the table a model the upstream changed needs: the model by
/// its name and the command that brings its files up to date.
fn changed_model_line(key: crate::registry::models::ModelKey) -> String {
    format!("`{key}` changed upstream. Run `xenon upgrade --models` to update it.")
}

/// Refresh the local upstream research when its facts grew stale.
///
/// The update table reads the research notes from the local copy, so the
/// copy refreshes before the row is built. A failed refresh is a warning:
/// the table still answers with the notes the last run stored. The step
/// hook, when the caller brings one, names the element being parsed.
async fn refresh_upstream_research(config: &Config, now: u64, step: Option<Step<'_>>) {
    if let Err(error) = refresh_if_stale(config, now, step).await {
        warn(&format!(
            "The upstream research did not update: {error}. The stored notes stay."
        ));
    }
}

/// Keep the local knowledge base current: the official pages, then the
/// cards of the added models.
///
/// The pages fetch only when the base grew stale, and a fresh base costs one
/// read of the manifest. A failure is a warning and the table prints: the
/// pages and the digests the last run stored stay.
async fn refresh_knowledge(config: &Config, now: u64, spin: &Spinner) {
    spin.stage("Refreshing the knowledge base...");
    if !knowledge::is_fresh(now)
        && let Err(error) = knowledge::refresh(now).await
    {
        warn(&format!(
            "The knowledge pages did not update: {error}. The stored pages stay."
        ));
    }
    if let Err(error) = community::collect(config) {
        warn(&format!(
            "The community cards did not digest: {error}. The stored digests stay."
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The clock the freshness tests measure the age against.
    const NOW: u64 = 1_000_000;

    /// The two engine versions of one case under test.
    fn versions(current: &str, latest: &str) -> EngineVersions {
        EngineVersions {
            current: Some(current.to_string()),
            latest:  Some(latest.to_string())
        }
    }

    #[test]
    fn a_newer_image_carries_the_command_that_applies_it() {
        let mut hints = Vec::new();
        let (row, color) = engine_row(versions("0.23.0", "0.24.0"), &mut hints);
        assert_eq!(row.status, "update available");
        assert_eq!(color, Color::Yellow);
        assert_eq!(hints.len(), 1, "one finding, one line: {hints:?}");
        assert!(
            hints[0].contains("`xenon upgrade --engine`"),
            "the line names the command: {}",
            hints[0]
        );
    }

    #[test]
    fn an_engine_with_nothing_to_apply_carries_no_line() {
        let mut hints = Vec::new();
        let (row, _) = engine_row(versions("0.24.0", "0.24.0"), &mut hints);
        assert_eq!(row.status, "up to date");
        assert!(hints.is_empty(), "no finding, no line: {hints:?}");
    }

    #[test]
    fn the_changed_model_line_names_the_model_and_the_command() {
        let line = changed_model_line(crate::registry::models::ModelKey::Qwen27B);
        assert_eq!(
            line,
            "`qwen27b` changed upstream. Run `xenon upgrade --models` to update it."
        );
    }

    #[test]
    fn the_fresh_line_carries_the_verdict_and_the_age() {
        let checked = NOW - 3 * 60 * 60;
        let (fresh, line) = registry_freshness(true, Some(checked), checked, NOW);
        assert!(fresh);
        assert_eq!(line, "Registry fresh, checked 3 hours ago.");
    }

    #[test]
    fn a_fresh_answer_checked_just_now_reads_fresh() {
        let (fresh, line) = registry_freshness(true, Some(NOW), NOW, NOW);
        assert!(fresh);
        assert_eq!(line, "Registry fresh, checked just now.");
    }

    /// The refresh answered and the store step failed: the report still
    /// answers from the live fetch, and the line never claims the
    /// snapshot answered instead.
    #[test]
    fn a_live_answer_reads_fresh_even_when_no_cache_stored() {
        let (fresh, line) = registry_freshness(true, None, NOW, NOW);
        assert!(fresh);
        assert_eq!(line, "Registry fresh, checked just now.");
        assert!(!line.contains("snapshot"), "{line}");
        assert!(!line.contains("did not answer"), "{line}");
    }

    /// The refresh call failed, so the report answers from a fallback
    /// fact — however fresh it looks, the line never reads as good news.
    #[test]
    fn a_failed_refresh_never_claims_fresh_even_over_a_fresh_answer() {
        let (fresh, line) = registry_freshness(false, None, NOW, NOW);
        assert!(!fresh);
        assert!(line.contains("built into this binary"), "{line}");
    }

    #[test]
    fn the_stored_answer_warning_never_claims_fresh() {
        let stale = NOW - (24 * 60 * 60 + 1);
        let (fresh, line) = registry_freshness(false, Some(stale), stale, NOW);
        assert!(!fresh);
        assert!(line.contains("stored catalog"), "{line}");
        assert!(line.contains("checked 1 day ago"), "{line}");
        assert!(line.contains("xenon update"), "{line}");
        assert!(!line.contains("fresh"), "{line}");
    }

    #[test]
    fn the_snapshot_answer_warning_never_claims_fresh() {
        let (fresh, line) = registry_freshness(false, None, 0, NOW);
        assert!(!fresh);
        assert!(line.contains("built into this binary"), "{line}");
        assert!(line.contains("never checked"), "{line}");
        assert!(line.contains("xenon update"), "{line}");
        assert!(!line.contains("fresh"), "{line}");
    }

    #[test]
    fn an_epoch_timestamp_reads_never_checked() {
        let (fresh, line) = registry_freshness(true, Some(0), 0, NOW);
        assert!(!fresh);
        assert!(line.contains("never checked"), "{line}");
        assert!(!line.contains("days ago"), "{line}");
    }

    #[test]
    fn the_fallback_prefers_the_stored_cache() {
        let cached = UpstreamRegistry {
            fetched_at: 7,
            ..embedded().expect("the snapshot parses")
        };
        let snapshot = embedded().expect("the snapshot parses");
        assert_eq!(
            fallback_registry(Some(cached), Ok(snapshot)).map(|registry| registry.fetched_at),
            Some(7)
        );
    }

    #[test]
    fn the_fallback_takes_the_snapshot_when_no_cache_stored() {
        let snapshot = embedded().expect("the snapshot parses");
        let fetched_at = snapshot.fetched_at;
        assert_eq!(
            fallback_registry(None, Ok(snapshot)).map(|registry| registry.fetched_at),
            Some(fetched_at)
        );
    }

    #[test]
    fn a_machine_with_neither_answer_has_no_fallback() {
        let error = AppError::NetworkError {
            message: String::from("the upstream is unreachable")
        };
        assert!(fallback_registry(None, Err(error)).is_none());
    }
}
