// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model commands: install, remove, use, detail.

use std::fs::{create_dir_all, remove_dir_all};

use crate::{
    cli::output::{ask_yes_no, hint, info, ok, scheme, warn},
    config::Config,
    error::{AppError, AppResult},
    integrations::opencode::sync_opencode_config,
    models::table::format_context,
    refresh::image::pull_image,
    registry::{
        local::{load, save},
        model_dir, model_size_human, model_state,
        models::ModelKey,
        parse_source, scan,
        upstream::current
    },
    server::{UseOptions, container_running, running_model_key, use_model},
    system::machine::memory,
    weights::{
        download_repo, download_weights, gibibytes_f64, hf_download_excludes, progress::reporter,
        report_download, selected_checkpoint
    }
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
    if model_state(model, config) == crate::registry::ModelState::Complete {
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
        create_dir_all(&dir)?;
        info(&format!("Created directory: {}", dir.display()));
    }
    if let Some(image) = registry.image {
        pull_image(&image).await?;
    }
    if model == ModelKey::Qwen {
        info("Downloading the model files...");
        let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = selected_checkpoint(config);
        let progress = Some(reporter(&checkpoint));
        report_download(
            "model files",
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
        let entry = current()
            .model(model.upstream_key())
            .cloned()
            .ok_or_else(|| AppError::Generic {
                message: format!(
                    "xenon can't download {}: the catalog has no entry for it. Run xenon update and try again.",
                    registry.label
                )
            })?;
        info("Downloading the model files...");
        let progress = Some(reporter(
            entry.checkpoint.as_deref().unwrap_or(model.as_str())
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
    }
    ok(&format!("{} is installed.", registry.label));
    Ok(())
}

/// Add models from a Hugging Face author or a repository link.
///
/// The source is scanned for repositories that carry halogen weights; every
/// one the stock catalog does not already cover joins the added-model
/// catalog and shows in the model list.
///
/// # Errors
///
/// Returns an error when the source is unusable, the listing cannot be
/// read, or the catalog cannot be saved.
pub async fn add_models(source: &str, all: bool) -> AppResult<()> {
    let source = parse_source(source)?;
    info(&format!("Scanning {} on Hugging Face...", source.display()));
    let found = scan(&source).await?;
    if found.is_empty() {
        info(&format!(
            "No halogen weights under {} — a repository carries weights when it holds a .hgn checkpoint.",
            source.display()
        ));
        return Ok(());
    }
    let (found, held_back) = if all {
        (found, 0usize)
    } else {
        let budget = memory().total * 8 / 10;
        let total = found.len();
        let fitting = found
            .iter()
            .filter(|entry| entry.model.total_bytes() <= budget)
            .cloned()
            .collect::<Vec<_>>();
        let held_back = total.saturating_sub(fitting.len());
        (fitting, held_back)
    };
    if found.is_empty() {
        info("Every model it found is larger than the machine memory can hold.");
        hint("See them all: `xenon model add <source> --all`");
        return Ok(());
    }
    if held_back > 0 {
        info(&format!(
            "{held_back} larger model(s) do not fit the machine memory and stay out of the list."
        ));
        hint("See them all: `xenon model add <source> --all`");
    }
    let stock_repos: Vec<String> = crate::registry::MODEL_KEYS
        .iter()
        .map(ModelKey::source_repo)
        .collect();
    let mut catalog = load()?;
    let mut added = 0usize;
    for model in found {
        let known = stock_repos.contains(&model.model.hf_repo)
            || catalog
                .iter()
                .any(|entry| entry.model.hf_repo == model.model.hf_repo);
        if known {
            continue;
        }
        catalog.push(model);
        added += 1;
    }
    if added == 0 {
        info(&format!(
            "{} is already in the model list.",
            source.display()
        ));
        return Ok(());
    }
    save(&catalog)?;
    ok(&format!(
        "Added {added} model(s) from {}.",
        source.display()
    ));
    hint("Install one: `xenon model install <name>`");
    Ok(())
}

/// Install one added model: download the weights its catalog entry lists.
///
/// # Errors
///
/// Returns an error when the weights directory cannot be created, the
/// image cannot be pulled, or the weights cannot be downloaded.
pub async fn install_local_model(
    config: &Config,
    entry: &crate::registry::LocalModel,
    yes: bool
) -> AppResult<()> {
    let dir = entry.dir(config);
    if entry.is_downloaded(config) {
        ok(&format!(
            "{} already installed at {}",
            entry.model.label,
            dir.display()
        ));
        return Ok(());
    }
    if !yes {
        info(&format!(
            "Install {} (~{} GiB)?",
            entry.model.label,
            crate::registry::gibibytes(entry.model.total_bytes())
        ));
        if !ask_yes_no("Proceed?", true)? {
            return Ok(());
        }
    }
    create_dir_all(&dir)?;
    if let Some(image) = config.halogen_image.as_deref() {
        pull_image(image).await?;
    }
    info("Downloading the model files...");
    let progress = Some(reporter(
        entry
            .model
            .checkpoint
            .as_deref()
            .unwrap_or(entry.model.label.as_str())
    ));
    report_download(
        "model files",
        download_repo(
            &dir,
            &entry.model.hf_repo,
            &entry.model.files,
            config.halogen_image.as_deref(),
            progress
        )
        .await?
    )?;
    ok(&format!("{} is installed.", entry.model.label));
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
    if container_running(&registry.container) {
        return Err(AppError::Generic {
            message: format!(
                "{} is running. Stop it first with `xenon stop`.",
                registry.label
            )
        });
    }
    let size = model_size_human(&model, config);
    if !yes {
        warn(&format!(
            "This will delete {label} ({size}) from: {from}",
            label = registry.label,
            from = dir.display()
        ));
        warn("The model cannot run until downloaded again.");
        if !ask_yes_no("Confirm deletion?", false)? {
            info("Cancelled.");
            return Ok(());
        }
    }
    remove_dir_all(&dir)?;
    let _ = sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Remove,
        Some(&model.to_string())
    );
    ok(&format!(
        "Deleted {label} ({size}) from {from}",
        label = registry.label,
        from = dir.display()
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
    let state = model_state(model, config);
    let running = running_model_key()? == Some(model);
    println!(
        "Model — {}",
        colors.colorize("bold", &registry.label.to_string())
    );
    field("Key", model.as_str());
    field(
        "Status",
        &if running {
            colors.colorize("green", "running")
        } else {
            match state {
                crate::registry::ModelState::Complete => colors.colorize("yellow", "installed"),
                crate::registry::ModelState::Partial => colors.colorize("yellow", "partial"),
                crate::registry::ModelState::Missing => colors.colorize("dim", "not installed")
            }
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
    if state.on_disk() {
        let size = model_size_human(&model, config);
        field(
            "Size",
            &colors.colorize(
                if state == crate::registry::ModelState::Complete {
                    "green"
                } else {
                    "yellow"
                },
                &size
            )
        );
    } else {
        field("Download size", &estimate_download_size(model, config));
    }
    if state == crate::registry::ModelState::Partial {
        hint(&format!(
            "Some files are missing or short — `xenon model install {model}` finishes them."
        ));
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
/// The registry cache that `xenon update` fills comes first. The main model's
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
/// The size in gibibytes, as text, or `—` when the catalog cannot answer.
#[must_use]
pub fn estimate_download_size(model: ModelKey, config: &Config) -> String {
    let catalog = current();
    let Some(entry) = catalog.model(model.upstream_key()) else {
        return "—".to_string();
    };
    let bytes = if model == ModelKey::Qwen {
        let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
        let checkpoint = selected_checkpoint(config);
        let excludes = hf_download_excludes(vision, &checkpoint);
        entry
            .files
            .iter()
            .filter(|file| !excludes.contains(&file.path))
            .map(|file| file.size)
            .sum()
    } else {
        entry.total_bytes()
    };
    let gib = gibibytes_f64(bytes);
    if gib <= 0.0 {
        return "—".to_string();
    }
    format!("{gib:.0} GiB")
}
