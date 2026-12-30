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
        spinner::{Spinner, checking_stage}
    },
    config::Config,
    knowledge::upstream::Step,
    npu::load_manifest,
    registry::npu::{ModelCheckResult, NpuManifest, npu_dir},
    weights::{
        folder_date,
        hf_api::{HfApi, RemoteInfo},
        revision_date_for
    }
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
/// CURRENT carries the date of the revision the manifest pins for the model —
/// the revision the fetched files were verified against — and LATEST the
/// update date the upstream publishes for the model's repository, so CURRENT
/// is never after LATEST. A model whose pinned revision is the upstream's
/// newest reads CURRENT as that date and `up to date`; a model whose pinned
/// revision trails the newest reads CURRENT as the date of the pinned
/// revision and `update available`. STATUS reads the two on the table's
/// comparison vocabulary, with `partial` when the fetch is incomplete and
/// `not published` when the upstream stayed silent and holds no date to
/// compare against. A model the machine holds no files for states
/// `not fetched` in CURRENT. A name the manifest does not carry keeps the row
/// and states `not in the manifest` in every cell instead of disappearing
/// from the report. A manifest that cannot be read is named in a warning,
/// and the rows carry the rest. Every model runs its disk check and its
/// upstream date as one task on its own thread, all at once, and each
/// model's line prints as its pair completes while the guard names the first
/// check still running and how many more run beside it.
///
/// # Arguments
///
/// * `config` — the configuration the named models come from.
/// * `spin` — the guard that names the first check still running and how many
///   more run beside it.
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
/// date, every model on its own task at once, and print the model's line as
/// its pair completes. The guard names the first check still running and how
/// many more run beside it, so no stage sits silent for longer than one
/// check. The rows keep the order of the ids for the table; the lines may
/// arrive in completion order.
///
/// A model the manifest names no repository for, or an endpoint that stays
/// silent, carries no date.
///
/// # Arguments
///
/// * `manifest` — the manifest the files are checked against.
/// * `ids` — the model ids the configuration names.
/// * `npu_root` — the folder the model files sit in.
/// * `spin` — the guard that names the first check still running and how many
///   more run beside it.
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
        spin.stage(&checking_stage(
            "the NPU model files",
            first,
            pending.len() - 1
        ));
    }
    let manifest = Arc::new(manifest);
    let dir = Arc::new(npu_root);
    let mut set = tokio::task::JoinSet::new();
    for (index, id) in ids.iter().enumerate() {
        let repo = manifest
            .models
            .get(id)
            .map_or_else(String::new, |model| model.repo.clone());
        let revision = manifest
            .models
            .get(id)
            .map_or_else(String::new, |model| model.revision.clone());
        let manifest = Arc::clone(&manifest);
        let id = id.clone();
        let dir = Arc::clone(&dir);
        set.spawn_blocking(move || {
            let result = manifest.check_model(&id, &dir);
            let remote = if repo.is_empty() {
                silent_remote()
            } else {
                HfApi::with_repo(&repo)
                    .fetch_info()
                    .unwrap_or_else(|_| silent_remote())
            };
            let local = folder_date(&dir.join(&id));
            let revision_date = if revision.is_empty() {
                None
            } else {
                revision_date_for(&repo, &revision)
            };
            (index, id, result, remote, local, revision, revision_date)
        });
    }
    let mut rows: Vec<(usize, UpdateRow, Color)> = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok((index, id, result, remote, local, revision, revision_date)) = joined {
            let (row, color) = npu_row(
                &id,
                result,
                &remote,
                local.as_deref(),
                &revision,
                revision_date.as_deref(),
                action_hints
            );
            pending.retain(|pending_id| *pending_id != id);
            if let Some(next) = pending.first() {
                spin.stage(&checking_stage(
                    "the NPU model files",
                    next,
                    pending.len() - 1
                ));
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

/// The answer of an endpoint that stays silent: no SHA and no date.
const fn silent_remote() -> RemoteInfo {
    RemoteInfo {
        sha:           String::new(),
        last_modified: None
    }
}

/// The row of one NPU model, built from its disk check, the remote facts,
/// and the revision the manifest pins.
///
/// A name the manifest does not carry reads `not in the manifest` in every
/// cell. A model whose files are whole reads the comparison of the pinned
/// revision's date and the published date; a model whose fetch runs short
/// reads `partial` and carries the fetch command. CURRENT is never after
/// LATEST: the pinned revision's date is never after the published date, and
/// when that date does not arrive the cell carries the published date with a
/// warning instead.
fn npu_row(
    id: &str,
    result: Option<ModelCheckResult>,
    remote: &RemoteInfo,
    fetched_on: Option<&str>,
    revision: &str,
    revision_date: Option<&str>,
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
            let Some(latest) = remote.last_modified.clone() else {
                return (
                    UpdateRow {
                        component:  id.to_string(),
                        current:    String::from(NOT_PUBLISHED),
                        latest:     String::from(NOT_PUBLISHED),
                        status:     String::from(NOT_PUBLISHED),
                        up_to_date: true
                    },
                    Color::DarkGrey
                );
            };
            let held_is_newest = !remote.sha.is_empty() && revision == remote.sha;
            if held_is_newest {
                return (
                    UpdateRow {
                        component: id.to_string(),
                        current: latest.clone(),
                        latest,
                        status: String::from(UP_TO_DATE),
                        up_to_date: true
                    },
                    Color::Green
                );
            }
            let current = match (revision_date, fetched_on) {
                (Some(date), _) if !date.is_empty() => date.to_string(),
                _ => {
                    action_hints.push(format!(
                        "The date of the revision `{id}` holds did not arrive; the published date is shown."
                    ));
                    latest.clone()
                }
            };
            action_hints.push(format!(
                "`{id}` is behind the newest revision the upstream publishes. Run `xenon upgrade --npu` to update it."
            ));
            (
                UpdateRow {
                    component: id.to_string(),
                    current,
                    latest,
                    status: String::from(OUTDATED),
                    up_to_date: false
                },
                Color::Yellow
            )
        }
        Some(_) => {
            action_hints.push(format!(
                "`{id}` is partial. Run `xenon upgrade --npu` to fetch."
            ));
            let current = fetched_on.map_or_else(|| String::from(NOT_FETCHED), String::from);
            let latest = remote
                .last_modified
                .clone()
                .unwrap_or_else(|| String::from(NOT_PUBLISHED));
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

    /// The remote facts of one fixture: the newest SHA and its date.
    fn remote(sha: &str, last_modified: Option<&str>) -> RemoteInfo {
        RemoteInfo {
            sha:           sha.to_string(),
            last_modified: last_modified.map(String::from)
        }
    }

    #[test]
    fn a_name_the_manifest_lacks_reads_absent_in_every_cell() {
        let mut hints = Vec::new();
        let (row, _) = npu_row("model", None, &remote("", None), None, "", None, &mut hints);
        assert_eq!(row.current, ABSENT);
        assert_eq!(row.latest, ABSENT);
        assert_eq!(row.status, ABSENT);
        assert!(hints.is_empty(), "an absent model needs no line: {hints:?}");
    }

    #[test]
    fn a_whole_model_holding_the_newest_revision_reads_up_to_date() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-a", Some("2026-10-21")),
            Some("2026-12-05"),
            "rev-a",
            None,
            &mut hints
        );
        assert_eq!(row.current, "2026-10-21");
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
            &remote("rev-b", Some("2026-12-21")),
            Some("2026-10-01"),
            "rev-a",
            Some("2026-10-01"),
            &mut hints
        );
        assert_eq!(row.current, "2026-10-01");
        assert_eq!(row.latest, "2026-12-21");
        assert_eq!(row.status, OUTDATED);
        assert!(!row.up_to_date);
        assert!(
            hints
                .iter()
                .any(|hint| hint.contains("`xenon upgrade --npu`")),
            "the line names the command: {hints:?}"
        );
    }

    #[test]
    fn a_behind_model_with_no_revision_date_keeps_the_published_date() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-b", Some("2026-12-21")),
            Some("2026-10-01"),
            "rev-a",
            None,
            &mut hints
        );
        assert_eq!(
            row.current, "2026-12-21",
            "the revision date did not arrive"
        );
        assert_eq!(row.latest, "2026-12-21");
        assert_eq!(row.status, OUTDATED);
    }

    #[test]
    fn a_model_with_no_upstream_date_reads_not_published() {
        let mut hints = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-a", None),
            Some("2026-12-05"),
            "rev-a",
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
            &remote("rev-a", Some("2026-10-21")),
            Some("2026-12-05"),
            "rev-a",
            None,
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
            &remote("rev-a", Some("2026-10-21")),
            None,
            "rev-a",
            None,
            &mut hints
        );
        assert_eq!(row.current, NOT_FETCHED);
        assert_eq!(row.status, PARTIAL);
    }
}
