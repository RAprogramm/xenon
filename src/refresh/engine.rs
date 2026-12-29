// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The engine scope of an upgrade: image pull, configuration, prune.

use crate::{
    cli::output::{ask_yes_no, info, ok, warn},
    config::{
        Config,
        images::{
            HALOGEN_IMAGE_REPO, image_version, normalize_image, numeric_tag, tag_of,
            version_compare
        },
        loader::rewrite_config_key
    },
    error::{AppError, AppResult},
    refresh::{image::pull_image, prune::prompt_prune_old_images},
    registry::upstream::newer_stable_version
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
    let new_image = upgrade_target(&current_image, image_override.as_deref());
    let changed = engine_changed(&current_image, &new_image);
    if !changed && image_override.is_none() {
        let tag = tag_of(&new_image);
        ok(&format!("Halogen Flash {tag} is up to date."));
        return Ok(());
    }
    confirm_stop(yes)?;
    pull_image(&new_image).await?;
    stop_server_if_running()?;
    config.halogen_image = Some(new_image.clone());
    rewrite_config_key(
        config.configured_source_path()?,
        "HALOGEN_IMAGE",
        &new_image
    )?;
    ok(&upgrade_line(
        numeric_tag(&current_image),
        tag_of(&new_image)
    ));
    prompt_prune_old_images(&new_image, yes).await
}

/// The image reference the upgrade pulls.
///
/// The override names an exact image. A configuration that names a moving
/// tag keeps it: the upgrade pulls the freshest the tag carries, and the
/// tag never turns into a version pin on its own. A numeric tag moves to
/// the newer stable the upstream publishes over it, when the cached
/// upstream answer knows one, and stays otherwise.
///
/// # Arguments
///
/// * `current` — the image the configuration names.
/// * `override_image` — the image the `--image` option names.
#[must_use]
pub fn upgrade_target(current: &str, override_image: Option<&str>) -> String {
    override_image.map_or_else(
        || {
            if numeric_tag(current).is_none() {
                return current.to_string();
            }
            newer_stable_version(current).map_or_else(
                || current.to_string(),
                |tag| format!("{HALOGEN_IMAGE_REPO}:{tag}")
            )
        },
        normalize_image
    )
}

/// The success line of the engine upgrade: it names the versions the engine
/// moved through, the pair when the configuration named a previous numeric
/// tag and the new one alone otherwise.
///
/// # Arguments
///
/// * `old` — the numeric tag the configuration named before the rewrite.
/// * `new` — the tag the upgrade moves to.
fn upgrade_line(old: Option<&str>, new: &str) -> String {
    old.map_or_else(
        || format!("Halogen Flash {new} runs now."),
        |old| format!("Halogen Flash {old} -> {new} runs now.")
    )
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
#[must_use]
pub fn engine_changed(current: &str, new: &str) -> bool {
    let new_tag = tag_of(new);
    if new_tag.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        if current == new {
            return false;
        }
        let current_version = image_version(current).ok();
        return current_version
            .is_none_or(|current_version| version_compare(new_tag, &current_version).is_gt());
    }
    true
}

/// Whether the upgrade may stop the running server.
///
/// The question goes before the pull. An upgrade that has nobody to ask must
/// fail before it downloads anything, not after it has already stopped the
/// server and rewritten the configuration.
///
/// # Errors
///
/// Returns an error when no one can answer the question, or the caller
/// declines.
fn confirm_stop(yes: bool) -> AppResult<()> {
    use crate::server::server_running;
    if !server_running() {
        return Ok(());
    }
    if !yes && !ask_yes_no("Halogen Flash is running. Stop it to upgrade?", true)? {
        return Err(AppError::Generic {
            message: "The upgrade needs the server stopped. Run `xenon stop` first.".to_string()
        });
    }
    Ok(())
}

/// Stop the models that run, so the image can be replaced.
///
/// The caller asked first with [`confirm_stop`]; nothing here asks again.
///
/// # Errors
///
/// Returns an error when the stop fails.
fn stop_server_if_running() -> AppResult<()> {
    use crate::server::{server_running, stop_all_model_containers};
    if !server_running() {
        return Ok(());
    }
    info("Stopping the running models for the update.");
    stop_all_model_containers()?;
    warn("The models stay stopped. Start one with `xenon model use <model>`.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_upgrade_line_names_the_pair_of_versions() {
        assert_eq!(
            upgrade_line(Some("0.23.10"), "0.23.11"),
            "Halogen Flash 0.23.10 -> 0.23.11 runs now."
        );
    }

    #[test]
    fn the_upgrade_line_names_the_new_version_alone() {
        assert_eq!(
            upgrade_line(None, "0.23.11"),
            "Halogen Flash 0.23.11 runs now."
        );
    }

    #[test]
    fn a_numeric_newer_tag_moves_and_the_same_tag_stays() {
        assert!(engine_changed("ghcr.io/x:0.23.10", "ghcr.io/x:0.23.11"));
        assert!(!engine_changed("ghcr.io/x:0.23.11", "ghcr.io/x:0.23.11"));
    }

    #[test]
    fn a_moving_tag_stays_moving_and_never_becomes_a_pin() {
        assert_eq!(upgrade_target("ghcr.io/x:latest", None), "ghcr.io/x:latest");
    }
}
