// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights re-check after refresh.

use crate::{
    config::Config,
    error::{AppError, AppResult},
    weights::{
        downloader::download_weights, selected_checkpoint, weights_check_auto, weights_fresh
    }
};

/// Re-check weights after refresh.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `verify` — check every file against its checksum.
/// * `yes` — apply without the questions; the missing files download on their
///   own.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn recheck_weights(config: &Config, verify: bool, yes: bool) -> AppResult<()> {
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

        if verify {
            info("Checking every file against its checksum (--verify)...");
        }

        if yes || ask_yes_no("Download the missing model files now?", true)? {
            let image = config.halogen_image.as_deref();
            let progress = Some(crate::weights::progress::reporter(&checkpoint));
            match download_weights(models_dir, image, vision, &checkpoint, progress).await? {
                crate::weights::downloader::DownloadResult::Success => {
                    ok("The model files are downloaded.");
                }
                crate::weights::downloader::DownloadResult::Failed(e) => {
                    return Err(AppError::DownloadFailed {
                        file:   "model files".to_string(),
                        reason: e
                    });
                }
                crate::weights::downloader::DownloadResult::NoTool => {}
            }
        }
    } else {
        ok("Every model file is in place.");
    }

    Ok(())
}
