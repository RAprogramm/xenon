// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Serve NPU models only — no big checkpoint.

use crate::cli::output::info;
use crate::config::Config;
use crate::config::search::{is_search_configured as search_configured, start_service};
use crate::error::{AppError, AppResult};
use crate::registry::ContainerSpec;
use crate::registry::npu::{
    NpuManifest, host_memory_gib, npu_device_for_container, npu_dir, npu_models,
};
use crate::server::{container_exists, container_running, search_down, server_without_checkpoint};
use std::path::PathBuf;
use std::time::Duration;

/// The container the full model runs in.
const MAIN_CONTAINER: &str = "halogen-flash";

/// Report the model that holds the port the NPU models need.
///
/// # Errors
///
/// Returns an error when a model holds the port.
fn ensure_port_free(config: &Config) -> AppResult<()> {
    let port = config.get::<u16>("PORT", "PORT", 8731);

    if container_running(MAIN_CONTAINER) {
        if server_without_checkpoint(MAIN_CONTAINER) {
            info("The NPU models are served already. Run `hfs status` to see them.");
            return Ok(());
        }
        return Err(AppError::Generic {
            message: format!("A full model runs and holds port {port}. Run `hfs stop` first."),
        });
    }

    for key in crate::registry::MODEL_KEYS {
        let container = key.container_name();
        if container_running(container) {
            return Err(AppError::Generic {
                message: format!(
                    "The {} model ({container}) already holds port {port}. Run `hfs stop` first.",
                    key.label()
                ),
            });
        }
    }

    Ok(())
}

/// Serve NPU models only (no big checkpoint).
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn serve_npu(config: &Config) -> AppResult<()> {
    let ids = npu_models(config).ok_or_else(|| AppError::Generic {
        message: "config.env names no NPU models. Name them in HALOGEN_NPU_MODELS first."
            .to_string(),
    })?;

    let device = npu_device_for_container(config).ok_or_else(|| AppError::NpuDeviceMissing {
        device: "/dev/accel/accel0".to_string(),
    })?;

    ensure_port_free(config)?;

    let image = config
        .halogen_image
        .as_ref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path: config
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: "HALOGEN_IMAGE not set".to_string(),
        })?;

    let models_dir = crate::registry::model_dir(crate::registry::models::ModelKey::Qwen, config);
    if !models_dir.exists() {
        return Err(AppError::WeightsDirMissing {
            path: models_dir.display().to_string(),
        });
    }

    let manifest = load_npu_manifest(image)?;
    let model_ids: Vec<String> = ids.split(',').map(|s| s.trim().to_string()).collect();
    let pinned_gib = manifest.total_pinned_gib(&model_ids, &npu_dir());
    let free_gib = host_memory_gib().unwrap_or(0);

    if free_gib > 0 && free_gib < pinned_gib + 8 {
        return Err(AppError::InsufficientResources {
            resource: "host memory".to_string(),
            have: free_gib,
            need: pinned_gib + 8,
        });
    }

    search_down()?;
    if container_exists(MAIN_CONTAINER) {
        let _ = std::process::Command::new("podman")
            .args(["rm", "-f", MAIN_CONTAINER])
            .output();
    }

    let log_file = new_start_log("serve");
    info("Starting the server with the NPU models only — the big checkpoint stays on disk.");
    info(&format!(
        "Everything the engine prints: {}",
        log_file.display()
    ));

    let spec = ContainerSpec::for_npu_serve(config, &ids, &device, npu_dir(), log_file.clone())?;

    pull_image_if_missing(image)?;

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
    let deadline = std::time::Instant::now() + Duration::from_secs(300);

    loop {
        if server_answers(port, &api_key).await? {
            info(&format!("Served: {ids}"));
            return Ok(());
        }

        if deadline.elapsed() >= Duration::from_secs(300) {
            return Err(AppError::Generic {
                message: format!(
                    "The NPU models did not answer within 5 minutes.\nLook: {}",
                    log_file.display()
                ),
            });
        }

        tokio::time::sleep(Duration::from_secs(2)).await;
    }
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
            "/opt/halogen/npu/models.txt",
        ])
        .output()?;

    if !output.status.success() {
        return Err(AppError::Generic {
            message: "Failed to read NPU manifest from image".to_string(),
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
                message: "Failed to pull image".to_string(),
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
    let dir = dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| PathBuf::from(".local/state"))
        .join("halogen-flash/logs");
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
