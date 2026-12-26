// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Taking a model off the machine: the weights folder goes and the record
//! that points at it is dropped.

use std::fs::remove_dir_all;

use crate::{
    cli::output::{ask_yes_no, info, ok, warn},
    config::Config,
    error::{AppError, AppResult},
    integrations::opencode::sync_opencode_config,
    models::commands::dry_run::describe_remove,
    registry::{
        dir_size_human,
        local::{load, save},
        model_dir, model_size_human,
        models::ModelKey,
        running_added_model
    },
    server::container_running
};

/// Remove an added model: drop the record and delete the weights folder.
///
/// Under `--dry-run` the description prints and nothing is deleted; the record
/// stays in the catalog, and the command asks nothing either, because there is
/// nothing to confirm.
///
/// # Errors
///
/// Returns an error when the model runs, the weights folder cannot be
/// removed, or the catalog cannot be saved.
pub async fn remove_local_model(
    config: &Config,
    entry: &crate::registry::LocalModel,
    yes: bool,
    dry_run: bool
) -> AppResult<()> {
    if running_added_model().is_some_and(|(key, _, _)| key == entry.model.key) {
        return Err(AppError::Generic {
            message: format!(
                "{} runs. Stop it first with `xenon stop`.",
                entry.model.label
            )
        });
    }
    let dir = entry.dir(config);
    let size = if dir.exists() {
        dir_size_human(&dir)
    } else {
        "—".to_string()
    };
    if dry_run {
        describe_remove(&entry.model.label, &entry.model.key, &dir, &size, true);
        return Ok(());
    }
    if !yes {
        warn(&format!(
            "This will delete {label} ({size}) from: {from}, and drop the record.",
            label = entry.model.label,
            from = dir.display()
        ));
        warn("The model cannot run until added again.");
        if !ask_yes_no("Confirm deletion?", false)? {
            info("Cancelled.");
            return Ok(());
        }
    }
    if dir.exists() {
        remove_dir_all(&dir)?;
    }
    let mut catalog = load()?;
    catalog.retain(|kept| kept.model.key != entry.model.key);
    save(&catalog)?;
    ok(&format!(
        "Deleted {label} ({size}) from {from}",
        label = entry.model.label,
        from = dir.display()
    ));
    Ok(())
}

/// Remove a model (delete weights, cleanup).
///
/// Under `--dry-run` the description prints and nothing is deleted; the files
/// stay on disk, and the command asks nothing either, because there is nothing
/// to confirm.
///
/// # Errors
///
/// Returns an error when the model runs, the weights directory cannot be
/// removed, or the question cannot be answered.
pub async fn remove_model(
    config: &Config,
    model: ModelKey,
    yes: bool,
    dry_run: bool
) -> AppResult<()> {
    let registry = crate::registry::ModelRegistry::from_key(model);
    let dir = model_dir(model, config);
    if !dir.exists() {
        warn(&format!(
            "{} not installed at {}",
            registry.label,
            dir.display()
        ));
        return Ok(());
    }
    if container_running(&registry.container) {
        return Err(AppError::Generic {
            message: format!(
                "{} is running. Stop it first with `xenon stop`.",
                registry.label
            )
        });
    }
    let size = model_size_human(&model, config);
    if dry_run {
        describe_remove(
            &registry.label.to_string(),
            model.as_str(),
            &dir,
            &size,
            false
        );
        return Ok(());
    }
    if !yes {
        warn(&format!(
            "This will delete {label} ({size}) from: {from}",
            label = registry.label,
            from = dir.display()
        ));
        warn("The model cannot run until downloaded again.");
        if !ask_yes_no("Confirm deletion?", false)? {
            info("Cancelled.");
            return Ok(());
        }
    }
    remove_dir_all(&dir)?;
    if let Err(error) = sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Remove,
        Some(&model.to_string())
    ) {
        warn(&format!("The OpenCode settings were not updated: {error}"));
    }
    ok(&format!(
        "Deleted {label} ({size}) from {from}",
        label = registry.label,
        from = dir.display()
    ));
    Ok(())
}
