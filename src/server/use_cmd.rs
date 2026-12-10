// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Use/switch model — start selected model and wait until it answers.

use std::path::{Path, PathBuf};

use crate::{
    cli::output::{info, scheme},
    config::Config,
    error::{AppError, AppResult},
    registry::models::ModelKey,
    server::{
        container_running, detached_alive, model_stop_name, running_model_key,
        server_without_checkpoint, set_last_used_model, stop_model
    }
};

/// The engine options a model start carries.
#[derive(Debug, Clone, Copy, Default)]
pub struct EngineOptions {
    /// Save the engine output to a log file.
    pub log:     bool,
    /// Force the 8-bit KV cache for this start.
    pub lowvram: bool
}

/// Options for use command.
#[derive(Debug, Clone, Default)]
pub struct UseOptions {
    /// The model to load: a key, unambiguous.
    pub model:  Option<String>,
    pub force:  bool,
    pub detach: bool,
    pub engine: EngineOptions
}

/// Use a model: choose it and load it into the server.
///
/// Without a model the command reports the models that are available to use:
/// the installed ones, with the current choice marked. A name selects the
/// model and loads it; an ambiguous name is rejected with the matches.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn use_model(config: &Config, options: UseOptions) -> AppResult<()> {
    let Some(spec) = options.model.as_deref() else {
        show_available(config)?;
        return Ok(());
    };

    let target = resolve_model(spec)?;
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
        if !crate::registry::model_installed(*key, config) {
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

    hint("Load one: `hfs model use <model>` — the name completes on TAB.");
    Ok(())
}

