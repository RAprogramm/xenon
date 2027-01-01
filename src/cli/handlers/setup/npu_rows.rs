// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The NPU rows of the update table: the disk check and the upstream date of
//! the NPU models the configuration names.

use std::{path::PathBuf, sync::Arc};

use comfy_table::Color;

use super::update::checked;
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
/// The answer of a name the manifest of the configured image holds no entry
/// for.
const ABSENT: &str = "not in the manifest";
/// The answer of a model the upstream publishes no date for.
const NOT_PUBLISHED: &str = "not published";
/// The answer of a model the machine holds no files for.
const NOT_FETCHED: &str = "not fetched";

/// The facts one NPU model check gathers: its disk state, the upstream info,
/// the day the folder's files landed, and the day of the revision the
/// manifest pins.
type NpuFacts = (
    Option<ModelCheckResult>,
    RemoteInfo,
    Option<String>,
    Option<String>
);

/// One NPU model check paired with the position it fills: the work runs on
/// its own blocking task and answers the facts the position holds.
type NpuCheck = Box<dyn FnOnce() -> NpuFacts + Send>;

/// The row of an NPU model the configuration names, with its disk state.
///
/// CURRENT carries the date of the revision the manifest pins for the model —
/// the revision the fetched files were verified against — and LATEST the
/// update date the upstream publishes for the model's repository, so CURRENT
/// is never after LATEST. A model whose folder holds the pinned files reads
/// `up to date`: the manifest this row reads ships in the image the machine
/// holds, so a revision the upstream publishes past the pin is a fact about
/// the upstream and nothing this row can apply. An NPU model updates only
/// when an available image changes the pin, and then the folder no longer
/// holds the pinned files, which reads `partial` until the fetch brings them.
/// STATUS reads the table's comparison vocabulary, with `not published` when
/// the upstream stayed silent and holds no date to compare against. A model
/// the machine holds no files for states `not fetched` in CURRENT. A name the
/// manifest does not carry keeps the row and states `not in the manifest` in
/// every cell instead of disappearing from the report. A manifest that
/// cannot be read is named in a warning, and the rows carry the rest. Every
/// model runs its disk check and its upstream date as one task with a bound
/// on the number in flight: the rows come back in the order the configuration
/// names them whatever order the checks land in, and the guard names a model
/// the run still waits for as the others land.
///
/// # Arguments
///
/// * `config` — the configuration the named models come from.
/// * `spin` — the guard that names the model whose check runs now.
/// * `step` — the hook each finished model names its line on.
/// * `ids` — the model ids the configuration names.
/// * `action_hints` — collects the fetch command of every incomplete model.
pub(super) async fn npu_model_rows(
    config: &Config,
    spin: &Spinner,
    step: Step<'_>,
    ids: &[String],
    action_hints: &mut Vec<String>,
    notes: &mut Vec<String>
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
    checked_with_dates(manifest, ids, npu_dir(), spin, step, action_hints, notes).await
}

/// Check each named NPU model against the manifest and fetch its upstream
/// date, with a bound on the number of checks in flight. The rows come back
/// in the order the ids name them whatever order the checks land in, and the
/// guard names a model the run still waits for as the others land. A check
/// the runtime interrupts names a warning and leaves the NPU models
/// unlisted.
///
/// A model the manifest names no repository for, or an endpoint that stays
/// silent, carries no date.
///
/// # Arguments
///
/// * `manifest` — the manifest the files are checked against.
/// * `ids` — the model ids the configuration names.
/// * `npu_root` — the folder the model files sit in.
/// * `spin` — the guard that names a model the run still waits for.
/// * `step` — the hook each finished model names its line on.
/// * `action_hints` — collects the fetch command of every incomplete model.
async fn checked_with_dates(
    manifest: NpuManifest,
    ids: &[String],
    npu_root: PathBuf,
    spin: &Spinner,
    step: Step<'_>,
    action_hints: &mut Vec<String>,
    notes: &mut Vec<String>
) -> Vec<(UpdateRow, Color)> {
    let manifest = Arc::new(manifest);
    let dir = Arc::new(npu_root);
    let checks: Vec<(usize, NpuCheck)> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let manifest = Arc::clone(&manifest);
            let dir = Arc::clone(&dir);
            let task_id = id.clone();
            (
                index,
                Box::new(move || {
                    let result = manifest.check_model(&task_id, &dir);
                    let repo = manifest
                        .models
                        .get(&task_id)
                        .map_or_else(String::new, |model| model.repo.clone());
                    let revision = manifest
                        .models
                        .get(&task_id)
                        .map_or_else(String::new, |model| model.revision.clone());
                    let remote = if repo.is_empty() {
                        silent_remote()
                    } else {
                        HfApi::with_repo(&repo)
                            .fetch_info()
                            .unwrap_or_else(|_| silent_remote())
                    };
                    let local = folder_date(&dir.join(&task_id));
                    let revision_date = if repo.is_empty() || revision.is_empty() {
                        None
                    } else {
                        revision_date_for(&repo, &revision)
                    };
                    (result, remote, local, revision_date)
                }) as NpuCheck
            )
        })
        .collect();
    let mut pending: Vec<usize> = (0..ids.len()).collect();
    if let Some(first) = pending.first().copied() {
        spin.stage(&checking_stage("the NPU model files", &ids[first]));
    }
    match checked(checks, |index, (result, remote, local, revision_date)| {
        let id = &ids[index];
        let (row, color) = npu_row(
            id,
            result,
            &remote,
            local.as_deref(),
            revision_date.as_deref(),
            action_hints,
            notes
        );
        step(&format!(
            "Checked the NPU model files for {id}: {}.",
            row.status
        ));
        pending.retain(|pending_index| *pending_index != index);
        if let Some(next) = pending.first().copied() {
            spin.stage(&checking_stage("the NPU model files", &ids[next]));
        }
        (row, color)
    })
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            warn(&format!(
                "The NPU model checks were interrupted: {error}. The NPU models are not listed."
            ));
            Vec::new()
        }
    }
}

