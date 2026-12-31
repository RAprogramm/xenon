// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The added-model rows of the update table: the models the user added beyond
//! the stock catalog, each named by the repository it came from.

use comfy_table::Color;

use super::{
    npu_rows::silent_remote,
    update::{OUTDATED, model_row, model_update_line}
};
use crate::{
    cli::{
        output::{UpdateRow, warn},
        spinner::{Spinner, checking_stage}
    },
    config::Config,
    error::{AppError, AppResult},
    knowledge::upstream::Step,
    registry::{LocalModel, local::load, on_disk},
    weights::{HfApi, LocalRevision, sizes_agree}
};

/// The added models whose files sit on disk whole, in file order.
///
/// A catalog that cannot be read is named in a warning and answers no added
/// model: the report still lists every other component of the machine.
///
/// # Arguments
///
/// * `config` — the configuration the model folders come from.
pub(super) fn added_models(config: &Config) -> Vec<LocalModel> {
    match load() {
        Ok(models) => on_disk(config, &models),
        Err(error) => {
            warn(&format!(
                "Xenon could not read the added-model catalog: {error}. The added models are not listed."
            ));
            Vec::new()
        }
    }
}

/// Check every added model against the repository it came from, one at a
/// time, in the order the catalog file lists them.
///
/// The row reads like a stock model row: CURRENT carries the date of the
/// revision the machine holds, LATEST the date the upstream publishes for the
/// repository, and CURRENT is never after LATEST. STATUS reads the files the
/// folder holds against the files the repository lists, so the verdict matches
/// what `xenon upgrade --models` can apply. The component cell carries the
/// repository, author and all, so the table names the account that published
/// the model beside the stock catalog; a repository is no stock model key, so
/// the table shows it as it is.
///
/// The guard names the model whose check runs now, and each check ends with
/// its own line naming the repository and its result before the guard names
/// the next model.
///
/// # Arguments
///
/// * `config` — the configuration the model folders come from.
/// * `added` — the added models on disk, in catalog order.
/// * `spin` — the guard that names the model whose check runs now.
/// * `step` — the hook each finished check names its line on.
/// * `action_hints` — collects the update command of every model behind the
///   upstream date.
///
/// # Errors
///
/// Returns an error when a check cannot run.
pub(super) async fn added_model_rows(
    config: &Config,
    added: Vec<LocalModel>,
    spin: &Spinner,
    step: Step<'_>,
    action_hints: &mut Vec<String>
) -> AppResult<Vec<(UpdateRow, Color)>> {
    let mut rows: Vec<(UpdateRow, Color)> = Vec::new();
    for entry in added {
        spin.stage(&checking_stage("the model files", &entry.model.hf_repo));
        let config = config.clone();
        let (remote, repo, local, files_agree) = tokio::task::spawn_blocking(move || {
            let repo = entry.model.hf_repo.clone();
            let remote = HfApi::with_repo(&repo)
                .fetch_info()
                .unwrap_or_else(|_| silent_remote());
            let dir = entry.dir(&config);
            let local = LocalRevision::for_repo(&repo, &dir);
            let files_agree = HfApi::with_repo(&repo)
                .fetch_tree()
                .ok()
                .map(|table| sizes_agree(&entry.model.files, &table, &dir));
            (remote, repo, local, files_agree)
        })
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the model check was interrupted: {error}")
        })?;
        let mut hint = |line: String| action_hints.push(line);
        let (row, color, _) =
            model_row(&repo, &repo, &remote, &local, files_agree, false, &mut hint);
        if row.status == OUTDATED {
            hint(model_update_line(&repo));
        }
        step(&format!(
            "Checked the model files for {repo}: {}.",
            row.status
        ));
        rows.push((row, color));
    }
    Ok(rows)
}
