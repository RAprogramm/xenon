// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model Registry — single source of truth for models, containers, and NPU sidecars.

pub mod container;
pub mod models;
pub mod npu;
pub mod upstream;

use crate::config::Config;
use crate::error::AppResult;
use std::path::PathBuf;

pub use container::{ContainerSpec, GpuArgs, PublishArgs};
pub use models::{MODEL_KEYS, ModelKey, ModelLabel, ModelRegistry};
pub use npu::{NpuDevice, NpuManifest, NpuModel};

/// Get the model directory for a given model key.
#[must_use]
pub fn model_dir(key: ModelKey, config: &Config) -> PathBuf {
    match key {
        ModelKey::Qwen => {
            let dir = config.get_string("MODELS_DIR", "MODELS_DIR", "");
            if dir.is_empty() {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("/"))
                    .join("models/halogen/qwen")
            } else {
                PathBuf::from(dir)
            }
        }
        ModelKey::Inkling => dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("models/halogen/inkling"),
        ModelKey::Flint => dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("models/halogen/flint"),
        ModelKey::Qwen27B => dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("models/halogen/qwen27b"),
        ModelKey::Qwen4_35B => dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("models/halogen/qwen4-35b"),
    }
}

/// Check if a model is installed (directory exists and non-empty).
#[must_use]
pub fn model_installed(key: ModelKey, config: &Config) -> bool {
    let dir = model_dir(key, config);
    dir.exists() && dir.read_dir().is_ok_and(|mut d| d.next().is_some())
}

/// Get human-readable size of installed model.
#[must_use]
pub fn model_size_human(key: &ModelKey, config: &Config) -> String {
    let dir = model_dir(*key, config);
    if !dir.exists() {
        return "-".to_string();
    }
    let output = std::process::Command::new("du")
        .args(["-sb", &dir.to_string_lossy()])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let bytes = String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok());
            bytes.map_or_else(
                || "-".to_string(),
                |bytes| format!("{} GiB", gibibytes(bytes)),
            )
        }
        _ => "-".to_string(),
    }
}

/// The whole gibibytes of a number of bytes.
///
/// # Arguments
///
/// * `bytes` — the size in bytes.
///
/// # Returns
///
/// The size in whole gibibytes.
const fn gibibytes(bytes: u64) -> u64 {
    const BYTES_IN_GIB: u64 = 1024 * 1024 * 1024;
    bytes / BYTES_IN_GIB
}

/// Get the last used model that is installed.
#[must_use]
pub fn preferred_start_model(config: &Config) -> Option<ModelKey> {
    if let Some(last) = crate::config::state::last_used_model()
        && let Ok(key) = last.parse()
        && model_installed(key, config)
    {
        return Some(key);
    }
    running_model_key().ok().flatten()
}

/// Read the `HALOGEN_CHECKPOINT` of a running container, if any.
fn container_checkpoint(name: &str) -> Option<String> {
    let output = std::process::Command::new("podman")
        .args([
            "inspect",
            "--format",
            "{{range .Config.Env}}{{println .}}{{end}}",
            name,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("HALOGEN_CHECKPOINT="))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Resolve which of the models that share a container is actually running.
///
/// Qwen, `Qwen27B` and `Qwen4_35B` all use the `halogen-flash` container, so the
/// container name alone cannot tell them apart. The container's
/// `HALOGEN_CHECKPOINT` is authoritative; the persisted last-used model is the
/// fallback when the checkpoint cannot be inspected.
fn resolve_shared_container_model() -> ModelKey {
    if let Some(checkpoint) = container_checkpoint("halogen-flash") {
        let lower = checkpoint.to_ascii_lowercase();
        if lower.contains("27b") {
            return ModelKey::Qwen27B;
        }
        if lower.contains("35b") {
            return ModelKey::Qwen4_35B;
        }
        return ModelKey::Qwen;
    }
    match crate::config::state::last_used_model().as_deref() {
        Some("qwen27b") => ModelKey::Qwen27B,
        Some("qwen4-35b") => ModelKey::Qwen4_35B,
        _ => ModelKey::Qwen,
    }
}

/// Get the currently running model key.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn running_model_key() -> AppResult<Option<ModelKey>> {
    for key in MODEL_KEYS {
        let container = key.container_name();
        if container_is_running(container)? {
            if container == "halogen-flash" {
                return Ok(Some(resolve_shared_container_model()));
            }
            return Ok(Some(*key));
        }
    }
    Ok(None)
}

/// Check if any model is running.
#[must_use]
pub fn server_running() -> bool {
    running_model_key().unwrap_or(None).is_some()
}

/// Check if a container is running.
fn container_is_running(name: &str) -> AppResult<bool> {
    let output = std::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output()?;
    let names = String::from_utf8_lossy(&output.stdout);
    Ok(names.split_whitespace().any(|n| n == name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn test_model_dir_qwen() {
        let config = Config::default();
        let dir = model_dir(ModelKey::Qwen, &config);
        assert!(dir.to_string_lossy().contains("models/halogen/qwen"));
    }

    #[test]
    fn test_model_dir_inkling() {
        let config = Config::default();
        let dir = model_dir(ModelKey::Inkling, &config);
        assert!(dir.to_string_lossy().contains("models/halogen/inkling"));
    }

    #[test]
    fn test_model_dir_flint() {
        let config = Config::default();
        let dir = model_dir(ModelKey::Flint, &config);
        assert!(dir.to_string_lossy().contains("models/halogen/flint"));
    }
}
