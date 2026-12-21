// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Start the server without a model — empty or with the NPU sidecars.

use crate::{
    cli::output::{hint, info},
    config::Config,
    error::{AppError, AppResult},
    notify::notify,
    npu::manifest::load_manifest_sync,
    podman::{container_rm, pull_image_if_missing},
    registry::{
        ContainerSpec, MAIN_CONTAINER,
        container::NpuMount,
        npu::{host_memory_gib, npu_device_for_container, npu_dir, npu_models}
    },
    server::{
        container_exists, container_running, log_dir, new_log_file, run::check_machine,
        search_down, server_without_checkpoint, spawn_search_when_up, trim_run_logs
    }
};

/// Report what holds the port a checkpointless server needs.
///
/// # Returns
///
/// `true` when a checkpointless server already serves the port and must be
/// left alone.
///
/// # Errors
///
/// Returns an error when a full model holds the port.
fn ensure_port_free(config: &Config) -> AppResult<bool> {
    let port = config.server_port();
    if container_running(MAIN_CONTAINER) {
        if server_without_checkpoint(MAIN_CONTAINER) {
            info("The server already runs without a model. Run `xenon status` to see it.");
            return Ok(true);
        }
        return Err(AppError::Generic {
            message: format!("A full model runs and holds port {port}. Run `xenon stop` first.")
        });
    }
    for key in crate::registry::MODEL_KEYS {
        let container = key.container_name();
        if container != MAIN_CONTAINER && container_running(container) {
            return Err(AppError::Generic {
                message: format!(
                    "The {} model ({container}) already holds port {port}. Run `xenon stop` first.",
                    key.label()
                )
            });
        }
    }
    Ok(false)
}

/// Check the NPU side the start needs: device, manifest, host memory.
///
/// # Errors
///
/// Returns an error when the device is missing, the manifest cannot be read,
/// or the host memory does not fit the pinned models.
fn prepare_npu(config: &Config, ids: &str) -> AppResult<NpuMount> {
    let device = npu_device_for_container(config).ok_or_else(|| AppError::NpuDeviceMissing {
        device: "/dev/accel/accel0".to_string()
    })?;
    let manifest = load_manifest_sync(config)?;
    let model_ids: Vec<String> = ids.split(',').map(|s| s.trim().to_string()).collect();
    let pinned_gib = manifest.total_pinned_gib(&model_ids, &npu_dir());
    let free_gib = host_memory_gib().unwrap_or(0);
    if free_gib > 0 && free_gib < pinned_gib + 8 {
        return Err(AppError::InsufficientResources {
            resource: "host memory".to_string(),
            have:     free_gib,
            need:     pinned_gib + 8
        });
    }
    Ok(NpuMount {
        ids: ids.to_string(),
        device,
        dir: npu_dir()
    })
}

/// Start the server without a big checkpoint.
///
/// With NPU model ids the small sidecars come up on the NPU; without them the
/// server answers alone, and a model moves in later with `xenon model use`.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn serve(config: &Config, npu_ids: Option<String>) -> AppResult<()> {
    let npu = match npu_ids.as_deref() {
        Some(ids) => Some(prepare_npu(config, ids)?),
        None => None
    };
    if ensure_port_free(config)? {
        return Ok(());
    }
    let image = config.configured_image()?;
    search_down();
    if container_exists(MAIN_CONTAINER)
        && let Err(e) = container_rm(MAIN_CONTAINER)
    {
        eprintln!("warning: failed to remove container {MAIN_CONTAINER}: {e}");
    }
    let log_file = new_log_file(if npu.is_some() { "serve" } else { "start" })?;
    trim_run_logs(&log_dir())?;
    if npu.is_some() {
        info("Starting the server with the NPU models only — the big model stays on disk.");
    } else {
        info("Starting the server without a model. Load one later: `xenon model use <model>`.");
    }
    info(&format!(
        "Everything Halogen Flash prints: {}",
        log_file.display()
    ));
    let spec = ContainerSpec::for_checkpointless(config, npu.as_ref(), log_file.clone())?;
    let tag = image.split(':').next_back().unwrap_or(&image);
    pull_image_if_missing(&image, &format!("Downloading Halogen Flash {tag}..."))?;
    let cmd = spec.to_command();
    let mut child = std::process::Command::new(cmd[0].as_str())
        .args(cmd[1..].iter().map(std::string::String::as_str))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let status = child.wait()?;
    if !status.success() {
        return Err(AppError::Generic {
            message: format!("The server did not start.\nLook: {}", log_file.display())
        });
    }
    let search = spawn_search_when_up(config, MAIN_CONTAINER);
    let port = config.server_port();
    let api_key = config.api_key_or_empty();
    let timeout = super::ready_timeout();
    match super::wait_until_answers(port, &api_key, timeout, || true).await? {
        super::WaitEnded::Answered => {
            let _ = search.await;
            if let Some(mount) = &npu {
                info(&format!("Served: {}", mount.ids));
                notify("Xenon", &format!("Served: {}", mount.ids));
            } else {
                info("Served: the server without a model.");
                notify("Xenon", "Served: the server without a model.");
                hint("Next: load a model — `xenon model use <model>`");
            }
            Ok(())
        }
        _ => Err(AppError::Generic {
            message: format!(
                "The server did not answer within {}s.\nLook: {}",
                timeout.as_secs(),
                log_file.display()
            )
        })
    }
}

/// Serve the NPU models the configuration names — no big checkpoint.
///
/// # Errors
///
/// Returns an error when the configuration names no NPU models.
pub async fn serve_npu(config: &Config) -> AppResult<()> {
    let ids = npu_models(config).ok_or_else(|| AppError::Generic {
        message: "config.env names no NPU models. Name them in HALOGEN_NPU_MODELS first."
            .to_string()
    })?;
    serve(config, Some(ids)).await
}

/// Start the server without a big model.
///
/// The NPU models the configuration names still serve — they are a
/// standalone fleet, and a container that names them without the device is
/// refused by the engine.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn start_server_only(config: &Config) -> AppResult<()> {
    config.validate_for_start()?;
    check_machine(config)?;
    match npu_models(config) {
        Some(ids) => serve(config, Some(ids)).await,
        None => serve(config, None).await
    }
}
