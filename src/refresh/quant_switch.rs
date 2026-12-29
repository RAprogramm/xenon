// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Quant switch — prompt to move from w4b to v2.

use std::{fs::remove_file, path::Path};

use crate::{
    config::{
        Config,
        images::{V2_MIN_IMAGE, image_tag_ge, image_version_local},
        loader::rewrite_config_key
    },
    error::AppResult,
    server::{server_running, stop_all_model_containers},
    weights::{
        CHECKPOINT_FILE_LEGACY, CHECKPOINT_FILE_V2, LEGACY_OVERLAY_FILE,
        checker::weights_check_auto, downloader::download_weights, loom_package_dir,
        progress::reporter, quant_download_gib, report_download
    }
};

/// Prompt for quant switch if applicable.
///
/// A Loom program package refuses the switch: the server runs the program
/// from the folder as-is, so there is no model file to switch to, and the
/// switch would rewrite the checkpoint the package lives at.
/// # Errors
///
/// Returns an error when the operation fails.
///
/// # Panics
///
/// The function does not panic.
pub async fn prompt_quant_switch(config: &mut Config, image: &str) -> AppResult<()> {
    use crate::cli::output::{info, ok, warn};
    if let Some(package) = loom_package_dir(config) {
        info(&format!(
            "The configured model is the Loom package {}. Halogen Flash serves the package as-is — there is no model file to switch.",
            package.display()
        ));
        return Ok(());
    }
    let local_v = image_version_local(image);
    let supports_v2 = local_v
        .as_ref()
        .map_or(true, |v| image_tag_ge(&format!(":{v}"), V2_MIN_IMAGE));
    if !supports_v2 {
        info(
            "This Halogen Flash version predates the new model (v2), which needs 0.15.0 or later. \
             Xenon keeps the older model files."
        );
        return Ok(());
    }
    let models_dir = config.configured_models_dir()?;
    let has_w4b = models_dir.join(CHECKPOINT_FILE_LEGACY).exists();
    let has_v2 = models_dir.join(CHECKPOINT_FILE_V2).exists();
    if !has_w4b {
        return Ok(());
    }
    if has_v2 {
        info("Both the older model and the new model (v2) are on disk. No switch needed.");
        return Ok(());
    }
    if !switch_confirmed(&models_dir)? {
        info("Xenon keeps the older model files.");
        return Ok(());
    }
    if server_running() {
        info("Stopping the server to switch the model...");
        stop_all_model_containers()?;
    }
    let vision = config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let progress = Some(reporter(CHECKPOINT_FILE_V2));
    report_download(
        "new model (v2) files",
        download_weights(
            &models_dir,
            Some(image),
            vision,
            CHECKPOINT_FILE_V2,
            progress
        )
        .await?
    )?;
    info("Deleting the older model files...");
    for file in [CHECKPOINT_FILE_LEGACY, LEGACY_OVERLAY_FILE] {
        let path = models_dir.join(file);
        if path.exists() {
            remove_file(&path)?;
            ok(&format!("Deleted: {file}"));
        }
    }
    config.halogen_checkpoint = Some("/models/qwen38-flash-next-v2.hgn".to_string());
    rewrite_config_key(
        config.configured_source_path()?,
        "HALOGEN_CHECKPOINT",
        "/models/qwen38-flash-next-v2.hgn"
    )?;
    let check = weights_check_auto(&models_dir, vision, CHECKPOINT_FILE_V2)?;
    if check.has_errors {
        warn("The model file checks found issues:");
        check.print_status();
    } else {
        ok("Xenon switched the model. Run `xenon model use qwen3.8` to start the new model (v2).");
    }
    Ok(())
}

/// Whether the caller confirms the switch to the new model (v2).
///
/// The question states what it deletes, by file, and what the user cannot do
/// until the download finishes.
///
/// # Arguments
///
/// * `models_dir` — the folder the older model files sit in.
///
/// # Errors
///
/// Returns an error when the question cannot be asked.
fn switch_confirmed(models_dir: &Path) -> AppResult<bool> {
    use crate::cli::output::{ask_yes_no, info, warn};
    let deleted: Vec<String> = [CHECKPOINT_FILE_LEGACY, LEGACY_OVERLAY_FILE]
        .iter()
        .map(|file| models_dir.join(file))
        .filter(|path| path.exists())
        .map(|path| format!("  {}", path.display()))
        .collect();
    let download_gib = quant_download_gib(CHECKPOINT_FILE_V2);
    info("The new model (v2) is the current model, with better quality at a smaller size.");
    warn(&format!(
        "Switching deletes these model files and downloads the new model (v2, ~{download_gib} GiB):\n{}\nHalogen Flash can't run until that download finishes.",
        deleted.join("\n")
    ));
    ask_yes_no("Switch to the new model (v2) now?", false)
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::prompt_quant_switch;
    use crate::config::Config;

    /// A Loom program package folder holding the manifest.
    fn package_dir() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("a folder of its own");
        write(dir.path().join("model.json"), "{}").expect("the manifest");
        dir
    }

    #[tokio::test]
    async fn a_package_checkpoint_refuses_the_switch() {
        let dir = package_dir();
        let mut config = Config {
            halogen_checkpoint: Some(dir.path().display().to_string()),
            ..Config::default()
        };
        prompt_quant_switch(&mut config, ":latest")
            .await
            .expect("the package serves as-is; there is no model file to switch");
    }

    #[tokio::test]
    async fn a_regular_checkpoint_runs_past_the_package_guard() {
        let mut config = Config {
            halogen_checkpoint: Some("qwen38-flash-next-v2.hgn".to_string()),
            ..Config::default()
        };
        let error = prompt_quant_switch(&mut config, ":latest")
            .await
            .expect_err("the switch runs on and needs the models directory");
        assert!(error.to_string().contains("MODELS_DIR"), "{error}");
    }
}
