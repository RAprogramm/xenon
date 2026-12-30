// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The commands that work with the models.

use std::io::{BufWriter, Write, stdout};

use crate::{
    cli::{
        args::ModelsCmd,
        handlers::{
            model_table::{print_models_list_json, print_models_table},
            npu::execute_npu
        },
        output::{
            ColorScheme, ModelDetail, bold_field, field, heading, hint, hint_stderr,
            model_detail_document, model_status_document, print_json_result, scheme,
            unused_document
        }
    },
    config::{Config, state},
    error::AppResult,
    models::{
        commands::{
            add_models, estimate_download_size, install_local_model, install_model,
            remove_local_model, remove_model, switch_model
        },
        status::collect as collect_status,
        table::format_context,
        unused
    },
    registry::{
        ModelKey, ModelRegistry, local::find, model_dir, model_state, size::model_size_human
    },
    server::{last_used_model, running_model_key_async, stop_server},
    size::{gib_of, gibibytes}
};

/// Run the model command the caller chose.
///
/// # Errors
///
/// Returns an error when the requested model action fails.
pub async fn run(config: &Config, cmd: ModelsCmd, colors: &ColorScheme) -> AppResult<()> {
    match cmd {
        ModelsCmd::List {
            filter,
            group,
            sort,
            reverse,
            names_only,
            json,
            limit,
            fields
        } => {
            if json.json {
                print_models_list_json(config, filter, sort, reverse, limit.limit, &fields.fields)
                    .await
            } else {
                print_models_table(config, filter, group, sort, reverse, names_only, colors).await
            }
        }
        ModelsCmd::Add {
            source,
            all,
            dry_run
        } => add_models(&source, all, dry_run.dry_run).await,
        ModelsCmd::Install {
            model,
            yes,
            dry_run,
            ..
        } => install(config, &model, yes, dry_run.dry_run).await,
        ModelsCmd::Remove {
            model,
            yes,
            dry_run,
            ..
        } => remove(config, &model, yes, dry_run.dry_run).await,
        ModelsCmd::Use {
            model,
            force,
            detach,
            engine
        } => switch_model(config, model, force, detach, engine).await,
        ModelsCmd::Restart => restart(config).await,
        ModelsCmd::Npu(npu_cmd) => execute_npu(config, npu_cmd).await,
        ModelsCmd::Status(json) => {
            if json.json {
                show_status_json(config).await
            } else {
                show_status(config).await
            }
        }
        ModelsCmd::Unused {
            json,
            limit
        } => {
            if json.json {
                show_unused_json(config, limit.limit)
            } else {
                show_unused(config)
            }
        }
        ModelsCmd::Detail {
            model,
            json
        } => {
            if json.json {
                detail_model_json(config, model).await
            } else {
                detail_model(config, model).await
            }
        }
    }
}

/// Install the model the name picks: a registry key or an added model.
///
/// # Errors
///
/// Returns an error when the name matches no model or the install fails.
async fn install(config: &Config, name: &str, yes: bool, dry_run: bool) -> AppResult<()> {
    if let Ok(key) = name.parse::<crate::registry::ModelKey>() {
        return install_model(config, key, yes, dry_run).await;
    }
    match find(name) {
        Some(entry) => install_local_model(config, &entry, yes, dry_run).await,
        None => Err(crate::error::AppError::ModelNotFound {
            key: format!(
                "model not found: {name} — xenon model list shows the models, \
xenon model add brings new ones"
            )
        })
    }
}

/// Remove a model by its name: a registry key or an added model.
///
/// # Errors
///
/// Returns an error when the model does not exist or the removal fails.
async fn remove(config: &Config, name: &str, yes: bool, dry_run: bool) -> AppResult<()> {
    if let Ok(key) = name.parse::<crate::registry::ModelKey>() {
        return remove_model(config, key, yes, dry_run).await;
    }
    match find(name) {
        Some(entry) => remove_local_model(config, &entry, yes, dry_run).await,
        None => Err(crate::error::AppError::ModelNotFound {
            key: format!(
                "model not found: {name} — xenon model list shows the models, \
xenon model add brings new ones"
            )
        })
    }
}

/// Restart the running model, or the last used one, and wait until it answers.
///
/// # Errors
///
/// Returns an error when no model exists to restart or the restart fails.
pub async fn restart(config: &Config) -> AppResult<()> {
    let running = running_model_key_async().await?;
    let target =
        running
            .or_else(last_used_model)
            .ok_or_else(|| crate::error::AppError::Generic {
                message: "Nothing to restart. Start a model: `xenon model use <model>`"
                    .to_string()
            })?;
    stop_server().await?;
    switch_model(
        config,
        Some(target.to_string()),
        true,
        false,
        crate::cli::args::server::EngineKnobs::default()
    )
    .await
}

/// Print the report of what this machine holds and does not use.
///
/// # Errors
///
/// Returns an error when the models folder the settings name does not exist.
fn show_unused(config: &Config) -> AppResult<()> {
    let colors = scheme();
    let artifacts = unused::collect(config, &state::state_file_path())?;
    heading(colors, "Unused — what this machine does not use");
    let mut out = BufWriter::new(stdout().lock());
    let _ = writeln!(
        out,
        "  {}",
        colors.colorize("dim", &unused::models_root(config).display().to_string())
    );
    if artifacts.is_empty() {
        let _ = out
            .write_all("  nothing — every file under this folder serves the model\n".as_bytes());
        let _ = out.flush();
        hint("Next: what the machine serves — `xenon model status`");
        return Ok(());
    }
    for artifact in &artifacts {
        let _ = writeln!(
            out,
            "  {path:<44}  {size:>6}  {}",
            artifact.reason.words(),
            path = colors.colorize("cyan", &format!("{:<44}", artifact.path.display())),
            size = colors.colorize("green", &format!("{:>6}", gib_of(artifact.bytes)))
        );
    }
    let total: u64 = artifacts
        .iter()
        .map(|artifact| gibibytes(artifact.bytes))
        .sum();
    let _ = writeln!(
        out,
        "  {}",
        colors.colorize(
            "bold",
            &format!("Removes nothing. Removing them frees {total} GiB.")
        )
    );
    let _ = out.flush();
    hint("Next: what the machine serves — `xenon model status`");
    Ok(())
}

