// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Putting a model on disk: the download of the weights and the image, and
//! the size that download takes.

use std::fs::create_dir_all;

use crate::{
    cli::output::{ask_yes_no, info, ok},
    config::Config,
    error::{AppError, AppResult},
    models::commands::dry_run::describe_install,
    refresh::image::pull_image,
    registry::{model_dir, model_state, models::ModelKey, upstream::current},
    size::gib_of,
    weights::{
        download_repo, download_weights, gibibytes_f64, hf_download_excludes, progress::reporter,
        report_download, selected_checkpoint
    }
};

/// Install a model (download weights, pull image).
///
/// Under `--dry-run` the description prints and nothing is created, pulled, or
/// downloaded; the command asks nothing either, because there is nothing to
/// confirm.
///
/// # Errors
///
/// Returns an error when the weights directory cannot be created, the
/// container image cannot be pulled, or the weights cannot be downloaded.
pub async fn install_model(
    config: &Config,
    model: ModelKey,
    yes: bool,
    dry_run: bool
) -> AppResult<()> {
    let registry = crate::registry::ModelRegistry::from_key(model);
    let dir = model_dir(model, config);
    let complete = model_state(model, config) == crate::registry::ModelState::Complete;
    if dry_run {
        let download = (!complete).then(|| estimate_download_size(model, config));
        describe_install(
            &model.display_label(),
            model.as_str(),
            &dir,
            download.as_deref(),
            registry.image.as_deref()
        );
        return Ok(());
    }
    if complete {
        ok(&format!(
            "{} already installed at {}",
            model.display_label(),
            dir.display()
        ));
        return Ok(());
    }
    if !yes {
        info(&format!(
            "Install {} ({})?",
            model.display_label(),
            estimate_download_size(model, config)
        ));
        if !ask_yes_no("Proceed?", true)? {
            return Ok(());
        }
    }
    if registry.create_dir {
        create_dir_all(&dir)?;
        info(&format!("Created directory: {}", dir.display()));
    }
    if let Some(image) = registry.image {
        pull_image(&image).await?;
    }
    if model == ModelKey::Qwen {
        info("Downloading the model files...");
        let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = selected_checkpoint(config);
        let progress = Some(reporter(&checkpoint));
        report_download(
            "model files",
            download_weights(
                &dir,
                config.halogen_image.as_deref(),
                vision,
                &checkpoint,
                progress
            )
            .await?
        )?;
    } else {
        let entry = current()
            .model(model.upstream_key())
            .cloned()
            .ok_or_else(|| AppError::Generic {
                message: format!(
                    "xenon can't download {}: the catalog has no entry for it. Run xenon update and try again.",
                    model.display_label()
                )
            })?;
        info("Downloading the model files...");
        let progress = Some(reporter(
            entry.checkpoint.as_deref().unwrap_or(model.as_str())
        ));
        report_download(
            "model files",
            download_repo(
                &dir,
                &entry.hf_repo,
                &entry.files,
                config.halogen_image.as_deref(),
                progress
            )
            .await?
        )?;
    }
    ok(&format!("{} is installed.", model.display_label()));
    Ok(())
}

/// Install one added model: download the weights its catalog entry lists.
///
/// Under `--dry-run` the description prints and nothing is created, pulled, or
/// downloaded; the command asks nothing either, because there is nothing to
/// confirm.
///
/// # Errors
///
/// Returns an error when the weights directory cannot be created, the
/// image cannot be pulled, or the weights cannot be downloaded.
pub async fn install_local_model(
    config: &Config,
    entry: &crate::registry::LocalModel,
    yes: bool,
    dry_run: bool
) -> AppResult<()> {
    let dir = entry.dir(config);
    let downloaded = entry.is_downloaded(config);
    if dry_run {
        let size = (!downloaded).then(|| format!("~{}", gib_of(entry.model.total_bytes())));
        describe_install(
            &entry.model.label,
            &entry.model.key,
            &dir,
            size.as_deref(),
            config.halogen_image.as_deref()
        );
        return Ok(());
    }
    if downloaded {
        ok(&format!(
            "{} already installed at {}",
            entry.model.label,
            dir.display()
        ));
        return Ok(());
    }
    if !yes {
        info(&format!(
            "Install {} (~{} GiB)?",
            entry.model.label,
            crate::registry::gibibytes(entry.model.total_bytes())
        ));
        if !ask_yes_no("Proceed?", true)? {
            return Ok(());
        }
    }
    create_dir_all(&dir)?;
    if let Some(image) = config.halogen_image.as_deref() {
        pull_image(image).await?;
    }
    info("Downloading the model files...");
    let progress = Some(reporter(
        entry
            .model
            .checkpoint
            .as_deref()
            .unwrap_or(entry.model.label.as_str())
    ));
    report_download(
        "model files",
        download_repo(
            &dir,
            &entry.model.hf_repo,
            &entry.model.files,
            config.halogen_image.as_deref(),
            progress
        )
        .await?
    )?;
    ok(&format!("{} is installed.", entry.model.label));
    Ok(())
}

/// The download size a model needs.
///
/// The registry cache that `xenon update` fills comes first. The main model's
/// catalog entry lists every checkpoint the repository carries, so its
/// estimate sums the files the selected checkpoint actually reads. When the
/// catalog carries no entry the answer says so instead of guessing.
///
/// # Arguments
///
/// * `model` — the model the size is estimated for.
/// * `config` — the configuration the checkpoint choice comes from.
///
/// # Returns
///
/// The size in gibibytes, as text, or `—` when the catalog cannot answer.
#[must_use]
pub fn estimate_download_size(model: ModelKey, config: &Config) -> String {
    let catalog = current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return "—".to_string();
    };
    let bytes = if model == ModelKey::Qwen {
        let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = selected_checkpoint(config);
        let excludes = hf_download_excludes(vision, &checkpoint);
        entry
            .files
            .iter()
            .filter(|file| !excludes.contains(&file.path))
            .map(|file| file.size)
            .sum()
    } else {
        entry.total_bytes()
    };
    let gib = gibibytes_f64(bytes);
    if gib <= 0.0 {
        return "—".to_string();
    }
    format!("{gib:.0} GiB")
}
