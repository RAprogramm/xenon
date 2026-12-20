// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights re-check after refresh.

use crate::{
    config::Config,
    error::{AppError, AppResult},
    registry::{
        ModelState, model_dir, model_state,
        models::{MODEL_KEYS, ModelKey},
        upstream::current
    },
    weights::{
        downloader::{download_repo, download_weights},
        freshness_for,
        progress::reporter,
        report_download, selected_checkpoint, weights_check_auto, weights_fresh
    }
};

/// Re-check weights after refresh.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `yes` — apply without the questions; the missing files download on their
///   own.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn recheck_weights(config: &Config, yes: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info, ok, warn};
    let models_dir = config
        .models_dir
        .as_ref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   config
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: "MODELS_DIR not set".to_string()
        })?;
    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let checkpoint = selected_checkpoint(config);
    info("Checking the model files again...");
    if let Ok(Some(freshness)) = weights_fresh(models_dir, vision, &checkpoint) {
        match freshness.as_str() {
            "current" => ok("The model files are the ones the catalog lists."),
            "changed" => warn("The catalog lists other model files now. Download them again."),
            _ => {}
        }
    }
    let check = weights_check_auto(models_dir, vision, &checkpoint)?;
    if check.has_errors {
        warn("Some model files are missing or too short:");
        check.print_status();
        if yes || ask_yes_no("Download the missing model files now?", true)? {
            let image = config.halogen_image.as_deref();
            let progress = Some(reporter(&checkpoint));
            report_download(
                "model files",
                download_weights(models_dir, image, vision, &checkpoint, progress).await?
            )?;
        }
    } else {
        ok("Every model file is in place.");
    }
    Ok(())
}

/// Re-check the installed catalog models against their upstream listing.
///
/// The main model is answered by [`recheck_weights`]; every other model that
/// sits on disk is measured here: a partial install finishes, and a folder
/// the upstream lists other files for is fetched again. Nothing downloads
/// when the disk and the listing agree.
///
/// # Errors
///
/// Returns an error when the download fails.
pub async fn recheck_installed_models(config: &Config, yes: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info, ok, warn};
    let mut stale = Vec::new();
    for key in MODEL_KEYS {
        if *key == ModelKey::Qwen {
            continue;
        }
        let on_disk = model_state(*key, config);
        if !on_disk.on_disk() {
            continue;
        }
        let changed = freshness_for(config, *key, model_dir(*key, config).as_path())?.as_deref()
            == Some("changed");
        if changed || on_disk == ModelState::Partial {
            stale.push(*key);
        }
    }
    if stale.is_empty() {
        return Ok(());
    }
    let named = stale
        .iter()
        .map(ModelKey::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    warn(&format!("The upstream lists other files for: {named}"));
    if !yes && !ask_yes_no("Download the changed model files now?", true)? {
        info("The download is skipped. Run `xenon upgrade --models` to fetch them later.");
        return Ok(());
    }
    for key in stale {
        download_catalog_model(config, key).await?;
    }
    ok("Every installed model matches the upstream.");
    Ok(())
}

/// Fetch the files of one catalog model again.
///
/// # Errors
///
/// Returns an error when the catalog holds no entry for the model or the
/// download fails.
async fn download_catalog_model(config: &Config, key: ModelKey) -> AppResult<()> {
    use crate::cli::output::info;
    let dir = model_dir(key, config);
    let entry = current()
        .model(key.upstream_key())
        .cloned()
        .ok_or_else(|| AppError::Generic {
            message: format!(
                "xenon can't download {key}: the catalog has no entry for it. Run xenon update and try again."
            )
        })?;
    info(&format!("Downloading the {key} model files..."));
    let progress = Some(reporter(
        entry.checkpoint.as_deref().unwrap_or(key.as_str())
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
    Ok(())
}