/// Print the unused report as one JSON document.
///
/// # Errors
///
/// Returns an error when the models folder the settings name cannot be read.
fn show_unused_json(config: &Config, limit: Option<usize>) -> AppResult<()> {
    let document = unused::collect(config, &state::state_file_path())
        .map(|artifacts| unused_document(&artifacts, limit));
    print_json_result(document)?;
    hint_stderr("Next: what the machine serves — `xenon model status`");
    Ok(())
}

/// Print the model report.
///
/// # Errors
///
/// Returns an error when the model state cannot be read.
async fn show_status(config: &Config) -> AppResult<()> {
    let colors = scheme();
    let status = collect_status(config).await?;
    let mut out = stdout().lock();
    let _ = writeln!(
        out,
        "{}",
        colors.colorize("bold", "Models — what the server serves")
    );
    field(
        "Running",
        &status.running.map_or_else(
            || "none — the server runs without a model or is down".to_string(),
            |key| format!("{key} — {}", key.display_label())
        )
    );
    field(
        "Last used",
        &status
            .last_used
            .map_or_else(|| "none".to_string(), |key| key.display_label())
    );
    if let Some(freshness) = status.freshness {
        let line = match freshness.as_str() {
            "current" => {
                colors.colorize("green", "current — the same as the listing on Hugging Face")
            }
            "changed" => colors.colorize(
                "yellow",
                "changed upstream — run `xenon upgrade --models` to repair"
            ),
            other => other.to_string()
        };
        field("Model files", &line);
    }
    if status.sidecars.is_empty() {
        field(
            "NPU models",
            &colors.colorize("yellow", "none resident — they load on first use")
        );
    } else {
        field(
            "NPU models",
            &colors.colorize("green", &status.sidecars.join(", "))
        );
    }
    if !status.npu_named {
        field(
            "NPU configured",
            &colors.colorize("yellow", "HALOGEN_NPU_MODELS names nothing")
        );
    }
    let _ = out.write_all(b"\n");
    hint("Next: load the selected — `xenon model use <model>`, the table — `xenon model list`");
    Ok(())
}

/// Print the model report as one JSON document.
///
/// # Errors
///
/// Returns an error when the model state cannot be read.
async fn show_status_json(config: &Config) -> AppResult<()> {
    let document = collect_status(config)
        .await
        .map(|status| model_status_document(&status));
    print_json_result(document)?;
    hint_stderr(
        "Next: load the selected — `xenon model use <model>`, the table — `xenon model list`"
    );
    Ok(())
}

/// Show detailed model info.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined.
async fn detail_model(config: &Config, model: ModelKey) -> AppResult<()> {
    let colors = scheme();
    let registry = ModelRegistry::from_key(model);
    let dir = model_dir(model, config);
    let state = model_state(model, config);
    let running = running_model_key_async().await? == Some(model);
    let mut out = BufWriter::new(stdout().lock());
    let _ = writeln!(
        out,
        "Model — {}",
        colors.colorize("bold", &registry.label.to_string())
    );
    let _ = out.flush();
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
    field(
        "Source",
        &model
            .source_repo()
            .map_or_else(|| "—".to_string(), |repo| format!("huggingface.co/{repo}"))
    );
    if model == ModelKey::Qwen {
        let _ = out.write_all(b"\n");
        let _ = out.flush();
        bold_field(colors, "NPU models", "the ones HALOGEN_NPU_MODELS names");
        if let Some(npu_models) = &config.halogen_npu_models {
            for name in npu_models.split(',') {
                let name = name.trim();
                if !name.is_empty() {
                    let _ = writeln!(out, "    {name}");
                }
            }
        } else {
            let _ = writeln!(out, "    {}", colors.colorize("dim", "none named"));
        }
    }
    let _ = out.write_all(b"\n");
    let _ = out.flush();
    Ok(())
}

/// Print the model detail as one JSON document.
///
/// # Errors
///
/// Returns an error when the running model cannot be determined.
async fn detail_model_json(config: &Config, model: ModelKey) -> AppResult<()> {
    let registry = ModelRegistry::from_key(model);
    let dir = model_dir(model, config);
    let state = model_state(model, config);
    let running = running_model_key_async().await? == Some(model);
    let size = state.on_disk().then(|| model_size_human(&model, config));
    let download_size = (!state.on_disk()).then(|| estimate_download_size(model, config));
    let npu_models = (model == ModelKey::Qwen).then(|| {
        config
            .halogen_npu_models
            .as_deref()
            .map_or_default(|named| {
                named
                    .split(',')
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(String::from)
                    .collect()
            })
    });
    let detail = ModelDetail {
        key: model.as_str().to_string(),
        label: registry.label.to_string(),
        state,
        running,
        directory: dir.display().to_string(),
        version: registry.image.clone(),
        context: registry.context,
        size,
        download_size,
        source: model
            .source_repo()
            .map(|repo| format!("huggingface.co/{repo}")),
        npu_models
    };
    print_json_result(Ok(model_detail_document(&detail)))
}
