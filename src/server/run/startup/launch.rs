// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Bring the container up: the specification, the process, and the wait
//! for the model to answer.

use std::{
    path::PathBuf,
    process::{Command, Stdio}
};

use super::RunOptions;
use crate::{
    cli::output::warn,
    config::Config,
    error::{AppError, AppResult},
    integrations::claude::sync_claude_config,
    podman::{container_rm, pull_image_if_missing, run_container_command, stderr_detail},
    registry::{ContainerSpec, npu::npu_device_for_container},
    server::{
        check_serve_floor, log_dir, new_log_file, package_ready_timeout, read_stderr_tail,
        ready_timeout, record_launcher_stderr, run::signals::setup_signal_handlers,
        spawn_search_when_up, stock_resident, stop_all_model_containers, trim_run_logs,
        wait_until_answers, wait_until_serves
    },
    weights::loom_package_dir
};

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
pub(super) fn prepare_container(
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
pub(super) async fn run_prepared_container(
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
    tracing::info!(pid = child.id(), image = %spec.image, "the server container starts");
    let signals = setup_signal_handlers(child.id());
    sync_tools_when_answered(config, &mut child).await;
    let status = child.wait()?;
    drop(signals);
    if !status.success() {
        let stderr = match &mut stderr_file {
            Some(file) => read_stderr_tail(file)?,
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
/// A Loom program package answers as its own id, so the package wait asks
/// the port only and never drops below the compile floor of the first
/// start; a regular checkpoint keeps the completion probe and the plain
/// ready timeout.
///
/// # Arguments
///
/// * `config` — the loaded configuration the port and the key come from.
/// * `child` — the container process, alive while the wait lasts.
async fn sync_tools_when_answered(config: &Config, child: &mut std::process::Child) {
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let alive = || matches!(child.try_wait(), Ok(None));
    let answered = if loom_package_dir(config).is_some() {
        wait_until_serves(port, &api_key, package_ready_timeout(), alive).await
    } else {
        wait_until_answers(port, &api_key, ready_timeout(), alive).await
    };
    if matches!(answered, Ok(crate::server::WaitEnded::Answered)) {
        tracing::info!(port = port, "the server answers on its port");
        if let Err(error) = sync_claude_config(config) {
            warn(&format!(
                "The Claude Code settings were not updated: {error}"
            ));
        }
    }
}

/// Run a registry model (inkling, flint).
///
/// # Arguments
///
/// * `config` — the loaded configuration the surrounding tools use.
/// * `options` — the model the start serves.
///
/// # Errors
///
/// Returns an error when a mountpoint cannot be prepared or podman fails.
pub(super) fn run_registry_model(config: &Config, options: &RunOptions) -> AppResult<()> {
    let registry = crate::registry::models::ModelRegistry::from_key(options.model);
    let container_name = registry.container;
    stop_all_model_containers()?;
    if let Err(e) = container_rm(&container_name) {
        crate::term_err!("warning: failed to remove container {container_name}: {e}");
        tracing::warn!(
            target: crate::cli::output::JOURNAL_TARGET,
            kind = crate::cli::output::KIND_WARN,
            container = %container_name,
            error = %e,
            "the container could not be removed before the start"
        );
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
