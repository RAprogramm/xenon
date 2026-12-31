// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The added-model rows of the update table: the models the user added beyond
//! the stock catalog, each named by the repository it came from.

use std::sync::Arc;

use comfy_table::Color;

use super::{
    npu_rows::silent_remote,
    update::{ModelCheck, OUTDATED, checked, model_row, model_update_line}
};
use crate::{
    cli::{
        output::{UpdateRow, warn},
        spinner::{Spinner, checking_stage}
    },
    config::Config,
    error::AppResult,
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

/// Check every added model against the repository it came from with a
/// bounded number of checks in flight: a check that stalls on a network
/// timeout never keeps the checks behind it waiting. The checks start in the
/// order the catalog file lists them, and the rows come back in that order.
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
/// The guard names a model whose check is in flight, and each check ends with
/// its own line naming the repository and its result as the result arrives.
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
    let config = Arc::new(config.clone());
    let names: Vec<String> = added
        .iter()
        .map(|entry| entry.model.hf_repo.clone())
        .collect();
    let mut pending: Vec<usize> = (0..names.len()).collect();
    if let Some(first) = pending.first().copied() {
        spin.stage(&checking_stage("the model files", &names[first]));
    }
    let checks: Vec<(usize, ModelCheck)> = added
        .into_iter()
        .enumerate()
        .map(|(index, entry)| {
            let config = Arc::clone(&config);
            (
                index,
                Box::new(move || {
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
                    let mut hints = Vec::new();
                    let mut hint = |line: String| hints.push(line);
                    let (row, color, _) =
                        model_row(&repo, &repo, &remote, &local, files_agree, false, &mut hint);
                    if row.status == OUTDATED {
                        hint(model_update_line(&repo));
                    }
                    (row, color, hints)
                }) as ModelCheck
            )
        })
        .collect();
    checked(checks, |index, (row, color, hints)| {
        action_hints.extend(hints);
        pending.retain(|pending_index| *pending_index != index);
        if let Some(next) = pending.first().copied() {
            spin.stage(&checking_stage("the model files", &names[next]));
        }
        step(&format!(
            "Checked the model files for {}: {}.",
            names[index], row.status
        ));
        (row, color)
    })
    .await
}
