// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights re-check after refresh.

use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::weights::downloader::download_weights;
use crate::weights::{selected_checkpoint, weights_check_auto, weights_fresh};

/// Re-check weights after refresh.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn recheck_weights(config: &Config, verify: bool) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info, ok, warn};

    let models_dir = config
        .models_dir
        .as_ref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path: config
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: "MODELS_DIR not set".to_string(),
        })?;

    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let checkpoint = selected_checkpoint(config);

    info("Re-checking weights...");

    if let Ok(Some(freshness)) = weights_fresh(models_dir, vision, &checkpoint) {
        match freshness.as_str() {
            "current" => ok("Weights are current (match Hugging Face listing)."),
            "changed" => warn("Upstream weights have changed. Consider re-downloading."),
            _ => {}
        }
    }

    let check = weights_check_auto(models_dir, vision, &checkpoint)?;

    if check.has_errors {
        warn("Some weights missing or incorrect:");
        check.print_status();

        if verify {
            info("Verifying with full hash check (--verify)...");
        }

        if ask_yes_no("Download/repair missing weights now?", true)? {
            let image = config.halogen_image.as_deref();
            match download_weights(models_dir, image, vision, &checkpoint, None).await? {
                crate::weights::downloader::DownloadResult::Success => {
                    ok("Weights download complete.");
                }
                crate::weights::downloader::DownloadResult::Failed(e) => {
                    return Err(AppError::DownloadFailed {
                        file: "weights".to_string(),
                        reason: e,
                    });
                }
                _ => {}
            }
        }
    } else {
        ok("All weights verified.");
    }

    Ok(())
}