/// The answer of an endpoint that stays silent: no SHA and no date.
pub(super) const fn silent_remote() -> RemoteInfo {
    RemoteInfo {
        sha:           String::new(),
        last_modified: None
    }
}

/// The row of one NPU model, built from its disk check, the remote facts,
/// and the date of the revision the manifest pins.
///
/// A name the manifest does not carry reads `not in the manifest` in every
/// cell. A model whose files are whole reads `up to date`: the row states
/// what the manifest pins and not where the repository head sits, so a
/// revision the upstream publishes past the pin reads no update and carries
/// no line. A model whose fetch runs short — the folder no longer holds the
/// pinned files, which is what a pin an available image changed reads —
/// reads `partial` and carries the fetch command. CURRENT is never after
/// LATEST: a whole model's pinned revision date and a partial model's folder
/// date are both bounded by the published date, clamping to it with a warning
/// when they run past, and when a date does not arrive the cell carries the
/// published date with a warning instead.
fn npu_row(
    id: &str,
    result: Option<ModelCheckResult>,
    remote: &RemoteInfo,
    fetched_on: Option<&str>,
    revision_date: Option<&str>,
    action_hints: &mut Vec<String>,
    notes: &mut Vec<String>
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
            let current = match revision_date {
                Some(date) if !date.is_empty() && date <= latest.as_str() => date.to_string(),
                Some(date) if !date.is_empty() => {
                    notes.push(format!(
                        "`{id}` states a revision date after the published date; the published date is shown."
                    ));
                    latest.clone()
                }
                _ => {
                    notes.push(format!(
                        "The date of the revision `{id}` holds did not arrive; the published date is shown."
                    ));
                    latest.clone()
                }
            };
            (
                UpdateRow {
                    component: id.to_string(),
                    current,
                    latest,
                    status: String::from(UP_TO_DATE),
                    up_to_date: true
                },
                Color::Green
            )
        }
        Some(_) => {
            action_hints.push(format!(
                "`{id}` is partial. Run `xenon upgrade --npu` to fetch."
            ));
            let published = remote.last_modified.clone();
            let current = match (fetched_on, published.as_deref()) {
                (Some(date), Some(latest)) if date > latest => {
                    notes.push(format!(
                        "`{id}` states a folder date after the published date; the published date is shown."
                    ));
                    latest.to_string()
                }
                (Some(date), _) => date.to_string(),
                (None, _) => String::from(NOT_FETCHED)
            };
            let latest = published.unwrap_or_else(|| String::from(NOT_PUBLISHED));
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
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            None,
            &remote("", None),
            None,
            None,
            &mut hints,
            &mut notes
        );
        assert_eq!(row.current, ABSENT);
        assert_eq!(row.latest, ABSENT);
        assert_eq!(row.status, ABSENT);
        assert!(hints.is_empty(), "an absent model needs no line: {hints:?}");
        assert!(notes.is_empty(), "an absent model needs no note: {notes:?}");
    }

    #[test]
    fn a_whole_model_reads_up_to_date_with_the_date_of_the_pinned_revision() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, color) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-a", Some("2026-10-21")),
            Some("2026-12-05"),
            Some("2026-10-21"),
            &mut hints,
            &mut notes
        );
        assert_eq!(row.current, "2026-10-21");
        assert_eq!(row.latest, "2026-10-21");
        assert_eq!(row.status, UP_TO_DATE);
        assert_eq!(color, Color::Green);
        assert!(hints.is_empty(), "no finding, no line: {hints:?}");
        assert!(notes.is_empty(), "no note: {notes:?}");
    }

    #[test]
    fn a_head_that_moved_past_the_pin_reads_informational_and_contradicts_no_cell() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, color) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-b", Some("2026-10-22")),
            Some("2026-10-01"),
            Some("2026-10-22"),
            &mut hints,
            &mut notes
        );
        assert_eq!(row.status, UP_TO_DATE, "the folder holds the pinned files");
        assert!(
            row.up_to_date,
            "a moved head is no update for this row to apply"
        );
        assert_eq!(color, Color::Green);
        assert_eq!(
            row.current, row.latest,
            "the two date columns and the status agree"
        );
        assert!(hints.is_empty(), "a moved head carries no line: {hints:?}");
    }

    #[test]
    fn a_head_that_moved_with_an_older_pin_keeps_current_before_latest() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-b", Some("2026-12-21")),
            Some("2026-10-01"),
            Some("2026-10-01"),
            &mut hints,
            &mut notes
        );
        assert_eq!(row.status, UP_TO_DATE);
        assert_eq!(row.current, "2026-10-01", "the date of the pinned revision");
        assert_eq!(row.latest, "2026-12-21");
        assert!(hints.is_empty(), "a moved head carries no line: {hints:?}");
    }

    #[test]
    fn a_whole_model_with_no_revision_date_keeps_the_published_date_and_no_action_hint() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-b", Some("2026-12-21")),
            Some("2026-10-01"),
            None,
            &mut hints,
            &mut notes
        );
        assert_eq!(
            row.current, "2026-12-21",
            "the revision date did not arrive"
        );
        assert_eq!(row.latest, "2026-12-21");
        assert_eq!(row.status, UP_TO_DATE);
        assert!(row.up_to_date);
        assert!(
            hints.is_empty(),
            "a missing revision date is a note, not an action hint: {hints:?}"
        );
        assert_eq!(notes.len(), 1, "the fallback note is recorded: {notes:?}");
    }

    #[test]
    fn a_revision_date_after_the_published_date_clamps_to_latest() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-a", Some("2026-12-21")),
            Some("2026-10-01"),
            Some("2026-12-25"),
            &mut hints,
            &mut notes
        );
        assert_eq!(row.current, "2026-12-21", "current is never after latest");
        assert_eq!(row.latest, "2026-12-21");
        assert_eq!(row.status, UP_TO_DATE);
        assert_eq!(hints, [] as [String; 0]);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn a_pin_the_folder_no_longer_holds_reads_an_update_to_fetch() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, color) = npu_row(
            "model",
            Some(check(1, 1)),
            &remote("rev-b", Some("2026-12-21")),
            Some("2026-10-01"),
            Some("2026-12-21"),
            &mut hints,
            &mut notes
        );
        assert_eq!(row.status, PARTIAL);
        assert_eq!(color, Color::Yellow);
        assert!(
            !row.up_to_date,
            "a pin the image changed is an update to apply"
        );
        assert!(
            hints
                .iter()
                .any(|hint| hint.contains("`xenon upgrade --npu`")),
            "the line names the command: {hints:?}"
        );
    }

    #[test]
    fn a_model_with_no_upstream_date_reads_not_published() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(0, 0)),
            &remote("rev-a", None),
            Some("2026-12-05"),
            None,
            &mut hints,
            &mut notes
        );
        assert_eq!(row.latest, NOT_PUBLISHED);
        assert_eq!(row.status, NOT_PUBLISHED);
    }

    #[test]
    fn a_short_fetch_reads_partial_and_carries_the_fetch_line() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(2, 0)),
            &remote("rev-a", Some("2026-10-21")),
            Some("2026-12-05"),
            None,
            &mut hints,
            &mut notes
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

    /// A partial model's folder date never runs past the published date, so a
    /// folder touched after the pin reads the published date in CURRENT.
    #[test]
    fn a_partial_row_bounds_its_folder_date_to_latest() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(1, 0)),
            &remote("rev-a", Some("2026-10-21")),
            Some("2026-12-05"),
            None,
            &mut hints,
            &mut notes
        );
        assert_eq!(row.status, PARTIAL);
        assert_eq!(row.current, "2026-10-21", "CURRENT never runs past LATEST");
        assert_eq!(row.latest, "2026-10-21");
        assert_eq!(notes.len(), 1, "the clamp is recorded: {notes:?}");
    }

    #[test]
    fn a_model_with_no_local_files_reads_not_fetched() {
        let mut hints = Vec::new();
        let mut notes = Vec::new();
        let (row, _) = npu_row(
            "model",
            Some(check(3, 0)),
            &remote("rev-a", Some("2026-10-21")),
            None,
            None,
            &mut hints,
            &mut notes
        );
        assert_eq!(row.current, NOT_FETCHED);
        assert_eq!(row.status, PARTIAL);
    }
}
