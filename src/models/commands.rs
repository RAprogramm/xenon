// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model commands: install, remove, use, detail.

use crate::{
    cli::output::{ask_yes_no, info, ok, scheme, warn},
    config::Config,
    error::{AppError, AppResult},
    models::table::format_context,
    registry::{model_dir, model_installed, models::ModelKey},
    server::{UseOptions, use_model},
    weights::download_weights
};

/// Install a model (download weights, pull image).
///
/// # Errors
///
/// Returns an error when the weights directory cannot be created, the
/// container image cannot be pulled, or the weights cannot be downloaded.
pub async fn install_model(config: &Config, model: ModelKey, yes: bool) -> AppResult<()> {
    let registry = crate::registry::ModelRegistry::from_key(model);
    let dir = model_dir(model, config);

    if model_installed(model, config) && model_files_complete(model, config)? {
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
            estimate_download_size(model, config)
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
                message: "Failed to pull image".to_string()
            });
        }
        ok(&format!("Pulled: {image}"));
    }

    if model == ModelKey::Qwen {
        info("Downloading the model files...");
        let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = crate::weights::selected_checkpoint(config);

        let progress = crate::weights::progress::reporter(&checkpoint);
        report_download(
            download_weights(
                &dir,
                config.halogen_image.as_deref(),
                vision,
                &checkpoint,
                progress
            )
            .await?
        )?;
    } else {
        let entry = crate::registry::upstream::current()
            .model(model.upstream_key())
            .cloned()
            .ok_or_else(|| AppError::Generic {
                message: format!(
                    "hfs can't download {}: the catalog has no entry for it. Run hfs update and try again.",
                    registry.label
                )
            })?;

        info("Downloading the model files...");
        let progress = crate::weights::progress::reporter(
            entry.checkpoint.as_deref().unwrap_or(model.as_str())
        );
        report_download(
            crate::weights::download_repo(
                &dir,
                &entry.hf_repo,
                &entry.files,
                config.halogen_image.as_deref(),
                progress
            )
            .await?
        )?;
    }

    ok(&format!("{} is installed.", registry.label));
    Ok(())
}

/// Reports whether the installed files carry the sizes they are given.
///
/// The main model is measured against the floors its checkpoint sets, the
/// catalog models against the sizes their repository publishes. A folder
/// left by an interrupted download answers `false`, so the install resumes
/// it instead of calling it complete.
fn model_files_complete(model: ModelKey, config: &Config) -> AppResult<bool> {
    let dir = model_dir(model, config);

    if model == ModelKey::Qwen {
        let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = crate::weights::selected_checkpoint(config);
        return Ok(crate::weights::weights_check(&dir, vision, &checkpoint, None)?.is_ok());
    }

    let catalog = crate::registry::upstream::current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return Ok(true);
    };
    Ok(entry.files_complete(&dir))
}

/// Turn a download result into the outcome of the install command.
fn report_download(result: crate::weights::DownloadResult) -> AppResult<()> {
    match result {
        crate::weights::DownloadResult::Success => {
            ok("The model files are downloaded.");
            Ok(())
        }
        crate::weights::DownloadResult::Failed(e) => Err(AppError::DownloadFailed {
            file:   "model files".to_string(),
            reason: e
        }),
        crate::weights::DownloadResult::NoTool => Err(AppError::Generic {
            message: "No download tool found. Install hf, uvx, podman, or curl.".to_string()
        })
    }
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
            )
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
        if !ask_yes_no("Confirm deletion?", false)? {
            info("Cancelled.");
            return Ok(());
        }
    }

    std::fs::remove_dir_all(&dir)?;

    let _ = crate::integrations::opencode::sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Remove,
        Some(&model.to_string())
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
pub async fn switch_model(
    config: &Config,
    model: Option<String>,
    force: bool,
    detach: bool,
    engine: crate::server::EngineOptions
) -> AppResult<()> {
    use_model(
        config,
        UseOptions {
            model,
            force,
            detach,
            engine
        }
    )
    .await
}

/// Show detailed model info.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined.
pub async fn detail_model(config: &Config, model: ModelKey) -> AppResult<()> {
    use crate::cli::output::{bold_field, field};
    let colors = scheme();

    let registry = crate::registry::ModelRegistry::from_key(model);
    let dir = model_dir(model, config);
    let installed = model_installed(model, config);
    let running = crate::server::running_model_key()? == Some(model);

    println!(
        "Model — {}",
        colors.colorize("bold", &registry.label.to_string())
    );
    field("Key", model.as_str());
    field(
        "Status",
        &if running {
            colors.colorize("green", "running")
        } else if installed {
            colors.colorize("yellow", "installed")
        } else {
            colors.colorize("dim", "not installed")
        }
    );
    field("Directory", &dir.display().to_string());

    if let Some(version) = &registry.image {
        field("Version", version);
    } else {
        field(
            "Version",
            &colors.colorize("dim", "the one HALOGEN_IMAGE names")
        );
    }

    if let Some(ctx) = registry.context {
        field("Context", &format_context(ctx));
    }

    if installed {
        let size = crate::registry::model_size_human(&model, config);
        field("Size", &colors.colorize("green", &size));
    } else {
        field("Download size", &estimate_download_size(model, config));
    }

    field("Source", &format!("huggingface.co/{}", model.source_repo()));

    if model == ModelKey::Qwen {
        println!();
        bold_field(colors, "NPU models", "the ones HALOGEN_NPU_MODELS names");
        if let Some(npu_models) = &config.halogen_npu_models {
            for name in npu_models.split(',') {
                let name = name.trim();
                if !name.is_empty() {
                    println!("    {name}");
                }
            }
        } else {
            println!("    {}", colors.colorize("dim", "none named"));
        }
    }

    println!();
    Ok(())
}

/// The download size a model needs.
///
/// The registry cache that `hfs update` fills comes first. The main model's
/// catalog entry lists every checkpoint the repository carries, so its
/// estimate sums the files the selected checkpoint actually reads. When the
/// catalog carries no entry the answer says so instead of guessing.
///
/// # Arguments
///
/// * `model` — the model the size is estimated for.
/// * `config` — the configuration the checkpoint choice comes from.
///
/// # Returns
///
/// The size in gibibytes, as text, or `unknown`.
#[must_use]
pub fn estimate_download_size(model: ModelKey, config: &Config) -> String {
    let catalog = crate::registry::upstream::current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return "unknown".to_string();
    };

    let bytes = if model == ModelKey::Qwen {
        let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = crate::weights::selected_checkpoint(config);
        let excludes = crate::weights::hf_download_excludes(vision, &checkpoint);
        entry
            .files
            .iter()
            .filter(|file| !excludes.contains(&file.path))
            .map(|file| file.size)
            .sum()
    } else {
        entry.total_bytes()
    };

    let gib = crate::weights::gibibytes(bytes);
    if gib <= 0.0 {
        return "unknown".to_string();
    }
    format!("{gib:.0} GiB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_is_ok() {
        assert!(report_download(crate::weights::DownloadResult::Success).is_ok());
    }

    #[test]
    fn failed_download_is_an_error() {
        let result = report_download(crate::weights::DownloadResult::Failed(
            "curl failed".to_string()
        ));
        assert!(matches!(result, Err(AppError::DownloadFailed { .. })));
    }

    #[test]
    fn missing_tool_is_an_error() {
        let result = report_download(crate::weights::DownloadResult::NoTool);
        assert!(matches!(result, Err(AppError::Generic { .. })));
    }
}
