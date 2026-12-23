// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Preflight the machine and weights, then start the container.

use std::{
    io::{IsTerminal, Read, Seek, SeekFrom, stdin},
    path::{Path, PathBuf},
    process::{Command, Stdio}
};

use super::{connection::print_connection_info, signals::setup_signal_handlers};
use crate::{
    cli::output::info,
    config::Config,
    error::{AppError, AppResult},
    integrations::claude::sync_claude_config,
    podman::{container_rm, pull_image_if_missing, run_container_command, stderr_detail},
    preset::overlay,
    registry::{
        ContainerSpec, MAIN_CONTAINER,
        models::ModelKey,
        npu::{npu_device_for_container, npu_models}
    },
    server::{
        check_npu_weights, check_serve_floor, check_start_preflight, container_exists_async,
        container_running_async, log_dir, new_log_file, ready_timeout, record_launcher_stderr,
        search_down, server_without_checkpoint, spawn_search_when_up, status::server_status,
        stock_resident, stop_all_model_containers, stop_model, trim_run_logs, wait_until_answers
    },
    system::{check::enforce, machine::detect},
    weights::{
        CHECKPOINT_FILE_HT43, downloader::download_weights, quant_download_gib,
        selected_checkpoint, weights_check_auto, weights_remaining_gib
    }
};

/// Options for running a model.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub model:   ModelKey,
    pub log:     bool,
    pub lowvram: bool
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            model:   ModelKey::Qwen,
            log:     false,
            lowvram: false
        }
    }
}

/// Offer the download of the weights the disk misses.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `models_dir` — the folder that holds the weights.
/// * `vision` — whether the vision tower runs.
/// * `checkpoint` — the checkpoint the deployment uses.
/// * `weights_status` — the result of the weights check.
/// * `download_gib` — the size the download takes when the disk misses nothing.
///
/// # Returns
///
/// The size the download takes.
async fn offer_weights_download(
    config: &Config,
    models_dir: &Path,
    vision: bool,
    checkpoint: &str,
    weights_status: &crate::weights::checker::WeightsCheck,
    download_gib: u64
) -> AppResult<u64> {
    use crate::cli::output::{ask_yes_no, warn};
    if !weights_status.has_errors {
        return Ok(download_gib);
    }
    warn(&format!(
        "Some model files are missing in {}:",
        models_dir.display()
    ));
    weights_status.print_status();
    crate::term_err!();
    crate::term_err!("  A download resumes from what is already on disk.");
    crate::term_err!("  The server fetches a missing model file on start, but it never repairs");
    crate::term_err!("  a file that is on disk and the wrong size.");
    crate::term_err!();
    let actual = weights_remaining_gib(models_dir, vision, checkpoint, None);
    let download_gib = if actual > 0 { actual } else { download_gib };
    if !stdin().is_terminal() {
        warn("This is not a terminal, so the download is not offered.");
        warn(
            "The server fetches a missing model file on start; a corrupt one needs `xenon init`."
        );
        return Ok(download_gib);
    }
    if ask_yes_no(
        &format!("Download or repair the model files now (~{download_gib} GiB)?"),
        true
    )? {
        download_weights(
            models_dir,
            config.halogen_image.as_deref(),
            vision,
            checkpoint,
            None
        )
        .await?;
    } else {
        warn("The start continues without the download.");
        warn("The server fetches a missing model file on start; a corrupt one will fail.");
    }
    crate::term_err!();
    Ok(download_gib)
}

