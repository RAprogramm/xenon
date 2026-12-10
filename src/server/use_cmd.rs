// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Use/switch model — start selected model and wait until it answers.

use std::path::{Path, PathBuf};

use crate::{
    cli::output::info,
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
    /// The model to start: a key, or the number of the picker table.
    pub model:  Option<String>,
    pub force:  bool,
    pub detach: bool,
    pub engine: EngineOptions
}

/// The models that are on disk, in the registry order.
fn installed_models(config: &Config) -> Vec<ModelKey> {
    crate::registry::MODEL_KEYS
        .iter()
        .copied()
        .filter(|key| crate::registry::model_installed(*key, config))
        .collect()
}

/// Use/switch to a model.
///
/// Without a model the last used one starts when it is on disk; a terminal
/// gets the picker, a script gets the table and the hints.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn use_model(config: &Config, options: UseOptions) -> AppResult<()> {
    let target = if let Some(spec) = options.model.as_deref() {
        resolve_model(config, spec)?
    } else {
        if let Some(running) = running_model_key()? {
            info(&format!(
                "{} is already running. Restart it: `hfs model use --force`",
                running.label()
            ));
            return Ok(());
        }

        let last = crate::server::last_used_model()
            .filter(|key| crate::registry::model_installed(*key, config));
        if let Some(last) = last {
            last
        } else {
            show_current_and_models(config).await?;
            match pick_interactively(config)? {
                Some(picked) => picked,
                None => return Ok(())
            }
        }
    };

    start_target(config, target, &options).await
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

    prepare_switch(&registry, target, port, &api_key, options.force).await?;

    set_last_used_model(target)?;

    let _ = crate::integrations::opencode::sync_opencode_config(
        config,
        crate::integrations::opencode::SyncAction::Sync,
        Some(&target.to_string())
    );

    print_start_update_hints(target);

    info(&format!(
        "Starting {target}... waiting for it to answer (a cold start may take a few minutes)."
    ));

    let log_file = start_log_file(target)?;
    let pid = spawn_start(target, options.engine, &log_file)?;
    wait_for_answer(target, &registry, port, &api_key, pid, &log_file).await
}

/// The model a bare `model use` names.
///
/// A number picks the row of the picker table, a key parses directly,
/// anything else is an error that shows the table.
///
/// # Errors
///
/// Returns an error when the spec names no known model.
fn resolve_model(config: &Config, spec: &str) -> AppResult<ModelKey> {
    if let Ok(key) = spec.parse::<ModelKey>() {
        return Ok(key);
    }

    if let Ok(number) = spec.parse::<usize>()
        && number > 0
    {
        let installed = installed_models(config);
        if let Some(key) = installed.get(number - 1) {
            return Ok(*key);
        }
    }

    Err(AppError::Generic {
        message: format!(
            "`{spec}` names no model. Use a key (see `hfs model list`) or the number of the \
             picker table."
        )
    })
}

/// The model a terminal picks by hand.
///
/// Prints the installed models with numbers and reads the choice. A script
/// without a terminal gets `None`.
///
/// # Errors
///
/// Returns an error when the choice cannot be read.
fn pick_interactively(config: &Config) -> AppResult<Option<ModelKey>> {
    use std::io::Write as _;

    if !atty::is(atty::Stream::Stdin) {
        return Ok(None);
    }

    let installed = installed_models(config);
    if installed.is_empty() {
        return Ok(None);
    }

    println!();
    for (index, key) in installed.iter().enumerate() {
        println!("{:>3}) {key} — {}", index + 1, key.label());
    }
    print!("Number or name: ");
    std::io::stdout().flush()?;

    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let choice = line.trim();
    if choice.is_empty() {
        return Ok(None);
    }

    Ok(Some(resolve_model(config, choice)?))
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
/// # Errors
///
/// Returns an error when the operation fails.
async fn prepare_switch(
    registry: &crate::registry::models::ModelRegistry,
    target: ModelKey,
    port: u16,
    api_key: &str,
    force: bool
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
                )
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
                )
            });
        }

        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

async fn show_current_and_models(config: &Config) -> AppResult<()> {
    use crate::cli::output::{field, heading, scheme};

    let colors = scheme();
    heading(colors, "Models — the ones this machine knows");

    let running = running_model_key()?;
    field(
        "Running now",
        &running.map_or_else(
            || "none".to_string(),
            |key| format!("{} ({})", key, key.label())
        )
    );
    field(
        "Last used",
        &crate::server::last_used_model()
            .map_or_else(|| "none".to_string(), |key| key.to_string())
    );

    println!();
    crate::models::table::print_models_table(
        config,
        crate::cli::args::ModelFilter::All,
        crate::cli::args::GroupBy::Type,
        crate::cli::args::SortBy::Name,
        false,
        false,
        colors
    )
    .await?;
    println!();
    crate::cli::output::info("Start a model: `hfs model use` — or with a name, or a number");
    crate::cli::output::info("The NPU models: `hfs npu list`, `hfs npu status`, `hfs npu check`");
    crate::cli::output::info("The catalog: `hfs model list` — `hfs model --help` has the rest");

    Ok(())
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
            "Update available: image {image} (local v{local_v}, upstream v{upstream_v}). Run: hfs upgrade --engine"
        ));
    }

    if model == ModelKey::Qwen
        && let Ok(Some(freshness)) = crate::weights::weights_fresh(
            &crate::registry::model_dir(model, &Config::default()),
            false,
            &crate::weights::selected_checkpoint(&Config::default())
        )
        && freshness == "changed"
    {
        info("Update available: qwen weights changed upstream. Run: hfs upgrade --models");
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
