// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The use flow: pick the target, stop what runs, start the model.

use super::{
    launch::{spawn_start, wait_for_answer},
    options::UseOptions,
    selection::{print_start_update_hints, resolve_model},
};
use crate::{
    cli::output::{info, scheme},
    config::Config,
    error::{AppError, AppResult},
    registry::models::ModelKey,
    server::{
        RunOptions, container_running, model_stop_name, new_log_file, run_model,
        running_model_key, server_answers, server_without_checkpoint, set_last_used_model,
        stop_model,
    },
};

/// Use a model: choose it and load it into the server.
///
/// Without a model the last used one starts; when nothing was used yet, the
/// command reports the models that are available to use: the installed ones,
/// with the current choice marked. A name selects the model and loads it; an
/// ambiguous name is rejected with the matches.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn use_model(config: &Config, options: UseOptions) -> AppResult<()> {
    let spec = options
        .model
        .clone()
        .or_else(|| crate::server::last_used_model().map(|key| key.to_string()));
    let Some(spec) = spec else {
        show_available(config)?;
        return Ok(());
    };

    let target = resolve_model(&spec)?;
    start_target(config, target, &options).await
}

/// The models that are available to use, with the current choice marked.
///
/// # Errors
///
/// Returns an error when the state cannot be read.
fn show_available(config: &Config) -> AppResult<()> {
    use crate::cli::output::hint;

    let colors = scheme();
    let running = running_model_key()?;
    let selected = crate::server::last_used_model();

    println!("{}", colors.colorize("bold", "Models — available to use"));

    for key in crate::registry::MODEL_KEYS {
        if crate::registry::model_state(*key, config) != crate::registry::ModelState::Complete {
            continue;
        }
        let state = if running == Some(*key) {
            colors.colorize("green", "● in use")
        } else if selected == Some(*key) {
            colors.colorize("yellow", "★ selected")
        } else {
            colors.colorize("dim", "○ installed")
        };
        println!("{key:<12} {state}  {}", key.label());
    }

    hint("Load one: `xenon model use <model>` — the name completes on TAB.");
    Ok(())
}

/// Start one model: detached runner when asked, the spawn-and-wait flow
/// otherwise.
///
/// # Errors
///
/// Returns an error when the operation fails.
async fn start_target(config: &Config, target: ModelKey, options: &UseOptions) -> AppResult<()> {
    if options.detach {
        return run_model(
            config,
            RunOptions {
                model: target,
                log: options.engine.log,
                lowvram: options.engine.lowvram,
            },
        )
        .await;
    }

    let registry = crate::registry::models::ModelRegistry::from_key(target);
    ensure_installed(&registry, target, config)?;
    let port = server_port(config)?;
    let api_key = config.api_key_or_empty();

    if prepare_switch(&registry, target, port, &api_key, options.force).await? {
        return Ok(());
    }

    set_last_used_model(target)?;

    let _ = crate::integrations::opencode::sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Sync,
        Some(&target.to_string()),
    );

    print_start_update_hints(config, target);

    info(&format!(
        "Starting {target}... waiting for it to answer (a cold start may take a few minutes)."
    ));

    let log_file = new_log_file(&format!("start-{target}"))?;
    let mut child = spawn_start(target, options.engine, &log_file)?;
    let started = wait_for_answer(target, &registry, port, &api_key, &mut child, &log_file).await;
    if started.is_ok() {
        let _ = crate::integrations::claude::sync_claude_config(config).await;
    }
    started
}

/// Report the model that is not installed yet.
///
/// # Errors
///
/// Returns an error when the model is not installed.
fn ensure_installed(
    registry: &crate::registry::models::ModelRegistry,
    target: ModelKey,
    config: &Config,
) -> AppResult<()> {
    let dir = crate::registry::model_dir(target, config);
    if dir.exists() || registry.create_dir {
        return Ok(());
    }

    let shown = dir
        .strip_prefix(dirs::home_dir().unwrap_or_default())
        .unwrap_or(&dir);
    Err(AppError::Generic {
        message: format!("{} is not installed in {}", registry.label, shown.display()),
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
            path: config
                .source_path
                .as_ref()
                .map_or_default(|source| source.display().to_string()),
            reason: "PORT not set".to_string(),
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
    force: bool,
) -> AppResult<bool> {
    let container = registry.container.clone();

    if container_running(&container) {
        let checkpointless = server_without_checkpoint(&container);
        let running = if checkpointless {
            None
        } else {
            running_model_key()?
        };
        if !checkpointless
            && !force
            && running == Some(target)
            && server_answers(port, api_key).await?
        {
            info(&format!(
                "{} is already running (no changes).",
                registry.label
            ));
            info(&format!("Restart it: xenon model use {target} --force"));
            return Ok(true);
        }
        if checkpointless {
            info(&format!(
                "The server runs without a model. Stopping it and starting {}...",
                registry.label
            ));
        } else if force {
            info(&format!("Restarting {}...", registry.label));
        } else if let Some(key) = running {
            info(&format!(
                "Stopping {} — {} needs its port...",
                model_stop_name(&container, &key.label().to_string()),
                registry.label
            ));
        }
        stop_model(&container)?;
    } else if let Some(running) = running_model_key()?
        && running != target
    {
        let running_container = running.container_name();
        let running_label = running.label().to_string();
        info(&format!(
            "Stopping {} — {} needs its port...",
            model_stop_name(running_container, &running_label),
            registry.label
        ));
        stop_model(running_container)?;
    }

    Ok(false)
}
