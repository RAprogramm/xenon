// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Weights download step for setup.

use std::fs::create_dir_all;

use crate::{
    config::Config,
    error::{AppError, AppResult},
    weights::{
        download_weights, loom_package_dir, progress::reporter, quant_download_gib,
        selected_checkpoint
    }
};

/// Download weights during setup.
///
/// A Loom program package refuses the download: the server runs the program
/// from the folder as-is and downloads, converts, and measures nothing for
/// it, so there are no model files to fetch or verify.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn download_weights_step(config: &Config) -> AppResult<()> {
    use crate::cli::output::{info, ok};
    if let Some(package) = loom_package_dir(config) {
        info(&format!(
            "The configured model is the Loom package {}. Halogen Flash serves the package as-is — there are no model files to download for it.",
            package.display()
        ));
        return Ok(());
    }
    let models_dir = config.configured_models_dir()?;
    let checkpoint = selected_checkpoint(config);
    let download_gib = quant_download_gib(&checkpoint);
    info(&format!(
        "Downloading the model files (~{download_gib} GiB)..."
    ));
    info("This is resumable — you can interrupt and re-run setup to continue.");
    create_dir_all(&models_dir)?;
    let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let progress = Some(reporter(&checkpoint));
    match download_weights(
        &models_dir,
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
        crate::weights::downloader::DownloadResult::NoTool => {
            return Err(AppError::ToolNotFound {
                tools: "hf, uvx, podman, or curl".to_string()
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
    let models_dir = config.configured_models_dir()?;
    let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let checkpoint = selected_checkpoint(config);
    let check = weights_check_auto(&models_dir, vision, &checkpoint)?;
    if check.has_errors {
        warn("Some model files failed their checks. Halogen Flash may fail to start.");
        check.print_status();
    } else {
        ok("All model files passed their checks.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::download_weights_step;
    use crate::config::Config;

    /// A Loom program package folder holding the manifest.
    fn package_dir() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), "{}").expect("the manifest");
        dir
    }

    #[tokio::test]
    async fn a_package_checkpoint_refuses_the_download() {
        let dir = package_dir();
        let config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        download_weights_step(&config)
            .await
            .expect("the package serves as-is; there is nothing to download");
    }

    #[tokio::test]
    async fn a_regular_checkpoint_runs_the_download_step_and_needs_the_models_dir() {
        let config = Config {
            halogen_checkpoint: Some("qwen38-flash-next-v2.hgn".to_string()),
            ..Config::default()
        };
        let error = download_weights_step(&config)
            .await
            .expect_err("the download step runs and needs the models directory");
        assert!(error.to_string().contains("MODELS_DIR"), "{error}");
    }
}
