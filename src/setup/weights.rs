// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights download step for setup.

use crate::{
    config::Config,
    error::{AppError, AppResult},
    weights::{download_weights, quant_download_gib, selected_checkpoint}
};

/// Download weights during setup.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn download_weights_step(config: &Config, _lowvram: bool) -> AppResult<()> {
    use crate::cli::output::{info, ok, warn};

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

    let checkpoint = selected_checkpoint(config);
    let download_gib = quant_download_gib(&checkpoint);

    info(&format!(
        "Downloading the model files (~{download_gib} GiB)..."
    ));
    info("This is resumable — you can interrupt and re-run setup to continue.");

    std::fs::create_dir_all(models_dir)?;

    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);

    let checkpoint = selected_checkpoint(config);
    let progress = crate::weights::progress::reporter(&checkpoint);
    match download_weights(
        models_dir,
        config.halogen_image.as_deref(),
        vision,
        &checkpoint,
        progress
    )
    .await?
    {
        crate::weights::downloader::DownloadResult::Success => {
            ok("The model files are downloaded.");
        }
        crate::weights::downloader::DownloadResult::Failed(e) => {
            return Err(AppError::DownloadFailed {
                file:   "model files".to_string(),
                reason: e
            });
        }
        crate::weights::downloader::DownloadResult::FailedUvx(e) => {
            warn(&format!("The uvx hf download did not finish: {e}"));
            warn("The next method takes over.");
        }
        crate::weights::downloader::DownloadResult::NoTool => {
            return Err(AppError::Generic {
                message: "No download tool found. Install hf, uvx, podman, or curl.".to_string()
            });
        }
    }

    info("Checking the downloaded model files...");
    verify_downloaded_weights(config)?;

    Ok(())
}

fn verify_downloaded_weights(config: &Config) -> AppResult<()> {
    use crate::{
        cli::output::{ok, warn},
        weights::weights_check_auto
    };

    let models_dir = config
        .models_dir
        .as_ref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   config
                .source_path
                .as_ref()
                .map_or_default(|source| source.display().to_string()),
            reason: "MODELS_DIR not set".to_string()
        })?;
    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let checkpoint = selected_checkpoint(config);

    let check = weights_check_auto(models_dir, vision, &checkpoint)?;

    if check.has_errors {
        warn("Some weights failed verification. The engine may fail to start.");
        check.print_status();
    } else {
        ok("All weights verified successfully.");
    }

    Ok(())
}
