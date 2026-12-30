// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The update report: the table that states what the upstream has — the CLI,
//! the engine, the installed models, and the local upstream research. Every
//! cell of a row carries a value: CURRENT the version or the date the
//! component carries, LATEST the version or the date the upstream states for
//! it, and STATUS the comparison of those two. The CLI row reads CURRENT as
//! the installed CLI's version and LATEST as the repository's; a model row
//! reads CURRENT as the date its own files carry and LATEST as the date the
//! upstream publishes.

use std::{
    cmp::Ordering,
    fs::read_to_string,
    io::{Write, stdout},
    process::Command
};

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

use super::npu_rows::npu_model_rows;
use crate::{
    cli::{
        output::{
            UpdateRow, hint, hint_stderr, info, print_json_result, scheme, update_document, warn
        },
        spinner::Spinner
    },
    config::{Config, images::version_compare},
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
            refresh
        }
    },
    repo::repo_root,
    time::{now_secs, short_date},
    weights::{folder_date, update_date_for}
};

/// The next-step hint the report closes with.
const NEXT_STEP: &str = "Next: apply what is new. Run `xenon upgrade`, or name one scope: `xenon upgrade --engine --yes`";

/// The line under the table the two date columns of a model row need.
///
/// A model row reads CURRENT as the day its own files landed on this machine
/// and LATEST as the day the upstream last published them, so a CURRENT after
/// LATEST is normal: the files are newer than the last publish. The line names
/// both readings and states that outcome, so the table does not read as a
/// contradiction. It prints only when the table holds a model row.
const DATE_LEGEND: &str = "Model rows: CURRENT is the day the model's files landed on this machine, LATEST the day the upstream last published them. A CURRENT after LATEST is still up to date.";

/// The answer of a component that carries an update to apply.
const OUTDATED: &str = "update available";
/// The answer of a component that carries nothing newer than its latest.
const UP_TO_DATE: &str = "up to date";
/// The answer of a component whose current value is newer than its latest.
const AHEAD: &str = "ahead of the latest";
/// The answer of a CLI whose version matches the repository's, but whose
/// binary trails the repository sources and the last release build.
const BEHIND_REPO: &str = "older than the repository";
/// The answer of a CLI the machine holds no binary for.
const NOT_INSTALLED: &str = "not installed";
/// The answer of a component the machine holds no value for.
const NOT_SET: &str = "not set";
/// The answer of a model the files on disk are not complete.
const PARTIAL: &str = "partial";
/// The answer of a model the upstream publishes no date for.
const NOT_PUBLISHED: &str = "not published";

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

/// The name the table shows for a component: a model row names the model in
/// human words, and every other row names its component as the report built
/// it. The row itself keeps the machine name for the `json` document.
#[must_use]
fn display_component(component: &str) -> String {
    component
        .parse::<crate::registry::models::ModelKey>()
        .map_or_else(|_| component.to_string(), |key| key.display_label())
}

