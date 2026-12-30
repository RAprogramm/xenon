// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU rows of the update table: the disk check and the upstream date of
//! the NPU models the configuration names.

use std::{path::PathBuf, sync::Arc};

use comfy_table::Color;

use crate::{
    cli::{
        output::{UpdateRow, warn},
        spinner::Spinner
    },
    config::Config,
    knowledge::upstream::Step,
    npu::load_manifest,
    registry::npu::{ModelCheckResult, NpuManifest, npu_dir},
    weights::{folder_date, repo_update_date}
};

/// The answer of a model the files on disk are not complete.
const PARTIAL: &str = "partial";
/// The answer of a model whose files match the revision the manifest states.
const UP_TO_DATE: &str = "up to date";
/// The answer of a model the upstream publishes a date newer than the folder
/// holds.
const OUTDATED: &str = "update available";
/// The answer of a name the manifest of the configured image holds no entry
/// for.
const ABSENT: &str = "not in the manifest";
/// The answer of a model the upstream publishes no date for.
const NOT_PUBLISHED: &str = "not published";
/// The answer of a model the machine holds no files for.
const NOT_FETCHED: &str = "not fetched";

/// The row of an NPU model the configuration names, with its disk state.
///
/// CURRENT carries the date the model's own folder states — the newest
/// modification time among its files, the day the model was fetched — and
/// LATEST the update date the upstream publishes for the model's repository.
/// STATUS reads the two on the table's comparison vocabulary:
/// `update available` when the upstream publishes a date newer than the
/// folder holds, `partial` when the fetch is incomplete, `up to date` when
/// the two agree, and `not published` when the upstream stayed silent and
/// holds no date to compare against. A model the machine holds no files for
/// states `not fetched` in CURRENT. A name the manifest does not carry keeps
/// the row and states `not in the manifest` in every cell instead of
/// disappearing from the report. A manifest that cannot be read is named in
/// a warning, and the rows carry the rest. Every model runs its disk check
/// and its upstream date as one task on its own thread, and each model's line
/// prints as its pair completes, naming the next model that still runs.
///
/// # Arguments
///
/// * `config` — the configuration the named models come from.
/// * `spin` — the guard the model whose check runs is named on.
/// * `step` — the hook each finished model names its line on.
/// * `ids` — the model ids the configuration names.
/// * `action_hints` — collects the fetch command of every incomplete model and
///   the update command of every model behind the upstream date.
pub(super) async fn npu_model_rows(
    config: &Config,
    spin: &Spinner,
    step: Step<'_>,
    ids: &[String],
    action_hints: &mut Vec<String>
) -> Vec<(UpdateRow, Color)> {
    if ids.is_empty() {
        return Vec::new();
    }
    spin.stage("Reading the NPU manifest...");
    let manifest = match load_manifest(config).await {
        Ok(manifest) => {
            step("Read the NPU manifest.");
            manifest
        }
        Err(error) => {
            warn(&format!(
                "Xenon could not read the NPU manifest: {error}. The NPU models are not listed."
            ));
            step("The NPU manifest could not be read.");
            return Vec::new();
        }
    };
    checked_with_dates(manifest, ids, npu_dir(), spin, step, action_hints).await
}

/// Check each named NPU model against the manifest and fetch its upstream
/// date, one model at a time on its own task, and print the model's line as
/// its pair completes. The guard names the model whose check still runs, so
/// no stage sits silent for longer than one check. The rows keep the order of
/// the ids for the table; the lines may arrive in completion order.
///
/// A model the manifest names no repository for, or an endpoint that stays
/// silent, carries no date.
///
/// # Arguments
///
/// * `manifest` — the manifest the files are checked against.
/// * `ids` — the model ids the configuration names.
/// * `npu_root` — the folder the model files sit in.
/// * `spin` — the guard the model whose check runs is named on.
/// * `step` — the hook each finished model names its line on.
/// * `action_hints` — collects the fetch command of every incomplete model and
///   the update command of every model behind the upstream date.
async fn checked_with_dates(
    manifest: NpuManifest,
    ids: &[String],
    npu_root: PathBuf,
    spin: &Spinner,
    step: Step<'_>,
    action_hints: &mut Vec<String>
) -> Vec<(UpdateRow, Color)> {
    let mut pending: Vec<String> = ids.to_vec();
    if let Some(first) = pending.first() {
        spin.stage(&format!("Checking the NPU model files for {first}..."));
    }
    let manifest = Arc::new(manifest);
    let dir = Arc::new(npu_root.clone());
    let mut set = tokio::task::JoinSet::new();
    for (index, id) in ids.iter().enumerate() {
        let repo = manifest
            .models
            .get(id)
            .map_or_else(String::new, |model| model.repo.clone());
        let manifest = Arc::clone(&manifest);
        let id = id.clone();
        let dir = Arc::clone(&dir);
        set.spawn_blocking(move || {
            let result = manifest.check_model(&id, &dir);
            let date = if repo.is_empty() {
                None
            } else {
                repo_update_date(&repo)
            };
            (index, id, result, date)
        });
    }
    let mut rows: Vec<(usize, UpdateRow, Color)> = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok((index, id, result, date)) = joined {
            let local = folder_date(&npu_root.join(&id));
            let (row, color) = npu_row(&id, result, local, date, action_hints);
            pending.retain(|pending_id| *pending_id != id);
            if let Some(next) = pending.first() {
                spin.stage(&format!("Checking the NPU model files for {next}..."));
            }
            step(&format!(
                "Checked the NPU model files for {id}: {}.",
                row.status
            ));
            rows.push((index, row, color));
        }
    }
    rows.sort_by_key(|(index, ..)| *index);
    rows.into_iter()
        .map(|(_, row, color)| (row, color))
        .collect()
}

