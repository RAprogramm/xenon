// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Use/switch model — start selected model and wait until it answers.

use crate::cli::output::info;
use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::registry::MODEL_KEYS;
use crate::registry::models::ModelKey;
use crate::server::{
    container_running, detached_alive, model_stop_name, running_model_key,
    server_without_checkpoint, set_last_used_model, stop_model,
};
use std::path::{Path, PathBuf};

/// The engine options a model start carries.
#[derive(Debug, Clone, Copy, Default)]
pub struct EngineOptions {
    /// Save the engine output to a log file.
    pub log: bool,
    /// Force the 8-bit KV cache for this start.
    pub lowvram: bool,
}

/// Options for use command.
#[derive(Debug, Clone, Default)]
pub struct UseOptions {
    pub model: Option<ModelKey>,
    pub force: bool,
    pub detach: bool,
    pub engine: EngineOptions,
}

/// Use/switch to a model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn use_model(config: &Config, options: UseOptions) -> AppResult<()> {
    let Some(target) = options.model else {
        show_current_and_models(config).await?;
        return Ok(());
    };

    if options.detach {
        return crate::server::run_model(
            config,
            crate::server::RunOptions {
                model: target,
                log: options.engine.log,
                lowvram: options.engine.lowvram,
                explicit_model: true,
            },
        )
        .await;
    }

    let registry = crate::registry::models::ModelRegistry::from_key(target);
    ensure_installed(&registry, target, config)?;
    let port = server_port(config)?;
    let api_key = config.halogen_api_key.clone().unwrap_or_default();

    prepare_switch(&registry, target, port, &api_key, options.force).await?;

    set_last_used_model(target)?;

    let _ = crate::integrations::opencode::sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Sync,
        Some(&target.to_string()),
    );

    print_start_update_hints(target);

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
    let port = config.get::<u16>("PORT", "PORT", 8731);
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
/// # Errors
///
/// Returns an error when the operation fails.
async fn prepare_switch(
    registry: &crate::registry::models::ModelRegistry,
    target: ModelKey,
    port: u16,
    api_key: &str,
    force: bool,
) -> AppResult<()> {
    let container = registry.container.clone();

    if !force && container_running(&container) {
        if server_without_checkpoint(&container) {
            info(&format!(
                "The server runs without a checkpoint. Stopping it and starting {}...",
                registry.label
            ));
            stop_model(&container)?;
        } else if server_answers(port, api_key).await? {
            set_last_used_model(target)?;
            info(&format!(
                "{} is already running (no changes).",
                registry.label
            ));
            info(&format!("Restart it: hfs model use {target} --force"));
            return Ok(());
        }
    } else if force && container_running(&container) {
        info(&format!("Restarting {}...", registry.label));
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

    Ok(())
}

/// The log file the background start writes to.
///
/// # Errors
///
/// Returns an error when the log file cannot be created.
fn start_log_file(target: ModelKey) -> AppResult<PathBuf> {
    let directory = log_dir();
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
    log_file: &Path,
) -> AppResult<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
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
                ),
            });
        }

        if deadline.elapsed().as_secs() >= ready_timeout {
            let log_tail = read_log_tail(log_file, 12);
            return Err(AppError::Generic {
                message: format!(
                    "{} did not answer within {}s. It is still coming up. Last lines:\n{}\nFull log: {}",
                    registry.label,
                    ready_timeout,
                    log_tail,
                    log_file.display()
                ),
            });
        }

        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

async fn show_current_and_models(config: &Config) -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};

    heading(scheme(), "Models — the ones this machine knows");

    let running = running_model_key()?;
    field(
        "Running now",
        &running.map_or_else(
            || "none".to_string(),
            |key| format!("{} ({})", key, key.label()),
        ),
    );
    field(
        "Last used",
        &crate::server::last_used_model().map_or_else(|| "none".to_string(), |key| key.to_string()),
    );

    println!();
    print_models_table(config, "all")?;
    print_npu_models_table(config, "all").await?;
    println!();
    crate::cli::output::info("Start a model: `hfs model use <model>`");
    crate::cli::output::info("The NPU models: `hfs npu list`, `hfs npu status`, `hfs npu fetch`");
    crate::cli::output::info("The catalog: `hfs model list` — `hfs model --help` has the rest");

    Ok(())
}

