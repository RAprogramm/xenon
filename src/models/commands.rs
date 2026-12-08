// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model commands: install, remove, use, detail.

use crate::cli::output::{ask_yes_no, ask_yes_no_strict, info, ok, warn};
use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::registry::models::ModelKey;
use crate::registry::{model_dir, model_installed};
use crate::server::{UseOptions, use_model};
use crate::weights::download_weights;

/// Install a model (download weights, pull image).
///
/// # Errors
///
/// Returns an error when the weights directory cannot be created, the
/// container image cannot be pulled, or the weights cannot be downloaded.
pub async fn install_model(config: &Config, model: ModelKey, yes: bool) -> AppResult<()> {
    let registry = crate::registry::ModelRegistry::from_key(model);
    let dir = model_dir(model, config);

    if model_installed(model, config) {
        ok(&format!(
            "{} already installed at {}",
            registry.label,
            dir.display()
        ));
        return Ok(());
    }

    if !yes {
        info(&format!(
            "Install {} ({})?",
            registry.label,
            estimate_download_size(model)
        ));
        if !ask_yes_no("Proceed?", true)? {
            return Ok(());
        }
    }

    if registry.create_dir {
        std::fs::create_dir_all(&dir)?;
        info(&format!("Created directory: {}", dir.display()));
    }

    if let Some(image) = registry.image {
        info(&format!("Pulling image: {image}"));
        let status = tokio::process::Command::new("podman")
            .args(["pull", &image])
            .status()
            .await?;
        if !status.success() {
            return Err(AppError::PodmanError {
                command: "podman pull".to_string(),
                message: "Failed to pull image".to_string(),
            });
        }
        ok(&format!("Pulled: {image}"));
    }

    if model == ModelKey::Qwen {
        info("Downloading weights...");
        let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = crate::weights::selected_checkpoint(config);

        match download_weights(
            &dir,
            config.halogen_image.as_deref(),
            vision,
            &checkpoint,
            None,
        )
        .await?
        {
            crate::weights::downloader::DownloadResult::Success => {
                ok("Weights downloaded.");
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

    ok(&format!("{} installed successfully!", registry.label));
    Ok(())
}

/// Remove a model (delete weights, cleanup).
///
/// # Errors
///
/// Returns an error when the model runs, the weights directory cannot be
/// removed, or the question cannot be answered.
pub async fn remove_model(config: &Config, model: ModelKey, yes: bool) -> AppResult<()> {
    let registry = crate::registry::ModelRegistry::from_key(model);
    let dir = model_dir(model, config);

    if !dir.exists() {
        warn(&format!(
            "{} not installed at {}",
            registry.label,
            dir.display()
        ));
        return Ok(());
    }

    if crate::server::container_running(&registry.container) {
        return Err(AppError::Generic {
            message: format!(
                "{} is running. Stop it first with `hfs stop`.",
                registry.label
            ),
        });
    }

    let size = crate::registry::model_size_human(&model, config);

    if !yes {
        warn(&format!(
            "This will delete {} ({}) from: {}",
            registry.label,
            size,
            dir.display()
        ));
        warn("The model cannot run until downloaded again.");
        if !ask_yes_no_strict("Confirm deletion?", false)? {
            info("Cancelled.");
            return Ok(());
        }
    }

    std::fs::remove_dir_all(&dir)?;

    let _ = crate::integrations::opencode::sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Remove,
        Some(&model.to_string()),
    );

    ok(&format!(
        "Deleted {} ({}) from {}",
        registry.label,
        size,
        dir.display()
    ));
    Ok(())
}

/// Switch to a model (smart: handles NPU, stops current, waits for ready).
///
/// # Errors
///
/// Returns an error when the current model cannot stop, the new model cannot
/// start, or the model is unknown.
pub async fn switch_model(config: &Config, model: ModelKey, force: bool) -> AppResult<()> {
    use_model(
        config,
        UseOptions {
            model: Some(model),
            force,
        },
    )
    .await
}

/// Show detailed model info.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined.
pub async fn detail_model(config: &Config, model: ModelKey) -> AppResult<()> {
    use crate::cli::output::ColorScheme;
    let colors = ColorScheme::colored();

    let registry = crate::registry::ModelRegistry::from_key(model);
    let dir = model_dir(model, config);
    let installed = model_installed(model, config);
    let running = crate::server::running_model_key()? == Some(model);

    println!();
    println!(
        "{} {}",
        colors.colorize("bold", "Model:"),
        colors.colorize("cyan", &registry.label.to_string())
    );
    println!("{} {}", colors.colorize("bold", "Key:"), model);
    println!(
        "{} {}",
        colors.colorize("bold", "Status:"),
        if running {
            colors.colorize("green", "RUNNING")
        } else if installed {
            colors.colorize("yellow", "INSTALLED")
        } else {
            colors.colorize("dim", "NOT INSTALLED")
        }
    );
    println!(
        "{} {}",
        colors.colorize("bold", "Container:"),
        registry.container
    );
    println!(
        "{} {}",
        colors.colorize("bold", "Directory:"),
        dir.display()
    );

    if let Some(img) = &registry.image {
        println!("{} {}", colors.colorize("bold", "Image:"), img);
    } else {
        println!(
            "{} uses HALOGEN_IMAGE from config",
            colors.colorize("bold", "Image:")
        );
    }

    if let Some(ctx) = registry.context {
        println!(
            "{} {}",
            colors.colorize("bold", "Context:"),
            format_context(ctx)
        );
    }

    if installed {
        let size = crate::registry::model_size_human(&model, config);
        println!(
            "{} {}",
            colors.colorize("bold", "Size:"),
            colors.colorize("green", &size)
        );
    } else {
        println!(
            "{} {}",
            colors.colorize("bold", "Download size:"),
            colors.colorize("blue", &estimate_download_size(model))
        );
    }

    println!(
        "{} https://huggingface.co/peonist-ai/halogen-{}",
        colors.colorize("bold", "Remote:"),
        model.as_str()
    );

    if model == ModelKey::Qwen {
        println!();
        println!(
            "{}",
            colors.colorize("bold", "NPU Sidecars (configured in HALOGEN_NPU_MODELS):")
        );
        if let Some(npu_models) = &config.halogen_npu_models {
            for m in npu_models.split(',') {
                let m = m.trim();
                if !m.is_empty() {
                    println!("  • {m}");
                }
            }
        } else {
            println!("  {}", colors.colorize("dim", "(none configured)"));
        }
    }

    println!();
    Ok(())
}

fn format_context(ctx: u64) -> String {
    if ctx >= 1_000_000 {
        format!("{}M", ctx / 1_000_000)
    } else if ctx >= 1_000 {
        format!("{}K", ctx / 1_000)
    } else {
        ctx.to_string()
    }
}

fn estimate_download_size(model: ModelKey) -> String {
    match model {
        ModelKey::Qwen => "110 GiB (v2) / 102 GiB (ht43)".to_string(),
        ModelKey::Qwen27B => "13 GiB".to_string(),
        ModelKey::Qwen4_35B => "18 GiB".to_string(),
        ModelKey::Inkling => "19 GiB".to_string(),
        ModelKey::Flint => "25 GiB".to_string(),
    }
}

#[cfg(test)]
mod tests {}
