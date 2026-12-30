// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! How current a model folder is against the listing its catalog names.

use std::path::Path;

use super::{checkpoint::selected_checkpoint, hf_api::HfApi};
use crate::{
    config::Config,
    registry::{models::ModelKey, upstream::current}
};

/// How current the files in a folder are, when the listing answers.
///
/// The main model is measured against its own repository and the checkpoint
/// the configuration names. A catalog model is measured against the
/// repository the catalog lists for it: every file the listing publishes has
/// to sit in the folder at the size the listing gives.
///
/// # Arguments
///
/// * `config` — the configuration the flag and the checkpoint come from.
/// * `model` — the model the folder belongs to.
/// * `dir` — the folder that holds the weights.
///
/// # Returns
///
/// `Some("current")`, `Some("changed")`, or `None` when the listing stays
/// silent.
///
/// # Errors
///
/// Returns an error when the check cannot run.
pub fn freshness_for(
    config: &Config,
    model: ModelKey,
    dir: &Path
) -> crate::error::AppResult<Option<String>> {
    if model == ModelKey::Qwen {
        return super::checker::weights_fresh(
            dir,
            config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false),
            &selected_checkpoint(config)
        );
    }
    let catalog = current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return Ok(None);
    };
    let api = HfApi::with_repo(&entry.hf_repo);
    let Ok(table) = api.fetch_tree() else {
        return Ok(None);
    };
    let changed = entry.files.iter().any(|file| {
        let local = dir.join(&file.path).metadata().map_or(0, |m| m.len());
        table
            .iter()
            .find(|remote| remote.path == file.path)
            .map_or(local != file.size, |remote| remote.size != local)
    });
    Ok(Some(
        if changed { "changed" } else { "current" }.to_string()
    ))
}

/// The upstream update date of a model: the `lastModified` stamp the
/// Hugging Face model info endpoint publishes for its repository.
///
/// The catalog names the repository of the model; the endpoint answers
/// the date. A model the catalog does not name, or an endpoint that stays
/// silent, carries no date, and the caller answers that silence instead of
/// inventing a date.
///
/// # Arguments
///
/// * `model` — the model the date is read for.
///
/// # Returns
///
/// The date in short form, as `2026-12-29`, or `None` when no answer
/// arrives.
#[must_use]
pub fn update_date_for(model: ModelKey) -> Option<String> {
    let catalog = current();
    let entry = catalog.model(model.upstream_key())?;
    HfApi::with_repo(&entry.hf_repo)
        .fetch_last_modified()
        .ok()
        .flatten()
}
