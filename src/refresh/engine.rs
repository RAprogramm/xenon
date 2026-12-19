// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The engine scope of an upgrade: image pull, configuration, prune.

use crate::{
    cli::output::{ask_yes_no, info, ok, warn},
    config::Config,
    error::{AppError, AppResult}
};

/// Upgrade the engine: pull the image, stop the models, rewrite the
/// configuration, prune the old versions.
///
/// The pull runs while the models still serve: the download costs no
/// downtime, a failed pull leaves the server untouched, and the stop that
/// follows is the only gap.
///
/// # Arguments
///
/// * `config` — the loaded configuration; the image key is rewritten here.
/// * `image_override` — a specific image tag to pull.
/// * `yes` — apply without the questions.
///
/// # Errors
///
/// Returns an error when the image cannot be pulled or the configuration
/// cannot be written.
pub async fn upgrade_engine(
    config: &mut Config,
    image_override: Option<String>,
    yes: bool
) -> AppResult<()> {
    let current_image = config
        .halogen_image
        .clone()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   config.source_path.as_ref().map_or_else(
                || "unknown".to_string(),
                |source| source.display().to_string()
            ),
            reason: "HALOGEN_IMAGE not set".to_string()
        })?;

    let new_image = image_override.as_deref().map_or_else(
        || current_image.clone(),
        crate::config::images::normalize_image
    );

    let changed = engine_changed(&current_image, &new_image);

    if !changed && image_override.is_none() {
        let tag = crate::config::images::tag_of(&new_image);
        ok(&format!("Halogen Flash {tag} is up to date."));
        return Ok(());
    }

    crate::refresh::image::pull_image(&new_image).await?;

    stop_server_if_running(yes)?;

    config.halogen_image = Some(new_image.clone());
    crate::config::loader::rewrite_config_key(
        config.configured_source_path()?,
        "HALOGEN_IMAGE",
        &new_image
    )?;

    let tag = crate::config::images::tag_of(&new_image);
    ok(&format!("Halogen Flash {tag} runs now."));
    crate::refresh::prune::prompt_prune_old_images(&new_image, yes).await
}

/// Whether the engine image needs a pull.
///
/// A numeric tag is compared with the version that runs. A moving tag, such
/// as `latest`, always pulls: podman skips the download when the layers are
/// the ones on disk already.
///
/// # Arguments
///
/// * `current` — the image the configuration names.
/// * `new` — the image the upgrade moves to.
///
/// # Returns
///
/// `true` when the pull is due.
fn engine_changed(current: &str, new: &str) -> bool {
    let new_tag = crate::config::images::tag_of(new);
    if new_tag.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        if current == new {
            return false;
        }
        let current_version = crate::config::images::image_version(current).ok();
        return current_version.is_none_or(|current_version| {
            crate::config::images::version_compare(new_tag, &current_version).is_gt()
        });
    }

    true
}

/// Stop the models that run, so the image can be replaced.
///
/// # Errors
///
/// Returns an error when the operation fails or the caller declines.
fn stop_server_if_running(yes: bool) -> AppResult<()> {
    use crate::server::{server_running, stop_all_model_containers};

    if !server_running() {
        return Ok(());
    }

    if !yes && !ask_yes_no("Halogen Flash is running. Stop it to upgrade?", true)? {
        return Err(AppError::Generic {
            message: "The upgrade needs the server stopped. Run `xenon stop` first.".to_string()
        });
    }

    info("Stopping the running models for the update.");
    stop_all_model_containers()?;
    warn("The models stay stopped. Start one with `xenon model use`.");
    Ok(())
}