/// Build the container spec and the log file for a start.
///
/// Every start writes its log file: the container records its output into
/// the file while it runs, whatever the terminal attached to the start
/// does. The folder keeps the newest [`crate::server::paths::RUN_LOGS_KEPT`]
/// of them.
///
/// # Arguments
///
/// * `config` — the loaded configuration.
/// * `kv8_on` — whether the 8-bit KV cache runs.
/// * `npu_models` — the NPU models the start serves, when any.
///
/// # Returns
///
/// The container spec and the log file the start writes into.
///
/// # Errors
///
/// Returns an error when the configuration misses a value or the log file
/// cannot be created.
fn prepare_container(
    config: &Config,
    kv8_on: bool,
    npu_models: Option<&str>
) -> AppResult<(ContainerSpec, PathBuf)> {
    let npu_device = if npu_models.is_some() {
        npu_device_for_container(config)
    } else {
        None
    };
    let mut spec =
        ContainerSpec::for_main_model(config, kv8_on, npu_models, npu_device.as_deref())?;
    let log_file = new_log_file("run")?;
    spec.log_driver = Some("k8s-file".to_string());
    spec.log_path = Some(log_file.clone());
    trim_run_logs(&log_dir())?;
    Ok((spec, log_file))
}

/// Check that the machine can run the engine before anything starts.
///
/// The engine is written for Strix Halo, so the machine is read and checked
/// while nothing runs yet. The weights folder is the one the configuration
/// names, so the report names the disk that holds the models.
///
/// # Arguments
///
/// * `config` — the configuration of the machine.
///
/// # Errors
///
/// Returns an error when the machine misses a requirement the engine needs.
pub fn check_machine(config: &Config) -> AppResult<()> {
    let weights = config.models_dir.clone();
    let info = detect(weights.as_deref());
    enforce(&info)
}

/// Run a model (main entry point).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn run_model(config: &Config, options: RunOptions) -> AppResult<()> {
    config.validate_for_start()?;
    check_machine(config)?;
    check_start_preflight(options.model)?;
    let config = &overlay(config, &options.model)?;
    check_npu_weights(config)?;
    if options.model != ModelKey::Qwen {
        return run_registry_model(config, &options);
    }
    let models_dir = config.configured_models_dir()?;
    if !models_dir.exists() {
        return Err(AppError::WeightsDirMissing {
            path: models_dir.display().to_string()
        });
    }
    let kv8_on = config.get_bool("HALOGEN_KV8", "HALOGEN_KV8", false)
        || selected_checkpoint(config) == CHECKPOINT_FILE_HT43
        || options.lowvram;
    let vision = config.get_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false);
    let checkpoint = selected_checkpoint(config);
    let download_gib = quant_download_gib(&checkpoint);
    let weights_status = weights_check_auto(&models_dir, vision, &checkpoint)?;
    let download_gib = offer_weights_download(
        config,
        &models_dir,
        vision,
        &checkpoint,
        &weights_status,
        download_gib
    )
    .await?;
    take_port_from_running_server(config).await?;
    if container_exists_async(MAIN_CONTAINER).await? {
        return Err(AppError::Generic {
            message: format!(
                "A Halogen Flash server named '{MAIN_CONTAINER}' already exists. Run `xenon stop` first."
            )
        });
    }
    if let Some(main) = stock_resident(options.model) {
        check_serve_floor(config, main)?;
    }
    let npu_models = npu_models(config);
    let (spec, log_file) = prepare_container(config, kv8_on, npu_models.as_deref())?;
    pull_image_if_missing(
        &spec.image,
        &format!("The server is not here yet; fetching {} ...", spec.image)
    )?;
    print_connection_info(
        config,
        &spec,
        kv8_on,
        npu_models.as_deref(),
        &weights_status,
        download_gib
    );
    info(&format!("The log is in {}", log_file.display()));
    let search_handle = spawn_search_when_up(config, &spec.name);
    if let Err(error) = run_prepared_container(config, &spec, options.log).await {
        search_handle.abort();
        search_down();
        return Err(error);
    }
    drop(search_handle);
    Ok(())
}

