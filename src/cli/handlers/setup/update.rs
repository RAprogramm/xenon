// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The update report: the table that states what the upstream has — the CLI,
//! the engine, the installed models, and the local upstream research. Every
//! cell of a row carries a value: CURRENT the version or the date the
//! component carries, LATEST the version or the date the upstream states for
//! it, and STATUS the comparison of those two. The CLI row reads CURRENT as
//! the installed CLI's version and LATEST as the repository's; a model row
//! reads CURRENT as the date of the revision the machine holds and LATEST as
//! the date the upstream publishes, so CURRENT is never after LATEST.

use std::{
    cmp::Ordering,
    fs::read_to_string,
    io::{Write, stdout},
    process::Command,
    sync::Arc
};

use comfy_table::{Cell, Color, ContentArrangement, Table, presets};

use super::{
    added_rows::{added_model_rows, added_models},
    npu_rows::npu_model_rows
};
use crate::{
    cli::{
        output::{
            UpdateRow, hint, hint_stderr, info, print_json_result, scheme, update_document, warn
        },
        spinner::{Spinner, checking_stage}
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
            EngineUpdate, EngineVersions, UpstreamRegistry, embedded, engine_versions_from,
            load_cache, refresh
        }
    },
    repo::repo_root,
    time::{now_secs, short_date},
    weights::{
        LocalRevision, RemoteInfo, freshness_for, loom_package_dir, remote_info_for,
        revision_date_for
    }
};

/// The next-step hint the report closes with.
const NEXT_STEP: &str = "Next: apply what is new. Run `xenon upgrade`, or name one scope: `xenon upgrade --engine --yes`";

/// The line under the table the two date columns of a model row need.
///
/// A model row reads CURRENT as the date of the revision the machine holds
/// and LATEST as the date the upstream last published, so CURRENT is never
/// after LATEST: the revision the machine holds is never newer than the
/// newest revision the upstream publishes. STATUS reads the files, not the
/// dates: an update is available only when the files the machine should hold
/// differ from the folder — the files the upstream lists for a model, the
/// files the image manifest pins for an NPU model — so a revision the
/// upstream publishes past the pin reads no update for an NPU row. The line
/// names both readings and states the invariant, so the table reads as the
/// comparison it is. It prints only when the table holds a model row.
const DATE_LEGEND: &str = "Model rows: CURRENT is the date of the model revision this machine holds, LATEST the date the upstream last published. CURRENT is never after LATEST. STATUS reads the files: an update is available only when the files the machine should hold differ from the folder — the files the upstream lists for a model, the files the image manifest pins for an NPU model.";

/// The answer of a component that carries an update to apply.
pub(super) const OUTDATED: &str = "update available";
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
/// The answer of a value the machine holds no answer for, and of the
/// comparison it takes part in. A row whose one version is unread keeps the
/// version it knows in its cell and reads `unknown` for the unknown side and
/// for the comparison, so the STATUS cell never claims an update the machine
/// cannot verify.
const UNKNOWN: &str = "unknown";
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
/// what is new. Every model that sits on disk is listed with the date of the
/// revision the machine holds and the date the upstream publishes for it, and
/// every NPU model the configuration names with the revision the manifest
/// states for it. A model the user added is named by the repository it came
/// from, author and all, so the table separates the added models of one
/// account from the stock catalog; a catalog that cannot be read is named in
/// a warning and the rest of the report still prints. Every row carries the two
/// values the report compares and the comparison of those two in STATUS; no
/// cell carries a placeholder. Every installed component carries its own row:
/// the text table and the `json` document both list them all. Models that are
/// not installed are not listed: the command reports the machine, not the
/// catalog. Nothing on the machine is replaced. When the table holds a model
/// row, one dim line under it names what CURRENT and LATEST read for that row
/// and states that CURRENT is never after LATEST. The knowledge base keeps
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
    let is_loom_package = loom_package_dir(config).is_some();
    let added = added_models(config);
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
    let installed: Vec<(crate::registry::models::ModelKey, bool)> =
        installed_models(config, is_loom_package);
    let now = now_secs();
    spin.stage("Refreshing the knowledge base...");
    refresh_knowledge(config, now, &report).await;
    spin.stage("Updating the upstream research...");
    refresh_upstream_research(config, now, &spin, &report).await;
    let mut action_hints: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    spin.stage("Checking Halogen Flash...");
    let versions = engine_versions_from(config, &registry);
    let cli = cli_row(&mut action_hints);
    let engine = engine_row(&versions, &mut action_hints);
    report(&format!("Checked Halogen Flash: {}.", engine.0.status));
    let mut models = model_rows(
        config,
        installed,
        &spin,
        &report,
        &mut action_hints,
        &mut notes
    )
    .await?;
    models.extend(
        added_model_rows(config, added, &spin, &report, &mut action_hints, &mut notes).await?
    );
    let npu = npu_model_rows(
        config,
        &spin,
        &report,
        &npu_ids,
        &mut action_hints,
        &mut notes
    )
    .await;
    if json {
        drop(spin);
        for note in &notes {
            warn(note);
        }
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
    let dated = !models.is_empty() || !npu.is_empty();
    let mut rows: Vec<(UpdateRow, Color)> = vec![cli, engine];
    rows.extend(models);
    rows.extend(npu);
    print_update_report(
        spin,
        &rows,
        dated,
        &notes,
        &action_hints,
        registry.fetched_at
    );
    Ok(())
}

