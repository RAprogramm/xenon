// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Quant switch — prompt to move from w4b to v2.

use crate::{
    config::{
        Config,
        images::{V2_MIN_IMAGE, image_tag_ge, image_version_local},
    },
    error::{AppError, AppResult},
    server::stop_model,
    weights::{
        CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
        checker::weights_check_auto, downloader::download_weights, quant_download_gib,
    },
};

/// Prompt for quant switch if applicable.
/// # Errors
///
/// Returns an error when the operation fails.
///
/// # Panics
///
/// The function does not panic.
pub async fn prompt_quant_switch(config: &mut Config, image: &str) -> AppResult<()> {
    use crate::cli::output::{info, ok, warn};

    let local_v = image_version_local(image);
    let supports_v2 = local_v
        .as_ref()
        .map_or(true, |v| image_tag_ge(&format!(":{v}"), V2_MIN_IMAGE));

    if !supports_v2 {
        info(
            "This Halogen Flash version predates v2 support (0.15.0). Skipping the model switch.",
        );
        return Ok(());
    }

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

    let has_w4b = models_dir.join(CHECKPOINT_FILE_LEGACY).exists();
    let has_v2 = models_dir.join(CHECKPOINT_FILE_V2).exists();

    if !has_w4b {
        return Ok(());
    }

    if has_v2 {
        info("Both the v2 and w4b model files are present. No switch needed.");
        return Ok(());
    }

    if !switch_confirmed()? {
        info("Model switch declined. Keeping the w4b files.");
        return Ok(());
    }

    if crate::server::server_running() {
        info("Stopping the server to switch the model...");
        stop_running_models()?;
    }

    info("Deleting the w4b model files...");
    for file in [CHECKPOINT_FILE_LEGACY, LEGACY_OVERLAY_FILE] {
        let path = models_dir.join(file);
        if path.exists() {
            std::fs::remove_file(&path)?;
            ok(&format!("Deleted: {file}"));
        }
    }

    config.halogen_checkpoint = Some("/models/qwen38-flash-next-v2.hgn".to_string());
    crate::config::loader::rewrite_config_key(
        config
            .source_path
            .as_deref()
            .ok_or_else(|| AppError::ConfigInvalid {
                path: "unknown".to_string(),
                reason: "the configuration has no source path".to_string(),
            })?,
        "HALOGEN_CHECKPOINT",
        "/models/qwen38-flash-next-v2.hgn",
        None,
    )?;

    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let progress = crate::weights::progress::reporter(CHECKPOINT_FILE_V2);
    match download_weights(
        models_dir,
        Some(image),
        vision,
        CHECKPOINT_FILE_V2,
        progress,
    )
    .await?
    {
        crate::weights::downloader::DownloadResult::Success => {
            ok("The v2 model files are downloaded.");
        }
        crate::weights::downloader::DownloadResult::Failed(e) => {
            return Err(AppError::DownloadFailed {
                file: "v2 model files".to_string(),
                reason: e,
            });
        }
        crate::weights::downloader::DownloadResult::NoTool => {
            return Err(AppError::Generic {
                message: "No download tool available. Install hf, uvx, podman, or curl."
                    .to_string(),
            });
        }
    }

    let check = weights_check_auto(models_dir, vision, CHECKPOINT_FILE_V2)?;
    if check.has_errors {
        warn("The model file checks found issues:");
        check.print_status();
    } else {
        ok("Model switch complete. Run `xenon model use` to start v2.");
    }

    Ok(())
}

/// Whether the caller confirms the w4b to v2 switch.
///
/// # Errors
///
/// Returns an error when the question cannot be asked.
fn switch_confirmed() -> AppResult<bool> {
    use crate::cli::output::{ask_yes_no, warn};

    warn("The disk still has the old w4b model files.");
    warn("v2 is the current model (since Halogen Flash 0.15.0) with better quality and size.");

    let download_gib = quant_download_gib(CHECKPOINT_FILE_V2);
    ask_yes_no(
        &format!(
            "Switch to v2 now? This deletes the w4b files and downloads ~{download_gib} GiB. Halogen Flash stays stopped until the download finishes."
        ),
        false,
    )
}

/// Stop the models that run, so the weights on disk can change.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn stop_running_models() -> AppResult<()> {
    for key in crate::registry::MODEL_KEYS {
        if crate::server::container_running(key.container_name()) {
            stop_model(key.container_name())?;
        }
    }
    Ok(())
}
