// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The use flow: pick the target, stop what runs, start the model. The
//! switch runs inside one `switch` span carrying the model it switches to
//! and the model it switches from, so the journal records the start and the
//! end of every switch with both ends of the change.

use std::str::FromStr;

use tracing::Instrument;

use super::{
    launch::{spawn_start, wait_for_answer},
    options::UseOptions,
    selection::{Target, print_start_update_hints, resolve_model}
};
use crate::{
    cli::output::{info, scheme, warn},
    config::Config,
    error::{AppError, AppResult},
    integrations::claude::sync_claude_config,
    podman::{container_running_async, pull_image_if_missing, run_container_command},
    registry::{LocalModel, local::load, model_dir, model_state, models::ModelKey},
    server::{
        RunOptions, added_resident, check_machine, check_serve_floor, container_running,
        crash_guard::guard, last_used_name, log_dir, model_stop_name, new_log_file, run_model,
        running_model_key, running_model_name_async, search_down, server_answers,
        server_without_checkpoint, set_last_used_model, set_last_used_name, spawn_search_when_up,
        stop_model, trim_run_logs
    },
    weights::{
        loom_package_dir, loom_package_name, refuse_embedding_package, refuse_package_without_id
    }
};

/// Use a model: choose it and load it into the server.
///
/// Without a model the last used one starts; when nothing was used yet, the
/// command reports the models that are available to use: the installed ones,
/// with the current choice marked. A name selects the model and loads it; an
/// ambiguous name is rejected with the matches. An added model starts from
/// its own weights folder in the main container.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn use_model(config: &Config, options: UseOptions) -> AppResult<()> {
    let spec = options.model.clone().or_else(last_used_name);
    let Some(spec) = spec else {
        show_available(config).await?;
        return Ok(());
    };
    let target = resolve_model(&spec)?;
    guard(&target.name())?;
    let to = target.name();
    let span = tracing::info_span!("switch", to = %to, from = tracing::field::Empty);
    async {
        tracing::info!(model = %to, "the switch to the model begins");
        start_target(config, target, &options).await
    }
    .instrument(span)
    .await
}

/// The models that are available to use, with the current choice marked.
///
/// # Errors
///
/// Returns an error when the state cannot be read.
async fn show_available(config: &Config) -> AppResult<()> {
    use crate::cli::output::hint;
    let colors = scheme();
    let running = running_model_name_async().await?;
    let selected = last_used_name();
    crate::term_out!("{}", colors.colorize("bold", "Models — available to use"));
    for key in crate::registry::MODEL_KEYS {
        if model_state(*key, config) != crate::registry::ModelState::Complete {
            continue;
        }
        let state = if running.as_deref() == Some(key.as_str()) {
            colors.colorize("green", "● in use")
        } else if selected.as_deref() == Some(key.as_str()) {
            colors.colorize("yellow", "★ selected")
        } else {
            colors.colorize("dim", "○ installed")
        };
        crate::term_out!("{key:<12} {state}  {}", key.display_label());
    }
    for entry in load().unwrap_or_default() {
        if !entry.dir(config).exists() {
            continue;
        }
        let state = if running.as_deref() == Some(entry.model.key.as_str()) {
            colors.colorize("green", "● in use")
        } else if selected.as_deref() == Some(entry.model.key.as_str()) {
            colors.colorize("yellow", "★ selected")
        } else {
            colors.colorize("dim", "○ installed")
        };
        crate::term_out!("{:<12} {state}  {}", entry.model.key, entry.model.label);
    }
    hint("Load one: `xenon model use <model>` — the name completes on TAB.");
    Ok(())
}

/// Start one model: detached runner when asked, the spawn-and-wait flow
/// otherwise.
///
/// The record of the last used model follows a start that landed. Writing it on
/// intent left the record naming a model the server never loaded, and every
/// reader of that record repeated the wrong name.
///
/// # Errors
///
/// Returns an error when the operation fails.
async fn start_target(config: &Config, target: Target, options: &UseOptions) -> AppResult<()> {
    match target {
        Target::Stock(key) => start_stock(config, key, options).await,
        Target::Added(entry) => start_added(config, &entry, options).await
    }
}

