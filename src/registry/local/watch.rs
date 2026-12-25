// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The accounts xenon watches: a model reaches the machine because an account
//! published it, not because a xenon release named it.
//!
//! `peonist-ai` is watched out of the box. `WATCHED_AUTHORS` names more — the
//! account of every community the machine runs — and each of them is read on
//! an upgrade, so a checkpoint published after this build joins the catalog
//! on its own. The accelerator sidecars carry no `.hgn` checkpoint, so the
//! reading never mistakes one for a model of the graphics processor.

use crate::{
    config::Config,
    error::AppResult,
    registry::{
        local::{LocalModel, load, parse_source, save, scan},
        models::ModelKey
    }
};

/// The account the catalog watches without being told.
pub const DEFAULT_AUTHORS: &str = "peonist-ai";

/// The setting that names the watched accounts.
const WATCHED_KEY: &str = "WATCHED_AUTHORS";

/// The accounts the catalog reads, in the order the setting names them.
#[must_use]
pub fn watched(config: &Config) -> Vec<String> {
    split_authors(&config.resolved_string(WATCHED_KEY, WATCHED_KEY, DEFAULT_AUTHORS))
}

/// The accounts a setting value names: an empty entry carries no account and
/// is dropped, so a trailing comma reads as the user wrote it.
fn split_authors(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|author| !author.is_empty())
        .map(str::to_string)
        .collect()
}

/// Read the watched accounts and put every model they publish into the catalog.
///
/// A repository the stock catalog or the catalog already holds is skipped, so
/// an account is read as often as an upgrade runs and only what is new joins.
/// The machine keeps one answer for one model: the entry names the repository,
/// the checkpoint the engine loads, and the files the download walks.
///
/// # Arguments
///
/// * `config` — the loaded configuration; the setting names the accounts.
///
/// # Returns
///
/// The number of models the catalog gained.
///
/// # Errors
///
/// Returns an error when a source cannot be read or the catalog cannot be
/// saved.
pub async fn discover(config: &Config) -> AppResult<usize> {
    let stock: Vec<String> = crate::registry::MODEL_KEYS
        .iter()
        .filter_map(ModelKey::source_repo)
        .collect();
    let mut catalog: Vec<LocalModel> = load()?;
    let mut added = 0usize;
    for author in watched(config) {
        let source = parse_source(&author)?;
        for model in scan(&source).await? {
            let held = stock.iter().any(|repo| *repo == model.model.hf_repo)
                || catalog
                    .iter()
                    .any(|entry| entry.model.hf_repo == model.model.hf_repo);
            if held {
                continue;
            }
            catalog.push(model);
            added += 1;
        }
    }
    if added > 0 {
        save(&catalog)?;
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_reads_every_account_and_drops_the_empty_ones() {
        assert_eq!(
            split_authors("peonist-ai, ukisai ,"),
            vec!["peonist-ai".to_string(), "ukisai".to_string()]
        );
        assert_eq!(split_authors(""), Vec::<String>::new());
        assert_eq!(split_authors("  "), Vec::<String>::new());
    }

    #[test]
    fn the_default_watch_names_the_upstream_account() {
        assert_eq!(DEFAULT_AUTHORS, "peonist-ai");
    }
}