/// Check the CLI itself, the engine, the installed models, and the NPU
/// sidecars for updates.
///
/// The upstream registry cache is refreshed; the report reads it and states
/// what is new. Every model that sits on disk is listed with the update date
/// the upstream publishes for it, and every NPU model the configuration names
/// with the revision the manifest states for it. Every row carries the two
/// values the report compares and the comparison of those two in STATUS; no
/// cell carries a placeholder. Every installed component carries its own row:
/// the text table and the `json` document both list them all. Models that are
/// not installed are not listed: the command reports the machine, not the
/// catalog. Nothing on the machine is replaced. When the table holds a model
/// row, one dim line under it names what CURRENT and LATEST read for that row
/// and states that a CURRENT after LATEST is still up to date, so the two
/// dates do not read as a contradiction. The knowledge base keeps
/// itself current here: the local upstream research and the official
/// documentation pages refresh when they grew stale, and the cards of the
/// added models are digested again, so the notes the table shows are
/// current. A spinner names the step that runs and the time it has taken
/// while the checks run, and it suspends for each permanent line so no frame
/// overwrites it. Every step ends with its own permanent line naming the
/// step and its result, on the stream the report prints to — stdout, or
/// stderr under `json` so the document keeps stdout alone — and the lines
/// stay in the terminal scrollback to copy.
///
/// When the upstream cannot be reached, the failure warns and the report
/// answers from the stored cache or the snapshot built into the binary; the
/// line the report closes with carries the date of the facts it read. With
/// `json`, one document prints instead of the report: every component row,
/// the `updates_available` boolean, the `checked` date, and the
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
    let spin = Spinner::unbounded("Refreshing the registry...");
    let report = |message: &str| {
        spin.say(message, |line| {
            if json {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        });
    };
    let registry = match refresh().await {
        Ok(registry) => {
            report("Refreshed the upstream registry.");
            registry
        }
        Err(error) => {
            warn(&format!(
                "The upstream did not answer: {error}. The report answers from the facts this machine holds."
            ));
            report("The upstream registry did not refresh.");
            match fallback_registry(load_cache(), embedded()) {
                Some(registry) => registry,
                None => return Err(error)
            }
        }
    };
    let now = now_secs();
    spin.stage("Refreshing the knowledge base...");
    refresh_knowledge(config, now, &report).await;
    spin.stage("Updating the upstream research...");
    refresh_upstream_research(config, now, &spin, &report).await;
    let mut action_hints: Vec<String> = Vec::new();
    spin.stage("Checking Halogen Flash...");
    let versions = engine_versions(config);
    let cli = cli_row(&mut action_hints);
    let engine = engine_row(&versions, &mut action_hints);
    report(&format!("Checked Halogen Flash: {}.", engine.0.status));
    let models = model_rows(config, installed, &spin, &report, &mut action_hints).await?;
    let npu = npu_model_rows(config, &spin, &report, &npu_ids, &mut action_hints).await;
    if json {
        drop(spin);
        let mut documents: Vec<UpdateRow> = vec![cli.0, engine.0];
        documents.extend(models.into_iter().map(|(row, _)| row));
        documents.extend(npu.into_iter().map(|(row, _)| row));
        print_json_result(Ok(update_document(
            &documents,
            &action_hints,
            registry.fetched_at
        )))?;
        hint_stderr(NEXT_STEP);
        return Ok(());
    }
    spin.stage("Building the update report...");
    let colors = scheme();
    {
        let mut out = stdout().lock();
        let _ = writeln!(out, "{}", colors.colorize("light_blue", "Update report"));
        let mut table = Table::new();
        table
            .load_style(presets::UTF8_FULL_CONDENSED)
            .set_content_arrangement(ContentArrangement::Dynamic)
            .set_header(header());
        let dated = !models.is_empty() || !npu.is_empty();
        let mut rows: Vec<(UpdateRow, Color)> = vec![cli, engine];
        rows.extend(models);
        rows.extend(npu);
        for (row, color) in &rows {
            table.add_row(vec![
                Cell::new(display_component(&row.component)).fg(Color::White),
                Cell::new(&row.current).fg(Color::DarkGrey),
                Cell::new(&row.latest).fg(Color::DarkGrey),
                Cell::new(&row.status).fg(*color),
            ]);
        }
        let _ = writeln!(out, "{table}");
        if dated {
            let _ = writeln!(out, "{}", colors.colorize("dim", DATE_LEGEND));
        }
    }
    drop(spin);
    for text in &action_hints {
        warn(text);
    }
    if let Some(date) = short_date(registry.fetched_at) {
        info(&format!("Registry facts read on {date}."));
    }
    hint(NEXT_STEP);
    Ok(())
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
/// answers. A machine with no repository answers nothing for the latest
/// column, and the row reads the answer of the comparison instead.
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
/// that fails — answers nothing for the current column, and the row reads the
/// answer of the comparison instead.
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

/// The status of the CLI row: the comparison of the two version columns,
/// and the repository-behind fact when the versions match and the binary
/// trails the repository.
///
/// The two columns never contradict the status: equal versions never read
/// `update available`, and a repository version ahead of the installed one
/// reads `update available` whatever the binary's modification time says.
///
/// # Arguments
///
/// * `current` — the installed CLI's version.
/// * `latest` — the repository's version.
/// * `stale` — what the repository measures the binary behind, when it does.
fn cli_status(current: &str, latest: &str, stale: Option<&str>) -> (&'static str, Color, bool) {
    match version_compare(current, latest) {
        Ordering::Less => (OUTDATED, Color::Yellow, false),
        Ordering::Greater => (AHEAD, Color::Green, true),
        Ordering::Equal => stale.map_or((UP_TO_DATE, Color::Green, true), |_| {
            (BEHIND_REPO, Color::Yellow, false)
        })
    }
}

/// The CLI row: the installed CLI's version, the repository's version, and
/// the comparison of the two.
///
/// The current column carries the installed CLI's own version — the binary at
/// the install path, not the binary the report runs from — and the latest
/// column carries the repository's own version. STATUS reads the comparison
/// of those two through [`cli_status`]; when the versions match, the
/// repository still measures the installed binary against its sources and
/// the last release build, and a binary that is behind reads `older than
/// the repository` — the fact the resolve line carries — instead of an
/// `update available` the two equal columns do not show. The resolve command
/// travels under the subject `The CLI is`, and the warning line under the
/// table reads on its own rather than as a bare fragment. A machine with no
/// installed binary states `not installed` in all three cells.
///
/// # Arguments
///
/// * `action_hints` — collects the resolve command when the binary is stale.
fn cli_row(action_hints: &mut Vec<String>) -> (UpdateRow, Color) {
    let (Some(current), Some(latest)) = (installed_version(), repo_version()) else {
        return (
            UpdateRow {
                component:  String::from("CLI"),
                current:    String::from(NOT_INSTALLED),
                latest:     String::from(NOT_INSTALLED),
                status:     String::from(NOT_INSTALLED),
                up_to_date: false
            },
            Color::Yellow
        );
    };
    let stale = staleness();
    if let Some(reason) = &stale {
        action_hints.push(format!("The CLI is {reason}"));
    }
    let (status, color, up_to_date) = cli_status(&current, &latest, stale.as_deref());
    (
        UpdateRow {
            component: String::from("CLI"),
            current,
            latest,
            status: String::from(status),
            up_to_date
        },
        color
    )
}

/// The Halogen Flash row: the configured image and the newest version the
/// upstream publishes.
///
/// Both columns hold a version and STATUS reads the comparison of the two: a
/// newer release reads `update available` and carries the command that applies
/// it as a line under the table like every other finding that needs one; the
/// configured image reading newer reads `ahead of the latest`. A machine
/// whose settings name no image, or whose cache holds no newest version,
/// states `not set` in every cell it cannot read a value for.
///
/// # Arguments
///
/// * `versions` — the two versions the comparison reads.
/// * `action_hints` — collects the engine command when an update is available.
fn engine_row(versions: &EngineVersions, action_hints: &mut Vec<String>) -> (UpdateRow, Color) {
    let (Some(current), Some(latest)) = (&versions.current, &versions.latest) else {
        return (
            UpdateRow {
                component:  String::from("Halogen Flash"),
                current:    String::from(NOT_SET),
                latest:     String::from(NOT_SET),
                status:     String::from(NOT_SET),
                up_to_date: true
            },
            Color::DarkGrey
        );
    };
    let (status, color, up_to_date) = match versions.verdict_for(current, latest) {
        EngineUpdate::Current => (String::from(UP_TO_DATE), Color::Green, true),
        EngineUpdate::Available(text) => {
            action_hints.push(text);
            (String::from(OUTDATED), Color::Yellow, false)
        }
        EngineUpdate::Ahead(_) => (String::from(AHEAD), Color::Green, true),
        EngineUpdate::NotChecked => (String::from(NOT_SET), Color::DarkGrey, true)
    };
    (
        UpdateRow {
            component: String::from("Halogen Flash"),
            current: current.clone(),
            latest: latest.clone(),
            status,
            up_to_date
        },
        color
    )
}

/// Check every installed model against the upstream, all checks running at
/// once, name the model whose check runs on the guard, and end each check
/// with its own line naming the model and its result.
///
/// CURRENT carries the date the model's own folder states — the newest
/// modification time among its files, the day the model was last fetched or
/// updated — and LATEST the update date the upstream publishes for the
/// model. STATUS reads the two on the table's comparison vocabulary:
/// `update available` when the upstream publishes a date newer than the
/// folder holds, `partial` when the install is incomplete, `up to date` when
/// the two agree, and `not published` when the upstream stayed silent and
/// holds no date to compare against.
///
/// The rows come back in the order the models were given.
///
/// # Arguments
///
/// * `config` — the configuration the checkpoints come from.
/// * `installed` — the models on disk, in table order.
/// * `spin` — the guard the model whose check runs is named on.
/// * `step` — the hook each finished check names its line on.
/// * `action_hints` — collects the finish command of every partial model and
///   the update command of every model behind the upstream date.
///
/// # Errors
///
/// Returns an error when a check cannot run.
async fn model_rows(
    config: &Config,
    installed: Vec<crate::registry::models::ModelKey>,
    spin: &Spinner,
    step: Step<'_>,
    action_hints: &mut Vec<String>
) -> AppResult<Vec<(UpdateRow, Color)>> {
    let mut pending: Vec<crate::registry::models::ModelKey> = installed;
    if let Some(first) = pending.first() {
        spin.stage(&format!(
            "Checking the model files for {}...",
            first.display_label()
        ));
    }
    let mut set = tokio::task::JoinSet::new();
    let mut rows: Vec<(usize, crate::registry::models::ModelKey, UpdateRow, Color)> = Vec::new();
    for (index, key) in pending.iter().copied().enumerate() {
        let partial = model_state(key, config) == crate::registry::ModelState::Partial;
        if partial {
            action_hints.push(format!(
                "{} is partial. Run `xenon model install {key}` to finish.",
                key.display_label()
            ));
        }
        let config = config.clone();
        set.spawn_blocking(move || {
            let date = update_date_for(key);
            let local = folder_date(model_dir(key, &config).as_path());
            (index, key, local, date, partial)
        });
    }
    while let Some(joined) = set.join_next().await {
        let (index, key, local, date, partial) = joined.map_err(|error| AppError::Generic {
            message: format!("the model check was interrupted: {error}")
        })?;
        let (status, color, up_to_date) = if partial {
            (PARTIAL, Color::Yellow, false)
        } else {
            match (&local, &date) {
                (_, None) => (NOT_PUBLISHED, Color::DarkGrey, true),
                (Some(local), Some(latest)) if local < latest => {
                    action_hints.push(model_update_line(key));
                    (OUTDATED, Color::Yellow, false)
                }
                _ => (UP_TO_DATE, Color::Green, true)
            }
        };
        pending.retain(|pending_key| *pending_key != key);
        if let Some(next) = pending.first() {
            spin.stage(&format!(
                "Checking the model files for {}...",
                next.display_label()
            ));
        }
        step(&format!(
            "Checked the model files for {}: {status}.",
            key.display_label()
        ));
        let current = local.unwrap_or_else(|| String::from(NOT_PUBLISHED));
        let latest = date.unwrap_or_else(|| String::from(NOT_PUBLISHED));
        rows.push((
            index,
            key,
            UpdateRow {
                component: key.to_string(),
                current,
                latest,
                status: String::from(status),
                up_to_date
            },
            color
        ));
    }
    rows.sort_by_key(|(index, ..)| *index);
    Ok(rows
        .into_iter()
        .map(|(_, _, row, color)| (row, color))
        .collect())
}

/// The line under the table a model behind the upstream date needs: the model
/// by its name, the relation the STATUS cell states, and the command that
/// brings its files up to date.
fn model_update_line(key: crate::registry::models::ModelKey) -> String {
    format!(
        "{} is older than the date the upstream publishes. Run `xenon upgrade --models` to update it.",
        key.display_label()
    )
}

/// Refresh the local upstream research when its facts grew stale.
///
/// The update table reads the research notes from the local copy, so the
/// copy refreshes before the row is built. A failed refresh is a warning:
/// the table still answers with the notes the last run stored. The guard
/// names the element the research parses as it moves, and the report hook
/// names the line the step ends with.
async fn refresh_upstream_research(config: &Config, now: u64, spin: &Spinner, report: Step<'_>) {
    let stage = |message: &str| spin.stage(message);
    match refresh_if_stale(config, now, Some(&stage)).await {
        Ok(Some(_)) => report("Refreshed the upstream research."),
        Ok(None) => report("The upstream research is current."),
        Err(error) => {
            warn(&format!(
                "The upstream research did not update: {error}. The stored notes stay."
            ));
            report("The upstream research did not refresh.");
        }
    }
}

/// Keep the local knowledge base current: the official pages, then the
/// cards of the added models.
///
/// The pages fetch only when the base grew stale, and a fresh base costs one
/// read of the manifest. A failure is a warning and the table prints: the
/// pages and the digests the last run stored stay. The step hook names the
/// line the step ends with.
async fn refresh_knowledge(config: &Config, now: u64, step: Step<'_>) {
    let pages_ok = if knowledge::is_fresh(now) {
        true
    } else {
        match knowledge::refresh(now).await {
            Ok(_) => true,
            Err(error) => {
                warn(&format!(
                    "The knowledge pages did not update: {error}. The stored pages stay."
                ));
                false
            }
        }
    };
    let cards_ok = match community::collect(config) {
        Ok(_) => true,
        Err(error) => {
            warn(&format!(
                "The community cards did not digest: {error}. The stored digests stay."
            ));
            false
        }
    };
    let line = if pages_ok && cards_ok {
        "Refreshed the knowledge base."
    } else {
        "The knowledge base did not refresh."
    };
    step(line);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two engine versions of one case under test.
    fn versions(current: &str, latest: &str) -> EngineVersions {
        EngineVersions {
            current: Some(current.to_string()),
            latest:  Some(latest.to_string())
        }
    }

    #[test]
    fn a_newer_image_carries_the_command_that_applies_it() {
        let versions = versions("0.23.0", "0.24.0");
        let mut hints = Vec::new();
        let (row, color) = engine_row(&versions, &mut hints);
        assert_eq!(row.status, OUTDATED);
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
        let versions = versions("0.24.0", "0.24.0");
        let mut hints = Vec::new();
        let (row, _) = engine_row(&versions, &mut hints);
        assert_eq!(row.status, UP_TO_DATE);
        assert!(hints.is_empty(), "no finding, no line: {hints:?}");
    }

    #[test]
    fn an_image_newer_than_the_upstream_reads_ahead() {
        let versions = versions("0.25.0", "0.24.0");
        let mut hints = Vec::new();
        let (row, color) = engine_row(&versions, &mut hints);
        assert_eq!(row.status, AHEAD);
        assert_eq!(color, Color::Green);
        assert!(hints.is_empty(), "no finding, no line: {hints:?}");
    }

    #[test]
    fn an_engine_with_no_version_carries_a_value_in_every_cell() {
        let versions = EngineVersions::default();
        let mut hints = Vec::new();
        let (row, _) = engine_row(&versions, &mut hints);
        assert_ne!(row.current, "", "the current cell carries a value");
        assert_ne!(row.latest, "", "the latest cell carries a value");
        assert_eq!(row.status, NOT_SET);
    }

    #[test]
    fn a_cli_matching_the_repository_but_behind_it_states_the_fact() {
        let (status, color, up_to_date) =
            cli_status("0.10.1", "0.10.1", Some("older than the repository"));
        assert_eq!(status, BEHIND_REPO);
        assert_eq!(color, Color::Yellow);
        assert!(!up_to_date);
    }

    #[test]
    fn a_cli_matching_the_repository_reads_up_to_date_when_the_binary_is_current() {
        let (status, color, up_to_date) = cli_status("0.10.1", "0.10.1", None);
        assert_eq!(status, UP_TO_DATE);
        assert_eq!(color, Color::Green);
        assert!(up_to_date);
    }

    #[test]
    fn a_cli_behind_the_repository_version_reads_update_available() {
        let (status, color, up_to_date) = cli_status("0.10.1", "0.11.0", None);
        assert_eq!(status, OUTDATED);
        assert_eq!(color, Color::Yellow);
        assert!(!up_to_date);
    }

    #[test]
    fn a_cli_ahead_of_the_repository_version_reads_ahead() {
        let (status, color, up_to_date) = cli_status("0.11.0", "0.10.1", None);
        assert_eq!(status, AHEAD);
        assert_eq!(color, Color::Green);
        assert!(up_to_date);
    }

    #[test]
    fn the_model_update_line_names_the_model_and_the_command() {
        let line = model_update_line(crate::registry::models::ModelKey::Qwen27B);
        assert_eq!(
            line,
            "Qwen3.8-27B is older than the date the upstream publishes. Run `xenon upgrade --models` to update it."
        );
    }

    #[test]
    fn the_table_names_a_model_row_by_its_label_and_the_rest_as_built() {
        assert_eq!(display_component("qwen3.8"), "Qwen3.8-Flash-Next");
        assert_eq!(display_component("inkling"), "Inkling-2-Mini");
        assert_eq!(display_component("CLI"), "CLI");
        assert_eq!(display_component("Halogen Flash"), "Halogen Flash");
        assert_eq!(display_component("decider-0.8b"), "decider-0.8b");
    }

    #[test]
    fn the_date_legend_names_both_readings_and_the_order_that_is_still_current() {
        assert_eq!(
            DATE_LEGEND,
            "Model rows: CURRENT is the day the model's files landed on this machine, LATEST the day the upstream last published them. A CURRENT after LATEST is still up to date."
        );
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
