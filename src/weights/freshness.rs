// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! How current a model folder is against the listing its catalog names, the
//! date the folder's own files carry, and the update date a repository
//! publishes.

use std::{
    fs::{metadata, read_dir},
    path::Path,
    time::{SystemTime, UNIX_EPOCH}
};

use super::{checkpoint::selected_checkpoint, hf_api::HfApi};
use crate::{
    config::Config,
    registry::{models::ModelKey, upstream::current},
    time::short_date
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
    repo_update_date(&entry.hf_repo)
}

/// The upstream update date of one Hugging Face repository: the
/// `lastModified` stamp the model info endpoint publishes for it.
///
/// The endpoint answers the date of the repository's newest commit. A
/// repository that stays silent carries no date, and the caller answers
/// that silence instead of inventing a date.
///
/// # Arguments
///
/// * `repo` — the repository on Hugging Face.
///
/// # Returns
///
/// The date in short form, as `2026-12-29`, or `None` when no answer
/// arrives.
#[must_use]
pub fn repo_update_date(repo: &str) -> Option<String> {
    HfApi::with_repo(repo).fetch_last_modified().ok().flatten()
}

/// The date the files of a folder carry: the newest modification time among
/// them, as the short date.
///
/// A folder states no version and no date of its own; the files it holds
/// state when they were written. The newest of those times is the day the
/// folder last changed — the day the model was fetched or updated. A folder
/// that holds no file answers the folder's own modification time; a folder
/// that cannot be read answers no date.
///
/// # Arguments
///
/// * `dir` — the folder whose files state the date.
///
/// # Returns
///
/// The date in short form, as `2026-12-29`, or `None` when the folder names
/// no moment.
#[must_use]
pub fn folder_date(dir: &Path) -> Option<String> {
    let mut newest: Option<SystemTime> = None;
    newest_mtime(dir, &mut newest);
    let newest = newest.or_else(|| metadata(dir).ok().and_then(|meta| meta.modified().ok()))?;
    let secs = newest.duration_since(UNIX_EPOCH).ok()?.as_secs();
    short_date(secs)
}

/// Track the newest modification time inside a directory tree.
fn newest_mtime(dir: &Path, newest: &mut Option<SystemTime>) {
    let Ok(entries) = read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            newest_mtime(&entry.path(), newest);
        } else if let Ok(mtime) = meta.modified()
            && newest.is_none_or(|current| mtime > current)
        {
            *newest = Some(mtime);
        }
    }
}