/// Start a stock registry model.
///
/// When the configured checkpoint names a Loom program package, the package
/// starts instead of the stock weights: no install check, the package name
/// shows, and the wait allows for the compile the first start runs. A package
/// that names no model id, and one Halogen Flash does not serve, stop the
/// start here, before the runner spawns.
///
/// # Errors
///
/// Returns an error when the start fails.
async fn start_stock(config: &Config, target: ModelKey, options: &UseOptions) -> AppResult<()> {
    let package = loom_package_dir(config);
    if let Some(dir) = &package {
        refuse_package_without_id(config, dir)?;
        refuse_embedding_package(dir)?;
    }
    if options.detach {
        let started = run_model(
            config,
            RunOptions {
                model:  target,
                engine: options.engine
            }
        )
        .await;
        if started.is_ok() {
            set_last_used_model(target)?;
        }
        return started;
    }
    let registry = crate::registry::models::ModelRegistry::from_key(target);
    if package.is_none() {
        ensure_installed(&registry, target, config)?;
    }
    let port = server_port(config)?;
    let api_key = config.api_key_or_empty();
    if prepare_switch(&registry, target, port, &api_key, options.force).await? {
        set_last_used_model(target)?;
        return Ok(());
    }
    print_start_update_hints(config, target);
    if package.is_some() {
        info(
            "Starting the Loom program — the first start compiles it and takes longer than a later one."
        );
    } else {
        info(&format!(
            "Starting {target}... waiting for it to answer (a cold start may take a few minutes)."
        ));
    }
    let log_file = new_log_file(&format!("start-{target}"))?;
    trim_run_logs(&log_dir())?;
    let name = target.to_string();
    let label = match &package {
        Some(dir) => loom_package_name(config, dir),
        None => registry.key.display_label()
    };
    let mut child = spawn_start(&name, options.engine, &log_file)?;
    let started = wait_for_answer(
        &name,
        &label,
        port,
        &api_key,
        &mut child,
        &log_file,
        package.is_some()
    )
    .await;
    if started.is_ok() {
        set_last_used_model(target)?;
        if let Err(error) = sync_claude_config(config) {
            warn(&format!(
                "The Claude Code settings were not updated: {error}"
            ));
        }
    }
    started
}

/// Start an added model from its own weights folder.
///
/// The model runs in the main container: its folder mounts where the engine
/// reads models and the checkpoint its catalog entry names is the one the
/// server loads. The last-used record follows a start that landed, as with
/// the stock models.
///
/// # Errors
///
/// Returns an error when the model is not installed or the start fails.
async fn start_added(config: &Config, entry: &LocalModel, options: &UseOptions) -> AppResult<()> {
    let name = entry.model.key.clone();
    config.validate_for_start()?;
    check_machine(config)?;
    if !entry.dir(config).exists() {
        return Err(AppError::ModelNotInstalled {
            message: format!(
                "{} is not installed — install it: `xenon model install {name}`",
                entry.model.label
            )
        });
    }
    if !entry.is_downloaded(config) {
        return Err(AppError::ModelNotInstalled {
            message: format!(
                "{} has incomplete model files — resume the download: `xenon model install {name}`",
                entry.model.label
            )
        });
    }
    check_serve_floor(config, added_resident(entry))?;
    if options.detach {
        let started = run_added(config, entry);
        if started.is_ok() {
            set_last_used_name(&name)?;
        }
        return started;
    }
    let port = server_port(config)?;
    let api_key = config.api_key_or_empty();
    let running = running_model_name_async().await?;
    if let Some(running_name) = running.as_deref() {
        tracing::Span::current().record("from", tracing::field::display(running_name));
    }
    if container_running(crate::registry::MAIN_CONTAINER) {
        if !options.force
            && running.as_deref() == Some(name.as_str())
            && server_answers(port, &api_key).await?
        {
            info(&format!(
                "{} is already running (no changes).",
                entry.model.label
            ));
            info(&format!("Restart it: xenon model use {name} --force"));
            return Ok(());
        }
        info(&format!(
            "Stopping the running server — {} needs its port...",
            entry.model.label
        ));
        stop_model(crate::registry::MAIN_CONTAINER)?;
    } else if let Some(running) = running.as_deref()
        && running != name
    {
        let running_container = ModelKey::from_str(running)
            .map_or(crate::registry::MAIN_CONTAINER, |key| key.container_name());
        info(&format!(
            "Stopping {running} — {} needs its port...",
            entry.model.label
        ));
        stop_model(running_container)?;
    }
    info(&format!(
        "Starting {}... waiting for it to answer (a cold start may take a few minutes).",
        entry.model.label
    ));
    let log_file = new_log_file(&format!("start-{name}"))?;
    trim_run_logs(&log_dir())?;
    let mut child = spawn_start(&name, options.engine, &log_file)?;
    let started = wait_for_answer(
        &name,
        &entry.model.label,
        port,
        &api_key,
        &mut child,
        &log_file,
        false
    )
    .await;
    if started.is_ok() {
        set_last_used_name(&name)?;
        if let Err(error) = sync_claude_config(config) {
            warn(&format!(
                "The Claude Code settings were not updated: {error}"
            ));
        }
    }
    started
}

