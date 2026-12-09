// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Refresh/Update flow — post-git pull: image pull, quant switch, weights
//! recheck, prune.

pub mod api_key;
pub mod image;
pub mod prune;
pub mod quant_switch;
pub mod weights_recheck;

use crate::{
    config::Config,
    error::{AppError, AppResult}
};

/// Refresh options.
#[derive(Debug, Clone, Default)]
pub struct RefreshOptions {
    pub image_override: Option<String>,
    pub verify:         bool
}

/// Run the full refresh flow.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn run_refresh(config: &mut Config, options: RefreshOptions) -> AppResult<()> {
    use crate::cli::output::ok;

    let colors = crate::cli::output::scheme();
    println!("{}", colors.colorize("bold", "Refresh"));

    stop_server_if_running()?;

    let current_image = config
        .halogen_image
        .as_ref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   config
                .source_path
                .as_ref()
                .map_or_default(|source| source.display().to_string()),
            reason: "HALOGEN_IMAGE not set".to_string()
        })?;

    let image_override = options.image_override.clone();
    let new_image = image_override.clone().map_or_else(
        || current_image.clone(),
        |override_image| crate::config::images::normalize_image(&override_image)
    );

    let version_changed = check_version_change(current_image, &new_image);

    if version_changed || image_override.is_some() {
        image::pull_image(&new_image).await?;
        config.halogen_image = Some(new_image.clone());
        crate::config::loader::rewrite_config_key(
            config
                .source_path
                .as_ref()
                .ok_or_else(|| AppError::ConfigInvalid {
                    path:   "unknown".to_string(),
                    reason: "the configuration has no source path".to_string()
                })?,
            "HALOGEN_IMAGE",
            &new_image,
            None
        )?;
    }

    quant_switch::prompt_quant_switch(config, &new_image).await?;

    api_key::prompt_api_key_if_missing(config)?;

    weights_recheck::recheck_weights(config, options.verify).await?;

    prune::prompt_prune_old_images(&new_image).await?;

    ok("The refresh is done.");
    Ok(())
}

/// Stop the models that run, so the image can be replaced.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn stop_server_if_running() -> AppResult<()> {
    use crate::{
        cli::output::ask_yes_no,
        server::{server_running, stop_model}
    };

    if !server_running() {
        return Ok(());
    }

    if !ask_yes_no("Halogen Flash is running. Stop it to update?", true)? {
        return Err(AppError::Generic {
            message: "Refresh needs the server stopped. Run `hfs stop` first.".to_string()
        });
    }

    for key in crate::registry::MODEL_KEYS {
        if crate::server::container_running(key.container_name()) {
            stop_model(key.container_name())?;
        }
    }

    Ok(())
}

/// Whether the image the refresh moves to differs from the one that runs.
///
/// # Arguments
///
/// * `current` — the image the configuration names.
/// * `new` — the image the refresh moves to.
///
/// # Returns
///
/// `true` when the images differ.
fn check_version_change(current: &str, new: &str) -> bool {
    if current == new {
        return false;
    }

    let current_v = crate::config::images::image_version(current).ok();
    let new_v = crate::config::images::image_version(new).ok();

    if let (Some(cv), Some(nv)) = (current_v, new_v)
        && crate::config::images::version_compare(&nv, &cv) > 0
    {
        return true;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_refresh_options_default() {
        let opts = RefreshOptions::default();
        assert!(opts.image_override.is_none());
        assert!(!opts.verify);
    }
}