/// The model a spec names.
///
/// A prefix that matches several keys is rejected with the matches, so `qwen`
/// cannot sneak in once `qwen4-35b` exists.
///
/// # Errors
///
/// Returns an error when the spec names no model or is ambiguous.
pub fn resolve_model(spec: &str) -> AppResult<ModelKey> {
    let matches: Vec<ModelKey> = crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| key.as_str().starts_with(spec))
        .collect();
    match matches.len() {
        1 => Ok(matches[0]),
        _ => Err(AppError::Generic {
            message: format!(
                "`{spec}` is ambiguous: {} — name the model in full",
                matches
                    .iter()
                    .map(ModelKey::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
    }
}

/// Start one model: detached runner when asked, the spawn-and-wait flow
/// otherwise.
///
/// # Errors
///
/// Returns an error when the operation fails.
async fn start_target(config: &Config, target: ModelKey, options: &UseOptions) -> AppResult<()> {
    if options.detach {
        return crate::server::run_model(
            config,
            crate::server::RunOptions {
                model:          target,
                log:            options.engine.log,
                lowvram:        options.engine.lowvram,
                explicit_model: true
            }
        )
        .await;
    }

    let registry = crate::registry::models::ModelRegistry::from_key(target);
    ensure_installed(&registry, target, config)?;
    let port = server_port(config)?;
    let api_key = config.halogen_api_key.clone().unwrap_or_default();

    if prepare_switch(&registry, target, port, &api_key, options.force).await? {
        return Ok(());
    }

    set_last_used_model(target)?;

    let _ = crate::integrations::opencode::sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Sync,
        Some(&target.to_string())
    );

    print_start_update_hints(config, target);

    info(&format!(
        "Starting {target}... waiting for it to answer (a cold start may take a few minutes)."
    ));

    let log_file = start_log_file(target)?;
    let pid = spawn_start(target, options.engine, &log_file)?;
    wait_for_answer(target, &registry, port, &api_key, pid, &log_file).await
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
    let dir = crate::registry::model_dir(target, config);
    if dir.exists() || registry.create_dir {
        return Ok(());
    }

    let shown = dir
        .strip_prefix(dirs::home_dir().unwrap_or_default())
        .unwrap_or(&dir);
    Err(AppError::Generic {
        message: format!("{} is not installed in {}", registry.label, shown.display())
    })
}

/// The port the server answers on.
///
/// # Errors
///
/// Returns an error when the configuration holds no port.
fn server_port(config: &Config) -> AppResult<u16> {
    let port = config.get::<u16>("PORT", "PORT", 8731);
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
            info(&format!("Restart it: hfs model use {target} --force"));
            return Ok(true);
        }
        if checkpointless {
            info(&format!(
                "The server runs without a checkpoint. Stopping it and starting {}...",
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

/// The log file the background start writes to.
///
/// # Errors
///
/// Returns an error when the log file cannot be created.
fn start_log_file(target: ModelKey) -> AppResult<PathBuf> {
    let directory = crate::server::log_dir();
    std::fs::create_dir_all(&directory)?;
    Ok(directory.join(format!(
        "start-{}-{}.log",
        target,
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S")
    )))
}

/// Start the model in the background.
///
/// # Arguments
///
/// * `target` — the model the child runs.
/// * `engine` — the engine options the child carries.
/// * `log_file` — the file the child output lands in.
///
/// # Errors
///
/// Returns an error when the process cannot be started.
fn spawn_start(target: ModelKey, engine: EngineOptions, log_file: &Path) -> AppResult<u32> {
    let log_file_out = std::fs::File::create(log_file)?;
    let log_file_err = log_file_out.try_clone()?;
    let binary = std::env::current_exe()?;
    let mut arguments = vec![
        "model".to_string(),
        "use".to_string(),
        target.to_string(),
        "--detach".to_string(),
    ];
    if engine.log {
        arguments.push("--log".to_string());
    }
    if engine.lowvram {
        arguments.push("--lowvram".to_string());
    }
    let child = std::process::Command::new(binary)
        .args(&arguments)
        .stdout(std::process::Stdio::from(log_file_out))
        .stderr(std::process::Stdio::from(log_file_err))
        .spawn()?;

    Ok(child.id())
}

/// Wait until the model answers, or report why it does not.
///
/// # Errors
///
/// Returns an error when the model does not answer in time.
async fn wait_for_answer(
    target: ModelKey,
    registry: &crate::registry::models::ModelRegistry,
    port: u16,
    api_key: &str,
    pid: u32,
    log_file: &Path
) -> AppResult<()> {
    let started = std::time::Instant::now();
    let ready_timeout = std::env::var("READY_TIMEOUT")
        .unwrap_or_else(|_| "300".to_string())
        .parse()
        .unwrap_or(300);

    loop {
        if server_answers(port, api_key).await? {
            let answer = server_first_model(port, api_key).await?;
            info(&format!(
                "Live: {} (switched to {})",
                answer.unwrap_or_else(|| target.to_string()),
                registry.label
            ));
            return Ok(());
        }

        if !detached_alive(pid) {
            let log_tail = read_log_tail(log_file, 12);
            return Err(AppError::Generic {
                message: format!(
                    "The start stopped before the model answered. Last lines:\n{}\nFull log: {}",
                    log_tail,
                    log_file.display()
                )
            });
        }

        if started.elapsed().as_secs() >= ready_timeout {
            let log_tail = read_log_tail(log_file, 12);
            return Err(AppError::Generic {
                message: format!(
                    "{} did not answer within {}s. It is still coming up. Last lines:\n{}\nFull log: {}",
                    registry.label,
                    ready_timeout,
                    log_tail,
                    log_file.display()
                )
            });
        }

        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

async fn server_answers(port: u16, api_key: &str) -> AppResult<bool> {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    Ok(req.send().await.is_ok_and(|r| r.status().is_success()))
}

async fn server_first_model(port: u16, api_key: &str) -> AppResult<Option<String>> {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    let response = req.send().await?;
    if !response.status().is_success() {
        return Ok(None);
    }

    let json: serde_json::Value = response.json().await?;
    Ok(json
        .get("data")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|m| m.get("id"))
        .and_then(|v| v.as_str())
        .map(String::from))
}

fn print_start_update_hints(config: &Config, model: ModelKey) {
    if let Some(verdict) = crate::registry::upstream::engine_update_available(config) {
        info(&verdict);
    }

    let freshness = crate::weights::weights_fresh(
        &crate::registry::model_dir(model, config),
        config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false),
        &crate::weights::selected_checkpoint(config)
    );
    if let Ok(Some(freshness)) = freshness
        && freshness == "changed"
    {
        info("The model files changed upstream. Run: `hfs upgrade --models`");
    }
}

fn read_log_tail(path: &Path, lines: usize) -> String {
    use std::io::{BufRead, BufReader};
    let Some(file) = std::fs::File::open(path).ok() else {
        return String::new();
    };

    let reader = BufReader::new(file);
    let lines_vec: Vec<_> = reader.lines().map_while(Result::ok).collect();
    let mut result = Vec::new();
    for line in lines_vec.into_iter().rev().take(lines) {
        result.push(format!("  | {line}"));
    }
    result.reverse();
    result.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_use_options_default() {
        let opts = UseOptions::default();
        assert!(opts.model.is_none());
        assert!(!opts.force);
    }
}