/// Run an added model in this process until its container exits.
///
/// # Errors
///
/// Returns an error when the image cannot be fetched or the container fails.
fn run_added(config: &Config, entry: &LocalModel) -> AppResult<()> {
    let spec = crate::registry::ContainerSpec::for_local_model(entry, config)?;
    pull_image_if_missing(
        &spec.image,
        &format!("The server is not here yet; fetching {} ...", spec.image)
    )?;
    let search = spawn_search_when_up(config, &spec.name);
    if let Err(error) = run_container_command(&spec.to_command()) {
        search.abort();
        search_down();
        return Err(error);
    }
    drop(search);
    Ok(())
}

/// Report the model that is not installed yet.
///
/// # Errors
///
/// Returns an error when the model is not installed.
fn ensure_installed(
    registry: &crate::registry::models::ModelRegistry,
    target: ModelKey,
    config: &Config
) -> AppResult<()> {
    let dir = model_dir(target, config);
    if dir.exists() || registry.create_dir {
        return Ok(());
    }
    let shown = dir
        .strip_prefix(dirs::home_dir().unwrap_or_default())
        .unwrap_or(&dir);
    Err(AppError::ModelNotInstalled {
        message: format!(
            "{} is not installed in {}",
            registry.key.display_label(),
            shown.display()
        )
    })
}

/// The port the server answers on.
///
/// # Errors
///
/// Returns an error when the configuration holds no port.
fn server_port(config: &Config) -> AppResult<u16> {
    let port = config.server_port();
    if port == 0 {
        return Err(AppError::ConfigInvalid {
            path:   config
                .source_path
                .as_ref()
                .map_or_default(|source| source.display().to_string()),
            reason: "PORT not set".to_string()
        });
    }
    Ok(port)
}

/// Stop what runs now, so the target model can take the port.
///
/// # Returns
///
/// `true` when the target already serves the port and no start is needed.
///
/// # Errors
///
/// Returns an error when the operation fails.
async fn prepare_switch(
    registry: &crate::registry::models::ModelRegistry,
    target: ModelKey,
    port: u16,
    api_key: &str,
    force: bool
) -> AppResult<bool> {
    let container = registry.container.clone();
    if container_running_async(&container).await? {
        let inspect = tokio::task::spawn_blocking({
            let container = container.clone();
            move || {
                (
                    server_without_checkpoint(&container),
                    running_model_key().ok().flatten()
                )
            }
        })
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the server state check failed: {error}")
        })?;
        let checkpointless = inspect.0;
        let running = if checkpointless { None } else { inspect.1 };
        if !checkpointless
            && !force
            && running == Some(target)
            && server_answers(port, api_key).await?
        {
            info(&format!(
                "{} is already running (no changes).",
                registry.key.display_label()
            ));
            info(&format!("Restart it: xenon model use {target} --force"));
            return Ok(true);
        }
        if checkpointless {
            info(&format!(
                "The server runs without a model. Stopping it and starting {}...",
                registry.key.display_label()
            ));
        } else if force {
            info(&format!("Restarting {}...", registry.key.display_label()));
        } else if let Some(key) = running {
            tracing::Span::current().record("from", tracing::field::display(key.as_str()));
            info(&format!(
                "Stopping {} — {} needs its port...",
                model_stop_name(&container, &key.display_label()),
                registry.key.display_label()
            ));
        }
        stop_model(&container)?;
    } else if let Some(running) = running_model_key()?
        && running != target
    {
        let running_container = running.container_name();
        let running_label = running.display_label();
        tracing::Span::current().record("from", tracing::field::display(running.as_str()));
        info(&format!(
            "Stopping {} — {} needs its port...",
            model_stop_name(running_container, &running_label),
            registry.key.display_label()
        ));
        stop_model(running_container)?;
    }
    Ok(false)
}