/// Start the prepared specification and wait for it to finish.
///
/// # Arguments
///
/// * `config` — the loaded configuration the surrounding tools use.
/// * `spec` — the prepared specification to run.
/// * `log` — whether podman output goes to the log instead of the terminal.
///
/// # Errors
///
/// Returns an error when a mountpoint cannot be prepared or podman fails.
async fn run_prepared_container(
    config: &Config,
    spec: &ContainerSpec,
    log: bool
) -> AppResult<()> {
    spec.prepare_mounts()?;
    spec.prepare_secrets(config)?;
    let cmd = spec.to_command();
    let mut stderr_file = if log {
        Some(tempfile::tempfile()?)
    } else {
        None
    };
    let stderr = match &stderr_file {
        Some(file) => Stdio::from(file.try_clone()?),
        None => Stdio::inherit()
    };
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::null())
        .stdout(if log { Stdio::null() } else { Stdio::inherit() })
        .stderr(stderr)
        .spawn()?;
    let signals = setup_signal_handlers(child.id());
    sync_tools_when_answered(config, &mut child).await;
    let status = child.wait()?;
    drop(signals);
    if !status.success() {
        let stderr = match &mut stderr_file {
            Some(file) => {
                file.seek(SeekFrom::Start(0))?;
                let mut text = String::new();
                file.read_to_string(&mut text)?;
                text
            }
            None => String::new()
        };
        if let Some(path) = &spec.log_path {
            record_launcher_stderr(path, &stderr);
        }
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: format!(
                "Container exited with status: {status}\n{}",
                stderr_detail(&stderr)
            )
            .trim_end()
            .to_string()
        });
    }
    Ok(())
}

/// Sync the surrounding tools once the model answers.
///
/// The detached owner waits beside the container, so a start made from any
/// terminal leaves the Claude Code settings naming the model that answers.
/// A start that dies before answering syncs nothing.
///
/// # Arguments
///
/// * `config` — the loaded configuration the port and the key come from.
/// * `child` — the container process, alive while the wait lasts.
async fn sync_tools_when_answered(config: &Config, child: &mut std::process::Child) {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let answered = wait_until_answers(port, &api_key, ready_timeout(), || {
        matches!(child.try_wait(), Ok(None))
    })
    .await;
    if matches!(answered, Ok(crate::server::WaitEnded::Answered)) {
        let _ = sync_claude_config(config);
    }
}

/// Run a registry model (inkling, flint).
fn run_registry_model(config: &Config, options: &RunOptions) -> AppResult<()> {
    let registry = crate::registry::models::ModelRegistry::from_key(options.model);
    let container_name = registry.container;
    stop_all_model_containers()?;
    if let Err(e) = container_rm(&container_name) {
        crate::term_err!("warning: failed to remove container {container_name}: {e}");
    }
    if let Some(main) = stock_resident(options.model) {
        check_serve_floor(config, main)?;
    }
    let spec = ContainerSpec::for_registry_model(options.model, config)?;
    pull_image_if_missing(
        &spec.image,
        &format!("The server is not here yet; fetching {} ...", spec.image)
    )?;
    let search = spawn_search_when_up(config, &container_name);
    spec.prepare_mounts()?;
    spec.prepare_secrets(config)?;
    run_container_command(&spec.to_command())?;
    drop(search);
    Ok(())
}

/// Take port from running server (stop NPU-only or show status).
///
/// # Arguments
///
/// * `config` — the loaded configuration the status query uses.
///
/// # Errors
///
/// Returns an error when the running server cannot be stopped or queried.
async fn take_port_from_running_server(config: &Config) -> AppResult<()> {
    if !container_running_async(MAIN_CONTAINER).await? {
        return Ok(());
    }
    let alone = tokio::task::spawn_blocking(|| server_without_checkpoint(MAIN_CONTAINER))
        .await
        .map_err(|error| AppError::Generic {
            message: format!("the server state check failed: {error}")
        })?;
    if alone {
        info("The NPU-only server stops; the model needs its port.");
        stop_model(MAIN_CONTAINER)?;
    } else {
        server_status(config).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_run_options_default() {
        let opts = RunOptions::default();
        assert_eq!(opts.model, ModelKey::Qwen);
        assert!(!opts.log);
        assert!(!opts.lowvram);
    }
}