fn print_models_table(config: &Config, filter: &str) -> AppResult<()> {
    let current = running_model_key()?.unwrap_or(ModelKey::Qwen);
    let last = crate::server::last_used_model();

    println!(
        "{:<10} {:<10} {:<9} {:<10} {:<8} NOTES",
        "MODEL", "INSTALLED", "RUNNING", "LAST_USED", "SIZE"
    );

    for key in MODEL_KEYS {
        let registry = crate::registry::models::ModelRegistry::from_key(*key);
        let dir = crate::registry::model_dir(*key, config);
        let installed = dir.exists() && dir.read_dir().is_ok_and(|mut d| d.next().is_some());
        let running = current == *key;
        let last_used = last.as_ref() == Some(key);

        let show = match filter {
            "installed" => installed,
            "available" | "not-installed" => !installed,
            "running" => running,
            _ => true,
        };

        if !show {
            continue;
        }

        let size = if installed {
            crate::registry::model_size_human(key, config)
        } else {
            "-".to_string()
        };

        let mut notes = registry.label.to_string();
        if let Some(img) = &registry.image {
            let note = format!(" · image={img}");
            notes.push_str(&note);
        } else {
            notes.push_str(" · image=config");
        }
        if !installed {
            let note = format!(
                " · path={}",
                dir.strip_prefix(dirs::home_dir().unwrap_or_default())
                    .unwrap_or(&dir)
                    .display()
            );
            notes.push_str(&note);
        }

        println!(
            "{:<10} {:<10} {:<9} {:<10} {:<8} {}",
            key,
            if installed { "yes" } else { "no" },
            if running { "yes" } else { "no" },
            if last_used { "yes" } else { "no" },
            size,
            notes
        );
    }

    Ok(())
}

async fn print_npu_models_table(config: &Config, filter: &str) -> AppResult<()> {
    let npu_dir = crate::registry::npu::npu_dir();
    let configured = crate::registry::npu::npu_models(config).unwrap_or_default();
    let loaded = served_sidecars_list(config).await?;

    let mut names = Vec::new();
    for name in configured.split(',') {
        let name = name.trim();
        if !name.is_empty() {
            names.push(name.to_string());
        }
    }

    if npu_dir.exists() {
        for entry in std::fs::read_dir(&npu_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }

    if names.is_empty() {
        return Ok(());
    }

    println!();
    println!("NPU models:");
    println!(
        "{:<28} {:<10} {:<8} {:<11} {:<8} PATH",
        "MODEL", "INSTALLED", "SERVED", "CONFIGURED", "SIZE"
    );

    for name in names {
        let path = npu_dir.join(&name);
        let installed = path.exists() && path.read_dir().is_ok_and(|mut d| d.next().is_some());
        let loaded = loaded.contains(&name);
        let is_configured = configured.split(',').any(|s| s.trim() == name);
        let size = if installed {
            crate::registry::model_size_human(&ModelKey::Qwen, config)
        } else {
            "-".to_string()
        };

        let show = match filter {
            "installed" => installed,
            "available" | "not-installed" => !installed,
            "running" => loaded,
            _ => true,
        };

        if !show {
            continue;
        }

        println!(
            "{:<28} {:<10} {:<8} {:<11} {:<8} {}",
            name,
            if installed { "yes" } else { "no" },
            if loaded { "yes" } else { "no" },
            if is_configured { "yes" } else { "no" },
            size,
            path.strip_prefix(dirs::home_dir().unwrap_or_default())
                .unwrap_or(&path)
                .display()
        );
    }

    Ok(())
}

async fn served_sidecars_list(config: &Config) -> AppResult<Vec<String>> {
    let port = config.get::<u16>("PORT", "PORT", 8731);
    let api_key = config.halogen_api_key.clone().unwrap_or_default();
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
        return Ok(Vec::new());
    }

    let json: serde_json::Value = response.json().await?;
    let health_url = format!("http://127.0.0.1:{port}/health");
    let mut health_req = client.get(&health_url);
    if !api_key.is_empty() {
        health_req = health_req.header("Authorization", format!("Bearer {api_key}"));
    }
    let health_json = match health_req.send().await {
        Ok(response) => response.json::<serde_json::Value>().await.ok(),
        Err(_) => None,
    };
    let main_model = health_json
        .as_ref()
        .and_then(|j| j.get("model"))
        .and_then(|v| v.as_str())
        .map(String::from);

    let mut sidecars = Vec::new();
    if let Some(data) = json.get("data").and_then(|v| v.as_array()) {
        for model in data {
            if let Some(id) = model.get("id").and_then(|v| v.as_str())
                && (main_model.as_deref() != Some(id)
                    || crate::registry::npu::npu_models(config).is_some_and(|s| s.contains(id)))
            {
                sidecars.push(id.to_string());
            }
        }
    }

    Ok(sidecars)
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

fn print_start_update_hints(model: ModelKey) {
    if let Some(ref image) = crate::registry::models::ModelRegistry::from_key(model).image
        && let Ok(local_v) = crate::config::images::image_version_local(image)
        && let Ok(upstream_v) = crate::config::images::image_version_upstream(image)
        && local_v != upstream_v
    {
        info(&format!(
            "Update available: image {image} (local v{local_v}, upstream v{upstream_v}). Run: hfs refresh"
        ));
    }

    if model == ModelKey::Qwen
        && let Ok(Some(freshness)) = crate::weights::weights_fresh(
            &crate::registry::model_dir(model, &Config::default()),
            false,
            &crate::weights::selected_checkpoint(&Config::default()),
        )
        && freshness == "changed"
    {
        info("Update available: qwen weights changed upstream. Run: hfs refresh --verify");
    }
}

fn log_dir() -> PathBuf {
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| PathBuf::from(".local/state"))
        .join("halogen-flash/logs")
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
