// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Start the server without a big checkpoint — alone or with the NPU sidecars.

use std::{path::PathBuf, time::Duration};

use crate::{
    cli::output::info,
    config::{
        Config,
        search::{is_search_configured as search_configured, start_service}
    },
    error::{AppError, AppResult},
    registry::{
        ContainerSpec,
        container::NpuMount,
        npu::{NpuManifest, host_memory_gib, npu_device_for_container, npu_dir, npu_models}
    },
    server::{container_exists, container_running, search_down, server_without_checkpoint}
};

/// The container the full model runs in.
const MAIN_CONTAINER: &str = "halogen-flash";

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
    let port = config.get::<u16>("PORT", "PORT", 8731);

    if container_running(MAIN_CONTAINER) {
        if server_without_checkpoint(MAIN_CONTAINER) {
            info("The server runs without a checkpoint already. Run `hfs status` to see it.");
            return Ok(true);
        }
        return Err(AppError::Generic {
            message: format!("A full model runs and holds port {port}. Run `hfs stop` first.")
        });
    }

    for key in crate::registry::MODEL_KEYS {
        let container = key.container_name();
        if container_running(container) {
            return Err(AppError::Generic {
                message: format!(
                    "The {} model ({container}) already holds port {port}. Run `hfs stop` first.",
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

    let image = configured_image(config)?;
    let manifest = load_npu_manifest(&image)?;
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

/// The image the configuration names.
///
/// # Errors
///
/// Returns an error when the configuration holds no image.
fn configured_image(config: &Config) -> AppResult<String> {
    config
        .halogen_image
        .clone()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   config
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: "HALOGEN_IMAGE not set".to_string()
        })
}

/// Start the server without a big checkpoint.
///
/// With NPU model ids the small sidecars come up on the NPU; without them the
/// server answers alone, and a model moves in later with `hfs model use`.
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
    let image = configured_image(config)?;

    search_down()?;
    if container_exists(MAIN_CONTAINER)
        && let Err(e) = crate::podman::container_rm(MAIN_CONTAINER)
    {
        eprintln!("warning: failed to remove container {MAIN_CONTAINER}: {e}");
    }

    let log_file = new_start_log(if npu.is_some() { "serve" } else { "start" });
    if npu.is_some() {
        info("Starting the server with the NPU models only — the big checkpoint stays on disk.");
    } else {
        info("Starting the server without a model. Load one later: `hfs model use <model>`.");
    }
    info(&format!(
        "Everything the engine prints: {}",
        log_file.display()
    ));

    let spec = ContainerSpec::for_checkpointless(config, npu.as_ref(), log_file.clone())?;

    pull_image_if_missing(&image)?;

    let cmd = spec.to_command();
    let _child = std::process::Command::new(cmd[0].as_str())
        .args(cmd[1..].iter().map(std::string::String::as_str))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;

    if search_configured(config) {
        let _ = start_service(config).await;
    }

    let port = config.get::<u16>("PORT", "PORT", 8731);
    let api_key = config.halogen_api_key.clone().unwrap_or_default();
    let started = std::time::Instant::now();

    loop {
        if server_answers(port, &api_key).await? {
            if let Some(mount) = &npu {
                info(&format!("Served: {}", mount.ids));
            } else {
                info("Served: the server without a model.");
                crate::cli::output::hint("Next: load a model — `hfs model use <model>`");
            }
            return Ok(());
        }

        if started.elapsed() >= Duration::from_secs(300) {
            return Err(AppError::Generic {
                message: format!(
                    "The server did not answer within 5 minutes.\nLook: {}",
                    log_file.display()
                )
            });
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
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

/// Start the server alone — no checkpoint, no NPU models.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn start_server_only(config: &Config) -> AppResult<()> {
    config.validate_for_start()?;
    crate::server::run::check_machine(config)?;
    serve(config, None).await
}

fn load_npu_manifest(image: &str) -> AppResult<NpuManifest> {
    let output = std::process::Command::new("podman")
        .args([
            "run",
            "--rm",
            "--pull=never",
            "--network",
            "none",
            "--entrypoint",
            "/bin/cat",
            image,
            "/opt/halogen/npu/models.txt"
        ])
        .output()?;

    if !output.status.success() {
        return Err(AppError::Generic {
            message: "Failed to read NPU manifest from image".to_string()
        });
    }

    let content = String::from_utf8_lossy(&output.stdout);
    NpuManifest::parse(&content)
}

fn pull_image_if_missing(image: &str) -> AppResult<()> {
    let exists = std::process::Command::new("podman")
        .args(["image", "exists", image])
        .output()?
        .status
        .success();

    if !exists {
        info(&format!("Pulling image: {image}"));
        let status = std::process::Command::new("podman")
            .args(["pull", image])
            .status()?;
        if !status.success() {
            return Err(AppError::PodmanError {
                command: "podman pull".to_string(),
                message: "Failed to pull image".to_string()
            });
        }
    }
    Ok(())
}

async fn server_answers(port: u16, api_key: &str) -> AppResult<bool> {
    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    Ok(req.send().await.is_ok_and(|r| r.status().is_success()))
}

fn new_start_log(prefix: &str) -> PathBuf {
    let dir = crate::server::log_dir();
    std::fs::create_dir_all(&dir).ok();
    dir.join(format!(
        "{}-{}.log",
        prefix,
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_start_log() {
        let path = new_start_log("test");
        assert!(path.to_string_lossy().contains("test-"));
        assert!(path.to_string_lossy().ends_with(".log"));
    }
}