/// Print the text update table, legend, notes, action hints, and closing line.
fn print_update_report(
    spin: Spinner,
    rows: &[(UpdateRow, Color)],
    dated: bool,
    notes: &[String],
    action_hints: &[String],
    fetched_at: u64
) {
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
        for (row, color) in rows {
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
    for note in notes {
        warn(note);
    }
    for text in action_hints {
        warn(text);
    }
    if let Some(date) = short_date(fetched_at) {
        info(&format!("Registry facts read on {date}."));
    }
    hint(NEXT_STEP);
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
/// installed binary states `not installed` in the cells it cannot read a
/// value for, and a version the machine holds no answer for is kept apart:
/// the row keeps the version it knows and reads `unknown` for the rest, so
/// the row never discards a known version and never claims an update the
/// machine cannot verify.
///
/// # Arguments
///
/// * `action_hints` — collects the resolve command when the binary is stale or
///   the version comparison reads an update.
fn cli_row(action_hints: &mut Vec<String>) -> (UpdateRow, Color) {
    let stale = staleness();
    cli_row_from(
        installed_version(),
        repo_version(),
        stale.as_deref(),
        action_hints
    )
}

/// The CLI row from the two versions and the staleness fact the machine
/// answers.
///
/// A version the machine holds no answer for never discards the one it
/// knows: with no installed binary the row reads `not installed` and keeps
/// the repository version in the latest column when one answers; with the
/// repository version unread — an offline run — the row keeps the installed
/// version in the current column and reads `unknown` for the latest cell and
/// the comparison, reporting no update it cannot verify. When both versions
/// answer and the comparison reads an update the staleness fact does not
/// already name, the row carries the command that applies it.
///
/// # Arguments
///
/// * `installed` — the installed CLI's version, when the binary answers.
/// * `repo` — the repository's version, when a repository answers.
/// * `stale` — what the repository measures the binary behind, when it does.
/// * `action_hints` — collects the resolve command when the binary is stale or
///   the version comparison reads an update.
fn cli_row_from(
    installed: Option<String>,
    repo: Option<String>,
    stale: Option<&str>,
    action_hints: &mut Vec<String>
) -> (UpdateRow, Color) {
    let Some(installed) = installed else {
        return (
            UpdateRow {
                component:  String::from("CLI"),
                current:    String::from(NOT_INSTALLED),
                latest:     repo.unwrap_or_else(|| String::from(NOT_INSTALLED)),
                status:     String::from(NOT_INSTALLED),
                up_to_date: false
            },
            Color::Yellow
        );
    };
    let Some(latest) = repo else {
        return (
            UpdateRow {
                component:  String::from("CLI"),
                current:    installed,
                latest:     String::from(UNKNOWN),
                status:     String::from(UNKNOWN),
                up_to_date: true
            },
            Color::DarkGrey
        );
    };
    let (status, color, up_to_date) = cli_status(&installed, &latest, stale);
    if matches!(status, OUTDATED | BEHIND_REPO)
        && let Some(reason) = stale
    {
        action_hints.push(format!("The CLI is {reason}"));
    }
    if status == OUTDATED && stale.is_none() {
        action_hints.push(format!(
            "The CLI is behind the repository version {latest}. Run `xenon upgrade --cli` to update it."
        ));
    }
    (
        UpdateRow {
            component: String::from("CLI"),
            current: installed,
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
/// that reads no version on either side — settings name no image and the
/// cache holds no newest version — states `not set` in every cell. A row
/// with one version unread keeps the version it knows in its cell and reads
/// `unknown` for the unknown side and the comparison, so the row never
/// discards the known version and never claims an update the machine cannot
/// verify.
///
/// # Arguments
///
/// * `versions` — the two versions the comparison reads.
/// * `action_hints` — collects the engine command when an update is available.
fn engine_row(versions: &EngineVersions, action_hints: &mut Vec<String>) -> (UpdateRow, Color) {
    let (Some(current), Some(latest)) = (&versions.current, &versions.latest) else {
        let cell = |value: &Option<String>| value.clone().unwrap_or_else(|| String::from(UNKNOWN));
        let status = if versions.current.is_some() || versions.latest.is_some() {
            UNKNOWN
        } else {
            NOT_SET
        };
        return (
            UpdateRow {
                component:  String::from("Halogen Flash"),
                current:    cell(&versions.current),
                latest:     cell(&versions.latest),
                status:     String::from(status),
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

/// The stock models present on disk paired with whether each install is
/// partial. A Loom program package serves from its folder as-is, so the
/// main model stays out when one is configured. The partial flag reads the
/// catalog the caller holds, so a command that refreshes the registry
/// measures the models after the refresh, against the facts it just read.
fn installed_models(
    config: &Config,
    is_loom_package: bool
) -> Vec<(crate::registry::models::ModelKey, bool)> {
    crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| !(is_loom_package && *key == crate::registry::models::ModelKey::Qwen))
        .filter_map(|key| {
            let state = model_state(key, config);
            state
                .on_disk()
                .then_some((key, state == crate::registry::ModelState::Partial))
        })
        .collect()
}

/// Check every installed model against the upstream with a bounded number of
/// checks in flight: each check runs on its own blocking task, and a check
/// that stalls on a network timeout never keeps the checks behind it waiting.
/// The guard names a model whose check is in flight, and each check ends with
/// its own line naming the model and its result as the result arrives.
///
/// CURRENT carries the date of the revision the machine holds and LATEST the
/// date the upstream publishes for the model. STATUS reads the files: when
/// the folder holds the files the upstream lists — the held revision is the
/// newest, or the upstream moved without changing a model file — the row
/// reads `up to date` with the published date in both columns. When the
/// files differ, the row reads `update available` with CURRENT the date of
/// the revision the machine holds — never after LATEST — or the day the
/// files landed when the machine records no revision. STATUS also reads
/// `partial` when the install is incomplete and `not published` when the
/// upstream stayed silent and holds no date to compare against.
///
/// The rows come back in the order the models were given.
///
/// # Arguments
///
/// * `config` — the configuration the checkpoints come from.
/// * `installed` — the models on disk, in table order.
/// * `spin` — the guard that names the model whose check runs now.
/// * `step` — the hook each finished check names its line on.
/// * `action_hints` — collects the finish command of every partial model and
///   the update command of every model behind the upstream date.
///
/// # Errors
///
/// Returns an error when a check cannot run.
async fn model_rows(
    config: &Config,
    installed: Vec<(crate::registry::models::ModelKey, bool)>,
    spin: &Spinner,
    step: Step<'_>,
    action_hints: &mut Vec<String>,
    notes: &mut Vec<String>
) -> AppResult<Vec<(UpdateRow, Color)>> {
    let config = Arc::new(config.clone());
    let labels: Vec<String> = installed
        .iter()
        .map(|(key, _)| key.display_label())
        .collect();
    let mut pending: Vec<usize> = (0..labels.len()).collect();
    if let Some(first) = pending.first().copied() {
        spin.stage(&checking_stage("the model files", &labels[first]));
    }
    let checks: Vec<(usize, ModelCheck)> = installed
        .into_iter()
        .enumerate()
        .map(|(index, (key, partial))| {
            let config = Arc::clone(&config);
            (
                index,
                Box::new(move || {
                    let remote = remote_info_for(key);
                    let repo = key.source_repo().unwrap_or_default();
                    let dir = model_dir(key, &config);
                    let local = LocalRevision::for_repo(&repo, &dir);
                    let files_agree = freshness_for(&config, key, &dir)
                        .ok()
                        .flatten()
                        .map(|state| state == "current");
                    let mut hints = Vec::new();
                    let mut row_notes = Vec::new();
                    let mut note = |line: String| row_notes.push(line);
                    if partial {
                        hints.push(format!(
                            "{} is partial. Run `xenon model install {key}` to finish.",
                            key.display_label()
                        ));
                    }
                    let (row, color, _) = model_row(
                        &repo,
                        &key.to_string(),
                        &remote,
                        &local,
                        files_agree,
                        partial,
                        &mut note
                    );
                    if row.status == OUTDATED {
                        hints.push(model_update_line(&key.display_label()));
                    }
                    (row, color, hints, row_notes)
                }) as ModelCheck
            )
        })
        .collect();
    checked(checks, |index, (row, color, hints, row_notes)| {
        action_hints.extend(hints);
        notes.extend(row_notes);
        pending.retain(|pending_index| *pending_index != index);
        if let Some(next) = pending.first().copied() {
            spin.stage(&checking_stage("the model files", &labels[next]));
        }
        step(&format!(
            "Checked the model files for {}: {}.",
            labels[index], row.status
        ));
        (row, color)
    })
    .await
}

/// The number of model checks that stay in flight at once: a small fixed
/// bound keeps the machine from a flood of parallel fetches, and a check holds
/// its permit until its blocking work ends, so a stalled check never lets more
/// work start than the bound allows.
const CHECKS_IN_FLIGHT: usize = 8;

/// One model check paired with the position it fills: the work runs on its
/// own blocking task and answers the result the position holds — the row it
/// built, its actionable hints, and its informational notes.
pub(super) type ModelCheck =
    Box<dyn FnOnce() -> (UpdateRow, Color, Vec<String>, Vec<String>) + Send>;

/// Run the model checks with a bound on the number in flight, and place each
/// result by the position the check was given, so the results come back in
/// the order the checks were given whatever order the checks land in.
///
/// Each check runs on its own blocking task and holds one of the
/// [`CHECKS_IN_FLIGHT`] permits until its work ends, so a check that stalls
/// on a network timeout never keeps the checks behind it waiting. Launch and
/// consumption share one loop: each result reaches `landed` as it arrives,
/// while checks still run, and the next check is launched the moment a slot
/// frees — results are never consumed only after the last check was
/// launched.
///
/// # Arguments
///
/// * `checks` — the checks, each paired with the position it fills.
/// * `landed` — receives each result as it arrives and answers its placed
///   value.
///
/// # Errors
///
/// Returns an error when a check is interrupted.
pub(super) async fn checked<T, U, F>(
    checks: impl IntoIterator<Item = (usize, Box<dyn FnOnce() -> T + Send>)>,
    mut landed: F
) -> AppResult<Vec<U>>
where
    F: FnMut(usize, T) -> U,
    T: Send + 'static
{
    let checks: Vec<(usize, Box<dyn FnOnce() -> T + Send>)> = checks.into_iter().collect();
    let permits = Arc::new(tokio::sync::Semaphore::new(CHECKS_IN_FLIGHT));
    let count = checks.len();
    let mut set = tokio::task::JoinSet::new();
    let mut checks = checks.into_iter().peekable();
    let mut placed: Vec<Option<U>> = (0..count).map(|_| None).collect();

    // Launch and poll as one loop: a permit is released when a check ends —
    // before its result is consumed below — so the next check is launched the
    // moment a slot frees, and the loop never waits for the whole set to finish
    // before scheduling. Spawning a check is the only await that can park,
    // and it parks only while every permit is held, so landing is polled the
    // instant any check finishes.
    while let Some(&(_, _)) = checks.peek() {
        let Ok(permit) = Arc::clone(&permits).acquire_owned().await else {
            break;
        };
        let (index, check) = checks.next().ok_or_else(|| AppError::Generic {
            message: "peeked above".to_string()
        })?;
        set.spawn_blocking(move || {
            let _permit = permit;
            (index, check())
        });

        // Drain the finished checks before the next acquire parks this task,
        // so an early result reaches `landed` while checks still run.
        while let Some(joined) = set.try_join_next() {
            let (index, value) = joined.map_err(|error| AppError::Generic {
                message: format!("the model check was interrupted: {error}")
            })?;
            placed[index] = Some(landed(index, value));
        }
    }
    while let Some(joined) = set.join_next().await {
        let (index, value) = joined.map_err(|error| AppError::Generic {
            message: format!("the model check was interrupted: {error}")
        })?;
        placed[index] = Some(landed(index, value));
    }
    Ok(placed.into_iter().flatten().collect())
}

/// Build the row of one model from the facts the check reads.
///
/// CURRENT carries the date of the revision the machine holds and LATEST the
/// date the upstream publishes, so CURRENT is never after LATEST. STATUS
/// takes its verdict from the files the folder holds against the files the
/// upstream lists: when they agree the row reads `up to date`, when they
/// differ it reads `update available` — a confirmed difference outranks a
/// missing date, so a failed model-info call cannot hide an update the file
/// listing already confirmed. A missing published date degrades only the date
/// columns, which read `not published`. When the file listing could not be
/// read, STATUS reads `unknown` with no update claim and no upgrade hint,
/// keeping the local folder date in CURRENT when it is not after LATEST, or
/// `not published` when the upstream publishes no date either. A partial
/// install reads `partial` in STATUS whatever the dates say, and its CURRENT
/// never runs past LATEST.
///
/// # Arguments
///
/// * `repo` — the repository the model's files were fetched from.
/// * `component` — the machine name of the model, the row's component cell.
/// * `remote` — the SHA and the date the upstream publishes.
/// * `local` — the SHA the machine holds and the day its files landed.
/// * `files_agree` — whether the folder holds the files the upstream lists;
///   `None` when the comparison could not run and STATUS reads `unknown`.
/// * `partial` — whether the install is incomplete.
/// * `note` — collects informational notes about missing or clamped facts.
pub(super) fn model_row(
    repo: &str,
    component: &str,
    remote: &RemoteInfo,
    local: &LocalRevision,
    files_agree: Option<bool>,
    partial: bool,
    mut note: impl FnMut(String)
) -> (UpdateRow, Color, bool) {
    if partial {
        let current = match (local.fetched_on.as_deref(), remote.last_modified.as_deref()) {
            (Some(date), Some(latest)) if date > latest => String::from(UNKNOWN),
            (Some(date), _) => date.to_string(),
            (None, _) => String::from(NOT_PUBLISHED)
        };
        return (
            UpdateRow {
                component: component.to_string(),
                current,
                latest: remote
                    .last_modified
                    .clone()
                    .unwrap_or_else(|| String::from(NOT_PUBLISHED)),
                status: String::from(PARTIAL),
                up_to_date: false
            },
            Color::Yellow,
            false
        );
    }
    let latest = remote.last_modified.clone();
    match files_agree {
        Some(true) => (
            UpdateRow {
                component:  component.to_string(),
                current:    latest
                    .clone()
                    .unwrap_or_else(|| String::from(NOT_PUBLISHED)),
                latest:     latest
                    .clone()
                    .unwrap_or_else(|| String::from(NOT_PUBLISHED)),
                status:     String::from(UP_TO_DATE),
                up_to_date: true
            },
            Color::Green,
            true
        ),
        Some(false) => {
            let current = local_revision_date(repo, component, remote, local, &mut note);
            (
                UpdateRow {
                    component: component.to_string(),
                    current,
                    latest: latest.unwrap_or_else(|| String::from(NOT_PUBLISHED)),
                    status: String::from(OUTDATED),
                    up_to_date: false
                },
                Color::Yellow,
                false
            )
        }
        None => {
            let Some(latest) = latest else {
                return (
                    UpdateRow {
                        component:  component.to_string(),
                        current:    String::from(NOT_PUBLISHED),
                        latest:     String::from(NOT_PUBLISHED),
                        status:     String::from(NOT_PUBLISHED),
                        up_to_date: true
                    },
                    Color::DarkGrey,
                    true
                );
            };
            let current = match local.fetched_on.as_deref() {
                Some(date) if date <= latest.as_str() => date.to_string(),
                _ => String::from(UNKNOWN)
            };
            note(format!(
                "The upstream file listing for {component} did not arrive; the update status is unknown."
            ));
            (
                UpdateRow {
                    component: component.to_string(),
                    current,
                    latest,
                    status: String::from(UNKNOWN),
                    up_to_date: true
                },
                Color::DarkGrey,
                true
            )
        }
    }
}

/// The CURRENT cell of a model the machine holds trailing files of: the date
/// of the revision it holds — or the day the files landed when the machine
/// records no revision — degraded to the published date when that date does
/// not arrive.
///
/// A revision is an ancestor of the upstream's newest revision, so its date
/// is never after the published date. When the commits endpoint answers no
/// date — a silent endpoint, a revision it does not carry, or no revision
/// recorded at all — the cell degrades to the published date and the warning
/// names the fact, so the row never contradicts itself with a CURRENT after
/// LATEST.
///
/// # Arguments
///
/// * `repo` — the repository the model's files were fetched from.
/// * `component` — the machine name of the model, for the warning line.
/// * `remote` — the SHA and the date the upstream publishes.
/// * `local` — the SHA the machine holds and the day its files landed.
/// * `hint` — collects the line that names the degraded cell.
fn local_revision_date(
    repo: &str,
    component: &str,
    remote: &RemoteInfo,
    local: &LocalRevision,
    hint: &mut impl FnMut(String)
) -> String {
    let held = if local.sha.is_empty() {
        local.fetched_on.clone()
    } else {
        revision_date_for(repo, &local.sha)
    };
    match held {
        Some(date)
            if remote
                .last_modified
                .as_deref()
                .is_none_or(|latest| date.as_str() <= latest) =>
        {
            date
        }
        Some(date) => {
            hint(format!(
                "{component} states a revision date after the published date; the published date is shown."
            ));
            remote.last_modified.clone().unwrap_or(date)
        }
        None => {
            hint(format!(
                "The date of the revision {component} holds did not arrive; the published date is shown."
            ));
            remote.last_modified.clone().unwrap_or_default()
        }
    }
}

/// The line under the table a model behind the newest upstream revision
/// needs: the model by its name, the fact the STATUS cell states — the held
/// revision trails the newest, whatever the two dates read — and the command
/// that brings its files up to date.
///
/// A stock model is named by its label; an added model by the repository it
/// came from, author and all, because the label alone does not say which
/// account published it.
///
/// # Arguments
///
/// * `component` — the name the model carries in the report.
pub(super) fn model_update_line(component: &str) -> String {
    format!(
        "{component} is behind the newest revision the upstream publishes. Run `xenon upgrade --models` to update it."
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
/// pages and the digests the last run stored stay. A refresh that leaves the
/// base not fresh — a page that failed to download — reads as not refreshed,
/// so the closing line never claims a refresh that did not land. The step
/// hook names the line the step ends with.
async fn refresh_knowledge(config: &Config, now: u64, step: Step<'_>) {
    let pages_ok = if knowledge::is_fresh(now) {
        true
    } else {
        match knowledge::refresh(now, false).await {
            Ok(_) => knowledge::is_fresh(now),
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
    use std::{
        fs::{create_dir_all, write},
        sync::atomic::{AtomicUsize, Ordering as AtomicOrdering},
        thread::sleep
    };

    use super::*;

    /// The two engine versions of one case under test.
    fn versions(current: &str, latest: &str) -> EngineVersions {
        EngineVersions {
            current: Some(current.to_string()),
            latest:  Some(latest.to_string())
        }
    }

    /// A check whose result is the value it was paired with, delayed so the
    /// first check lands last: the gathered order must not follow the landing
    /// order.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_gathered_checks_keep_the_order_the_input_gave() {
        let checks: Vec<(usize, Box<dyn FnOnce() -> usize + Send>)> = (0..4)
            .map(|index| {
                (
                    index,
                    Box::new(move || {
                        sleep(std::time::Duration::from_millis(if index == 0 {
                            60
                        } else {
                            0
                        }));
                        index * index
                    }) as Box<dyn FnOnce() -> usize + Send>
                )
            })
            .collect();
        let rows = checked(checks, |_, value| value)
            .await
            .expect("the checks run");
        assert_eq!(
            rows,
            vec![0, 1, 4, 9],
            "the rows come back in the order the checks were given, whatever order they land in"
        );
    }

    /// More checks than the bound allows: the peak of checks in flight must
    /// stay within the bound, so a stalled check never lets the machine run
    /// more work at once than [`CHECKS_IN_FLIGHT`] permits. The first
    /// [`CHECKS_IN_FLIGHT`] checks are quick and a later one stalls: the
    /// bound must hold and the fast results must still land while the stall
    /// runs — consumption is not parked behind the whole set.
    #[tokio::test(flavor = "multi_thread")]
    async fn no_more_checks_than_the_bound_run_at_once() {
        let in_flight = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let landed_while_stalled = Arc::new(AtomicUsize::new(0));
        let checks: Vec<(usize, Box<dyn FnOnce() -> usize + Send>)> = (0..CHECKS_IN_FLIGHT + 4)
            .map(|index| {
                let in_flight = Arc::clone(&in_flight);
                let peak = Arc::clone(&peak);
                let landed_while_stalled = Arc::clone(&landed_while_stalled);
                (
                    index,
                    Box::new(move || {
                        let now = in_flight.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                        peak.fetch_max(now, AtomicOrdering::SeqCst);
                        if index >= CHECKS_IN_FLIGHT {
                            // The stalled tail: it holds its permit for the
                            // whole wait so the bound must hold regardless.
                            sleep(std::time::Duration::from_millis(300));
                        } else {
                            sleep(std::time::Duration::from_millis(20));
                            landed_while_stalled.fetch_add(1, AtomicOrdering::SeqCst);
                        }
                        in_flight.fetch_sub(1, AtomicOrdering::SeqCst)
                    }) as Box<dyn FnOnce() -> usize + Send>
                )
            })
            .collect();
        checked(checks, |_, _| ()).await.expect("the checks run");
        assert!(
            peak.load(AtomicOrdering::SeqCst) <= CHECKS_IN_FLIGHT,
            "the checks stay within the bound of {CHECKS_IN_FLIGHT}: the peak was {}",
            peak.load(AtomicOrdering::SeqCst)
        );
        assert_eq!(
            landed_while_stalled.load(AtomicOrdering::SeqCst),
            CHECKS_IN_FLIGHT,
            "the fast checks finish and are reported while the stalled tail still holds permits"
        );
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
    fn a_cli_with_an_unread_repository_version_keeps_the_installed_version() {
        let mut hints = Vec::new();
        let (row, _) = cli_row_from(Some(String::from("0.10.1")), None, None, &mut hints);
        assert_eq!(
            row.current, "0.10.1",
            "the installed version stays in its cell"
        );
        assert_eq!(row.latest, UNKNOWN, "the unread side reads unknown");
        assert_eq!(
            row.status, UNKNOWN,
            "the row claims no update the machine cannot verify"
        );
        assert!(
            row.up_to_date,
            "an unread version reports no update to apply"
        );
        assert!(hints.is_empty(), "no finding, no line: {hints:?}");
    }

    #[test]
    fn a_cli_with_no_installed_binary_keeps_the_repository_version() {
        let mut hints = Vec::new();
        let (row, _) = cli_row_from(None, Some(String::from("0.11.0")), None, &mut hints);
        assert_eq!(row.current, NOT_INSTALLED);
        assert_eq!(row.latest, "0.11.0", "the known repository version stays");
        assert_eq!(row.status, NOT_INSTALLED);
        assert!(!row.up_to_date, "installing the CLI is an update to apply");
    }

    #[test]
    fn a_version_only_cli_update_carries_the_upgrade_command() {
        let mut hints = Vec::new();
        let (row, _) = cli_row_from(
            Some(String::from("0.10.1")),
            Some(String::from("0.11.0")),
            None,
            &mut hints
        );
        assert_eq!(row.status, OUTDATED);
        assert_eq!(hints.len(), 1, "one finding, one line: {hints:?}");
        assert!(
            hints[0].contains("`xenon upgrade --cli`"),
            "the line names the command: {}",
            hints[0]
        );
    }

    #[test]
    fn a_stale_cli_keeps_its_staleness_line_alone() {
        let mut hints = Vec::new();
        let (row, _) = cli_row_from(
            Some(String::from("0.10.1")),
            Some(String::from("0.11.0")),
            Some("older than the repository. Run `xenon upgrade --cli`"),
            &mut hints
        );
        assert_eq!(row.status, OUTDATED);
        assert_eq!(
            hints.len(),
            1,
            "the staleness reason already names the command: {hints:?}"
        );
        assert!(hints[0].starts_with("The CLI is older than the repository"));
    }

    #[test]
    fn an_engine_with_one_unread_version_keeps_the_known_one() {
        let mut hints = Vec::new();
        let versions = EngineVersions {
            current: Some(String::from("0.24.0")),
            latest:  None
        };
        let (row, _) = engine_row(&versions, &mut hints);
        assert_eq!(row.current, "0.24.0", "the known version stays in its cell");
        assert_eq!(row.latest, UNKNOWN, "the unread side reads unknown");
        assert_eq!(row.status, UNKNOWN);
        assert!(
            row.up_to_date,
            "an unread version reports no update to apply"
        );
        let versions = EngineVersions {
            current: None,
            latest:  Some(String::from("0.24.0"))
        };
        let (row, _) = engine_row(&versions, &mut hints);
        assert_eq!(row.current, UNKNOWN);
        assert_eq!(row.latest, "0.24.0", "the known version stays in its cell");
        assert_eq!(row.status, UNKNOWN);
        assert!(hints.is_empty(), "no finding, no line: {hints:?}");
    }

    #[test]
    fn the_model_update_line_names_the_model_and_the_command() {
        let line = model_update_line(&crate::registry::models::ModelKey::Qwen27B.display_label());
        assert_eq!(
            line,
            "Qwen3.8-27B is behind the newest revision the upstream publishes. Run `xenon upgrade --models` to update it."
        );
    }

    #[test]
    fn the_added_model_update_line_names_the_repository_and_the_command() {
        let line = model_update_line("johnlockejrr/Swift-Qwen4-35B-A3B-ht4-HGN");
        assert_eq!(
            line,
            "johnlockejrr/Swift-Qwen4-35B-A3B-ht4-HGN is behind the newest revision the upstream publishes. Run `xenon upgrade --models` to update it."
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
    fn the_table_names_an_added_model_by_its_repository() {
        assert_eq!(
            display_component("johnlockejrr/Swift-Qwen4-35B-A3B-ht4-HGN"),
            "johnlockejrr/Swift-Qwen4-35B-A3B-ht4-HGN",
            "an added model carries its author in the table"
        );
        assert_eq!(
            display_component("peonist-ai/halogen-qwen4-35b-a3b-ht5"),
            "peonist-ai/halogen-qwen4-35b-a3b-ht5"
        );
    }

    /// A repository for the fixtures that name no real one.
    const TEST_REPO: &str = "owner/test-model";

    #[test]
    fn a_model_row_never_reads_current_after_latest() {
        let mut notes: Vec<String> = Vec::new();
        let mut note = |line: String| notes.push(line);
        let remote = RemoteInfo {
            sha:           String::from("a1"),
            last_modified: Some(String::from("2026-10-21"))
        };
        let local = LocalRevision {
            sha:        String::from("a1"),
            fetched_on: Some(String::from("2026-12-05"))
        };
        let (row, _, _) = model_row(
            TEST_REPO,
            "decider-0.8b",
            &remote,
            &local,
            Some(true),
            false,
            &mut note
        );
        assert_eq!(row.current, "2026-10-21", "the held files agree");
        assert_eq!(row.latest, "2026-10-21");
        assert_eq!(row.status, UP_TO_DATE);
        assert_eq!(
            notes,
            [] as [String; 0],
            "an up-to-date model needs no note"
        );
    }

    #[test]
    fn a_matching_sha_does_not_mark_an_unchecked_model_up_to_date() {
        let mut notes: Vec<String> = Vec::new();
        let mut note = |line: String| notes.push(line);
        let remote = RemoteInfo {
            sha:           String::from("a1"),
            last_modified: Some(String::from("2026-12-29"))
        };
        let local = LocalRevision {
            sha:        String::from("a1"),
            fetched_on: Some(String::from("2026-12-05"))
        };
        let (row, color, up_to_date) = model_row(
            TEST_REPO, "inkling", &remote, &local, None, false, &mut note
        );
        assert_eq!(row.status, UNKNOWN, "no file listing means unknown status");
        assert_eq!(row.current, "2026-12-05");
        assert_eq!(row.latest, "2026-12-29");
        assert_eq!(color, Color::DarkGrey);
        assert!(up_to_date, "an unknown check reports no false update");
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn an_unchecked_model_with_fetched_on_after_latest_shows_unknown() {
        let mut notes: Vec<String> = Vec::new();
        let mut note = |line: String| notes.push(line);
        let remote = RemoteInfo {
            sha:           String::from("a1"),
            last_modified: Some(String::from("2026-10-21"))
        };
        let local = LocalRevision {
            sha:        String::new(),
            fetched_on: Some(String::from("2026-12-05"))
        };
        let (row, color, up_to_date) = model_row(
            TEST_REPO, "inkling", &remote, &local, None, false, &mut note
        );
        assert_eq!(row.current, UNKNOWN, "current is never after latest");
        assert_eq!(row.latest, "2026-10-21");
        assert_eq!(row.status, UNKNOWN);
        assert_eq!(color, Color::DarkGrey);
        assert!(up_to_date);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn an_upstream_move_that_changes_no_model_file_reads_up_to_date() {
        let mut hint = |_line: String| {};
        let remote = RemoteInfo {
            sha:           String::from("b2"),
            last_modified: Some(String::from("2026-12-29"))
        };
        let local = LocalRevision {
            sha:        String::from("a1"),
            fetched_on: Some(String::from("2026-12-29"))
        };
        let (row, color, up_to_date) = model_row(
            TEST_REPO,
            "qwen4",
            &remote,
            &local,
            Some(true),
            false,
            &mut hint
        );
        assert_eq!(row.status, UP_TO_DATE, "the files agree; nothing to apply");
        assert_eq!(row.current, "2026-12-29");
        assert_eq!(row.latest, "2026-12-29");
        assert_eq!(color, Color::Green);
        assert!(up_to_date);
    }

    #[test]
    fn a_held_revision_with_no_recorded_sha_and_agreeing_files_reads_up_to_date() {
        let mut hint = |_line: String| {};
        let remote = RemoteInfo {
            sha:           String::from("remote-sha"),
            last_modified: Some(String::from("2026-12-29"))
        };
        let local = LocalRevision {
            sha:        String::new(),
            fetched_on: Some(String::from("2026-11-01"))
        };
        let (row, color, up_to_date) = model_row(
            TEST_REPO,
            "inkling",
            &remote,
            &local,
            Some(true),
            false,
            &mut hint
        );
        assert_eq!(
            row.current, "2026-12-29",
            "the files agree with the listing"
        );
        assert_eq!(row.latest, "2026-12-29");
        assert_eq!(row.status, UP_TO_DATE);
        assert_eq!(color, Color::Green);
        assert!(up_to_date);
    }

    #[test]
    fn a_model_with_no_evidence_on_either_side_never_reads_up_to_date() {
        let mut notes = Vec::new();
        let mut note = |line: String| notes.push(line);
        let remote = RemoteInfo {
            sha:           String::from("remote-sha"),
            last_modified: Some(String::from("2026-12-29"))
        };
        let local = LocalRevision {
            sha:        String::new(),
            fetched_on: Some(String::from("2026-11-01"))
        };
        let (row, color, up_to_date) = model_row(
            TEST_REPO, "inkling", &remote, &local, None, false, &mut note
        );
        assert_ne!(row.status, UP_TO_DATE, "no evidence states up to date");
        assert_eq!(row.status, UNKNOWN, "an unread listing states unknown");
        assert_eq!(row.current, "2026-11-01", "the day the files landed");
        assert_eq!(color, Color::DarkGrey);
        assert!(up_to_date, "an unknown check claims no false update");
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn a_trailing_model_with_differing_files_reads_update_available() {
        let mut hint = |_line: String| {};
        let remote = RemoteInfo {
            sha:           String::from("remote-sha"),
            last_modified: Some(String::from("2026-12-29"))
        };
        let local = LocalRevision {
            sha:        String::new(),
            fetched_on: Some(String::from("2026-12-20"))
        };
        let (row, color, up_to_date) = model_row(
            TEST_REPO,
            "inkling",
            &remote,
            &local,
            Some(false),
            false,
            &mut hint
        );
        assert_eq!(row.status, OUTDATED);
        assert_eq!(row.current, "2026-12-20", "the day the files landed");
        assert_ne!(
            row.current, row.latest,
            "the row does not contradict itself"
        );
        assert_eq!(color, Color::Yellow);
        assert!(!up_to_date);
    }

    #[test]
    fn a_model_the_upstream_publishes_no_date_reads_not_published() {
        let mut hint = |_line: String| {};
        let remote = RemoteInfo {
            sha:           String::from("remote-sha"),
            last_modified: None
        };
        let local = LocalRevision {
            sha:        String::from("local-sha"),
            fetched_on: Some(String::from("2026-11-26"))
        };
        let (row, _, _) = model_row(
            TEST_REPO, "qwen3.8", &remote, &local, None, false, &mut hint
        );
        assert_eq!(row.current, NOT_PUBLISHED);
        assert_eq!(row.latest, NOT_PUBLISHED);
        assert_eq!(row.status, NOT_PUBLISHED);
    }

    #[test]
    fn a_partial_model_reads_partial_whatever_the_dates_say() {
        let mut hint = |_line: String| {};
        let remote = RemoteInfo {
            sha:           String::from("remote-sha"),
            last_modified: Some(String::from("2026-12-29"))
        };
        let local = LocalRevision {
            sha:        String::from("local-sha"),
            fetched_on: Some(String::from("2026-11-26"))
        };
        let (row, color, up_to_date) =
            model_row(TEST_REPO, "qwen3.8", &remote, &local, None, true, &mut hint);
        assert_eq!(row.status, PARTIAL);
        assert_eq!(color, Color::Yellow);
        assert!(!up_to_date);
    }

    /// A confirmed difference in the files reads `update available` even when
    /// the upstream publishes no date, so a failed model-info call cannot
    /// hide an update the file listing already confirmed.
    #[test]
    fn a_confirmed_file_difference_reads_update_available_without_a_date() {
        let mut hint = |_line: String| {};
        let remote = RemoteInfo {
            sha:           String::from("remote-sha"),
            last_modified: None
        };
        let local = LocalRevision {
            sha:        String::new(),
            fetched_on: Some(String::from("2026-12-20"))
        };
        let (row, color, up_to_date) = model_row(
            TEST_REPO,
            "inkling",
            &remote,
            &local,
            Some(false),
            false,
            &mut hint
        );
        assert_eq!(
            row.status, OUTDATED,
            "the files confirm an update without a date"
        );
        assert_eq!(
            row.latest, NOT_PUBLISHED,
            "the missing date degrades the column"
        );
        assert_eq!(color, Color::Yellow);
        assert!(!up_to_date);
    }

    /// A partial install's CURRENT never runs past LATEST, even when the
    /// folder date sits after the published date.
    #[test]
    fn a_partial_row_never_reads_current_past_latest() {
        let mut hint = |_line: String| {};
        let remote = RemoteInfo {
            sha:           String::from("remote-sha"),
            last_modified: Some(String::from("2026-10-21"))
        };
        let local = LocalRevision {
            sha:        String::from("local-sha"),
            fetched_on: Some(String::from("2026-12-05"))
        };
        let (row, _, _) = model_row(TEST_REPO, "qwen3.8", &remote, &local, None, true, &mut hint);
        assert_eq!(row.status, PARTIAL);
        assert_eq!(
            row.current, UNKNOWN,
            "the folder date after LATEST degrades to unknown, never past it"
        );
    }

    #[test]
    fn the_date_legend_states_current_never_after_latest() {
        assert!(
            DATE_LEGEND.contains("never after LATEST"),
            "the legend pins the invariant: {DATE_LEGEND}"
        );
        assert!(
            !DATE_LEGEND.contains("A CURRENT after LATEST is still up to date"),
            "the legend drops the false reading: {DATE_LEGEND}"
        );
    }

    #[test]
    fn an_ahead_cli_ignores_staleness_warnings() {
        let mut hints = Vec::new();
        let (row, color) = cli_row_from(
            Some(String::from("0.11.0")),
            Some(String::from("0.10.1")),
            Some("older than the repository. Run `xenon upgrade --cli`"),
            &mut hints
        );
        assert_eq!(row.status, AHEAD);
        assert_eq!(color, Color::Green);
        assert!(row.up_to_date);
        assert!(
            hints.is_empty(),
            "an ahead CLI must not emit a behind-repo hint: {hints:?}"
        );
    }

    #[test]
    fn engine_versions_from_reads_a_fallback_registry_without_fresh_cache() {
        let mut registry = embedded().expect("the snapshot parses");
        registry.fetched_at = 0;
        registry.image.tags = vec![String::from("99.0.0")];
        let config = Config {
            halogen_image: Some(String::from(
                "ghcr.io/peonist-ai/halogen-flash-server:0.1.0"
            )),
            ..Config::default()
        };
        let versions = engine_versions_from(&config, &registry);
        assert_eq!(versions.current.as_deref(), Some("0.1.0"));
        assert_eq!(versions.latest.as_deref(), Some("99.0.0"));
    }

    #[test]
    fn a_loom_package_skips_the_main_model_in_installed_models() {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), "{}").expect("the manifest");
        let qwen_dir = dir.path().join("qwen");
        create_dir_all(&qwen_dir).expect("the qwen folder");
        write(qwen_dir.join("qwen38-flash-next-v2.hgn"), b"x").expect("a file");
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            models_dir: Some(qwen_dir),
            ..Config::default()
        };
        let listed = installed_models(&config, true);
        assert!(
            !listed
                .iter()
                .any(|(key, _)| *key == crate::registry::models::ModelKey::Qwen),
            "a Loom package must not treat the main model folder as a stock install: {listed:?}"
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
