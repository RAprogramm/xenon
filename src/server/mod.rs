// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Server runtime — run, stop, status, use, npu serve.

pub mod npu_serve;
pub mod run;
pub mod status;
pub mod stop;
pub mod use_cmd;

use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::registry::models::ModelKey;

pub use npu_serve::serve_npu;
pub use run::{RunOptions, run_model};
pub use status::{StatusOutput, server_status};
pub use stop::stop_server;
pub use use_cmd::{UseOptions, use_model};

/// Grace period for model stop (seconds).
pub const HFS_GRACE: u32 = 60;

/// Check if server is running without a checkpoint (NPU-only mode).
#[must_use]
pub fn server_without_checkpoint(container_name: &str) -> bool {
    let output = std::process::Command::new("podman")
        .args([
            "inspect",
            container_name,
            "--format",
            "{{range .Config.Env}}{{println .}}{{end}}",
        ])
        .output();

    match output {
        Ok(out) if out.status.success() => {
            let env = String::from_utf8_lossy(&out.stdout);
            env.lines().any(|l| l == "_hg_npu_alone=1")
        }
        _ => false,
    }
}

/// Get the model stop name (different for NPU-only vs full model).
#[must_use]
pub fn model_stop_name(container_name: &str, label: &str) -> String {
    if server_without_checkpoint(container_name) {
        "the server that runs without a checkpoint".to_string()
    } else {
        label.to_string()
    }
}

/// Stop a model container with grace period.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn stop_model(container_name: &str) -> AppResult<()> {
    stop_search_service();

    let output = std::process::Command::new("podman")
        .args(["stop", "-t", &HFS_GRACE.to_string(), container_name])
        .output()?;

    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: "podman stop".to_string(),
            message: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }

    Ok(())
}

/// Stop the search service.
fn stop_search_service() {
    let container = "halogen-search";
    let _ = std::process::Command::new("podman")
        .args(["stop", "-t", "5", container])
        .output();
    let _ = std::process::Command::new("podman")
        .args(["rm", "-f", container])
        .output();
}

/// Check if a container exists (any state).
#[must_use]
pub fn container_exists(name: &str) -> bool {
    let output = std::process::Command::new("podman")
        .args(["ps", "-a", "--format", "{{.Names}}"])
        .output();
    match output {
        Ok(out) => {
            let names = String::from_utf8_lossy(&out.stdout);
            names.split_whitespace().any(|n| n == name)
        }
        _ => false,
    }
}

/// Check if a container is running.
#[must_use]
pub fn container_running(name: &str) -> bool {
    let output = std::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output();
    match output {
        Ok(out) => {
            let names = String::from_utf8_lossy(&out.stdout);
            names.split_whitespace().any(|n| n == name)
        }
        _ => false,
    }
}

/// Get container environment variables.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn container_env(name: &str) -> AppResult<Vec<String>> {
    let output = std::process::Command::new("podman")
        .args([
            "inspect",
            name,
            "--format",
            "{{range .Config.Env}}{{println .}}{{end}}",
        ])
        .output()?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    let env = String::from_utf8_lossy(&output.stdout);
    Ok(env.lines().map(std::string::ToString::to_string).collect())
}

/// Get server version from container.
#[must_use]
pub fn server_version(container_name: &str) -> Option<String> {
    let env = container_env(container_name).ok()?;
    env.iter()
        .find_map(|line| line.strip_prefix("HALOGEN_IMAGE_VERSION="))
        .map(std::string::ToString::to_string)
}

/// Pre-flight check before starting a model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn check_start_preflight(model: ModelKey) -> AppResult<()> {
    if std::env::var("HFS_SKIP_PREFLIGHT").unwrap_or_default() == "1" {
        return Ok(());
    }

    let min_mem = min_free_mem_gib_for_model(model);
    let free = host_memory_gib();

    if let Some(free_gib) = free
        && free_gib < min_mem
    {
        return Err(AppError::InsufficientResources {
            resource: "host memory".to_string(),
            have: free_gib,
            need: min_mem,
        });
    }

    Ok(())
}

const fn min_free_mem_gib_for_model(model: ModelKey) -> u64 {
    match model {
        ModelKey::Inkling | ModelKey::Flint => 8,
        ModelKey::Qwen | ModelKey::Qwen27B => 16,
        ModelKey::Qwen4_35B => 32,
    }
}

fn host_memory_gib() -> Option<u64> {
    let output = std::process::Command::new("awk")
        .args([
            "/^MemAvailable:/ { printf \"%d\", $2 / 1048576 }",
            "/proc/meminfo",
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

/// Check if setup is currently running.
///
/// The pattern names the binary and the command, so a shell that merely
/// mentions the setup does not pass for one.
///
/// # Returns
///
/// `true` when a setup process is running.
#[must_use]
pub fn setup_running() -> bool {
    let program = std::env::current_exe()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "hfs".to_string());
    let pattern = format!("(^|/){program} setup( |$)");

    let output = std::process::Command::new("pgrep")
        .args(["-f", &pattern])
        .output();
    matches!(output, Ok(out) if out.status.success())
}

/// Get the last used model.
#[must_use]
pub fn last_used_model() -> Option<ModelKey> {
    crate::config::state::last_used_model().and_then(|s| s.parse().ok())
}

/// Set the last used model.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn set_last_used_model(model: ModelKey) -> AppResult<()> {
    crate::config::state::set_last_used_model(&model.to_string())
}

/// Get the preferred model to start (last used or running).
#[must_use]
pub fn preferred_start_model(config: &Config) -> Option<ModelKey> {
    if let Some(last) = last_used_model()
        && crate::registry::model_installed(last, config)
    {
        return Some(last);
    }
    running_model_key().ok().flatten()
}

/// Check if a process is alive (not zombie).
#[must_use]
pub fn detached_alive(pid: u32) -> bool {
    if std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map_or(true, |s| !s.success())
    {
        return false;
    }

    let output = std::process::Command::new("ps")
        .args(["-o", "state=", "-p", &pid.to_string()])
        .output();

    match output {
        Ok(out) => {
            let state = String::from_utf8_lossy(&out.stdout).trim().to_string();
            !state.starts_with('Z')
        }
        _ => false,
    }
}

/// Get the search container name.
pub const HFS_SEARCH_CONTAINER: &str = "halogen-search";

/// Stop search service.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn search_down() -> AppResult<()> {
    let container = HFS_SEARCH_CONTAINER;
    let _ = std::process::Command::new("podman")
        .args(["stop", "-t", "5", container])
        .output();
    let _ = std::process::Command::new("podman")
        .args(["rm", "-f", container])
        .output();
    Ok(())
}

/// Check if any model server is running.
#[must_use]
pub fn server_running() -> bool {
    running_model_key().unwrap_or(None).is_some()
}

/// Get the running model key.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn running_model_key() -> AppResult<Option<crate::registry::models::ModelKey>> {
    for key in crate::registry::MODEL_KEYS {
        let container = key.container_name();
        if container_running(container) {
            return Ok(Some(*key));
        }
    }
    Ok(None)
}

/// Check if server answers on the given port.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn server_answers(port: u16, api_key: &str) -> AppResult<bool> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_min_free_mem() {
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Qwen), 16);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Inkling), 8);
        assert_eq!(min_free_mem_gib_for_model(ModelKey::Flint), 8);
    }

    #[test]
    fn test_hfs_grace() {
        assert_eq!(HFS_GRACE, 60);
    }

    #[test]
    fn test_model_stop_name() {
        assert!(model_stop_name("test", "Qwen").contains("Qwen"));
    }
}