/// The row of one NPU model, built from its disk check, its local folder date,
/// and the upstream date.
///
/// A name the manifest does not carry reads `not in the manifest` in every
/// cell. A model whose files are whole reads the comparison of its two dates;
/// a model whose fetch runs short reads `partial` and carries the fetch
/// command.
fn npu_row(
    id: &str,
    result: Option<ModelCheckResult>,
    local: Option<String>,
    date: Option<String>,
    action_hints: &mut Vec<String>
) -> (UpdateRow, Color) {
    match result {
        None => (
            UpdateRow {
                component:  id.to_string(),
                current:    String::from(ABSENT),
                latest:     String::from(ABSENT),
                status:     String::from(ABSENT),
                up_to_date: true
            },
            Color::DarkGrey
        ),
        Some(result) if result.missing == 0 && result.wrong == 0 => {
            let (status, color, up_to_date) = match (&local, &date) {
                (_, None) => (NOT_PUBLISHED, Color::DarkGrey, true),
                (Some(local), Some(latest)) if local < latest => {
                    action_hints.push(format!(
                        "`{id}` is older than the date the upstream publishes. Run `xenon upgrade --npu` to update it."
                    ));
                    (OUTDATED, Color::Yellow, false)
                }
                _ => (UP_TO_DATE, Color::Green, true)
            };
            let current = local.unwrap_or_else(|| String::from(NOT_FETCHED));
            let latest = date.unwrap_or_else(|| String::from(NOT_PUBLISHED));
            (
                UpdateRow {
                    component: id.to_string(),
                    current,
                    latest,
                    status: String::from(status),
                    up_to_date
                },
                color
            )
        }
        Some(_) => {
            action_hints.push(format!(
                "`{id}` is partial. Run `xenon upgrade --npu` to fetch."
            ));
            let current = local.unwrap_or_else(|| String::from(NOT_FETCHED));
            let latest = date.unwrap_or_else(|| String::from(NOT_PUBLISHED));
            (
                UpdateRow {
                    component: id.to_string(),
                    current,
                    latest,
                    status: String::from(PARTIAL),
                    up_to_date: false
                },
                Color::Yellow
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk check result with the given missing and wrong counts.
    fn check(missing: usize, wrong: usize) -> ModelCheckResult {
        ModelCheckResult {
            id: String::from("model"),
            state: String::from("complete"),
            good: 1,
            total: 1,
            size_gib: 0.1,
            missing,
            wrong
        }
    }

    #[test]
    fn a_name_the_manifest_lacks_reads_absent_in_every_cell() {
        let mut hints = Vec::new();
        let (row, _) = npu_row("model", None, None, None, &mut hints);
        assert_eq!(row.current, ABSENT);
        assert_eq!(row.latest, ABSENT);
        assert_eq!(row.status, ABSENT);
        assert!(hints.is_empty(), "an absent model needs no line: {hints:?}");
    }

    #[test]
    fn a_whole_model_newer_than_the_upstream_reads_up_to_date() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            Some(String::from("2026-12-05")),
            Some(String::from("2026-10-21")),
            &mut hints
        );
        assert_eq!(row.current, "2026-12-05");
        assert_eq!(row.latest, "2026-10-21");
        assert_eq!(row.status, UP_TO_DATE);
        assert!(hints.is_empty(), "no finding, no line: {hints:?}");
    }

    #[test]
    fn a_whole_model_behind_the_upstream_reads_update_available_and_carries_a_line() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            Some(String::from("2026-10-01")),
            Some(String::from("2026-12-21")),
            &mut hints
        );
        assert_eq!(row.status, OUTDATED);
        assert!(!row.up_to_date);
        assert_eq!(hints.len(), 1, "one finding, one line: {hints:?}");
        assert!(
            hints[0].contains("`xenon upgrade --npu`"),
            "the line names the command: {}",
            hints[0]
        );
    }

    #[test]
    fn a_model_with_no_upstream_date_reads_not_published() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            Some(String::from("2026-12-05")),
            None,
            &mut hints
        );
        assert_eq!(row.latest, NOT_PUBLISHED);
        assert_eq!(row.status, NOT_PUBLISHED);
    }

    #[test]
    fn a_short_fetch_reads_partial_and_carries_the_fetch_line() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(2, 0)),
            Some(String::from("2026-12-05")),
            Some(String::from("2026-10-21")),
            &mut hints
        );
        assert_eq!(row.status, PARTIAL);
        assert!(!row.up_to_date);
        assert_eq!(hints.len(), 1, "one finding, one line: {hints:?}");
        assert!(
            hints[0].contains("is partial"),
            "the line names the state: {}",
            hints[0]
        );
    }

    #[test]
    fn a_model_with_no_local_files_reads_not_fetched() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(3, 0)),
            None,
            Some(String::from("2026-10-21")),
            &mut hints
        );
        assert_eq!(row.current, NOT_FETCHED);
        assert_eq!(row.status, PARTIAL);
    }
}
