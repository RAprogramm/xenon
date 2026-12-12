// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model Registry — single source of truth for models, containers, and NPU
//! sidecars.

pub mod container;
pub mod models;
pub mod npu;
pub mod upstream;

use std::path::PathBuf;

pub use container::{ContainerSpec, GpuArgs, NpuMount, PublishArgs};
pub use models::{MAIN_CONTAINER, MODEL_KEYS, ModelKey, ModelLabel, ModelRegistry};
pub use npu::{NpuDevice, NpuManifest, NpuModel};

use crate::{config::Config, error::AppResult};

/// Get the home directory, falling back to "/" if unavailable, joined with
/// `rel`.
fn home_relative(rel: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("/"))
        .join(rel)
}

/// Get the model directory for a given model key.
///
/// `MODELS_DIR` names the folder of the main model, the one the container
/// mounts at `/models`. Every other model keeps a folder of its own next to
/// it, so one setting moves the weights of all of them. Without the setting
/// every folder sits under the home directory.
#[must_use]
pub fn model_dir(key: ModelKey, config: &Config) -> PathBuf {
    let named = config.get_string("MODELS_DIR", "MODELS_DIR", "");

    if key == ModelKey::Qwen {
        return if named.is_empty() {
            home_relative("models/halogen/qwen")
        } else {
            PathBuf::from(named)
        };
    }

    let named_path = PathBuf::from(&named);
    if let Some(parent) = named_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        return parent.join(key.as_str());
    }

    home_relative(format!("models/halogen/{}", key.as_str()))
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
    dir_size_human(&model_dir(*key, config))
}

/// Get the human-readable size of a folder on disk.
///
/// # Arguments
///
/// * `dir` — the folder to measure.
///
/// # Returns
///
/// The apparent size in gibibytes, or `-` when the folder is missing or
/// cannot be measured.
#[must_use]
pub fn dir_size_human(dir: &std::path::Path) -> String {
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
                |bytes| format!("{} GiB", gibibytes(bytes))
            )
        }
        _ => "-".to_string()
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
#[must_use]
pub const fn gibibytes(bytes: u64) -> u64 {
    const BYTES_IN_GIB: u64 = 1024 * 1024 * 1024;
    bytes / BYTES_IN_GIB
}

/// Read the `HALOGEN_CHECKPOINT` of a running container, if any.
fn container_checkpoint(name: &str) -> Option<String> {
    let output = std::process::Command::new("podman")
        .args([
            "inspect",
            "--format",
            "{{range .Config.Env}}{{println .}}{{end}}",
            name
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
/// Qwen, `Qwen27B` and `Qwen4_35B` all use the `halogen-flash` container, so
/// the container name alone cannot tell them apart. The container's
/// `HALOGEN_CHECKPOINT` is authoritative; the persisted last-used model is the
/// fallback when the checkpoint cannot be inspected.
fn resolve_shared_container_model() -> ModelKey {
    if let Some(checkpoint) = container_checkpoint(MAIN_CONTAINER) {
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
        _ => ModelKey::Qwen
    }
}

/// The names of all running containers.
///
/// # Errors
///
/// Returns an error when podman cannot answer or answers with a failure.
fn running_container_names() -> AppResult<Vec<String>> {
    let output = std::process::Command::new("podman")
        .args(["ps", "--format", "{{.Names}}"])
        .output()?;
    if !output.status.success() {
        return Err(crate::error::AppError::PodmanError {
            command: "podman ps".to_string(),
            message: String::from_utf8_lossy(&output.stderr).trim().to_string()
        });
    }
    let names = String::from_utf8_lossy(&output.stdout);
    Ok(names.split_whitespace().map(str::to_string).collect())
}

/// Returns the model key of the running model, if any.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn running_model_key() -> AppResult<Option<ModelKey>> {
    let running = running_container_names()?;
    for key in MODEL_KEYS {
        let container = key.container_name();
        if running.iter().any(|c| c == container) {
            if container == MAIN_CONTAINER {
                return Ok(Some(resolve_shared_container_model()));
            }
            return Ok(Some(*key));
        }
    }
    Ok(None)
}

/// Check if any model is running.
///
/// A machine that cannot answer is reported as not running, and says so: the
/// answer "nothing runs" and the answer "podman did not answer" lead to
/// different next steps.
#[must_use]
pub fn server_running() -> bool {
    match running_model_key() {
        Ok(key) => key.is_some(),
        Err(error) => {
            crate::cli::output::warn(&format!("The running model is unknown: {error}"));
            false
        }
    }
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
    fn models_dir_moves_every_model_with_it() {
        let config = Config {
            models_dir: Some("/big/disk/weights/qwen".into()),
            ..Config::default()
        };

        assert_eq!(
            model_dir(ModelKey::Qwen, &config).display().to_string(),
            "/big/disk/weights/qwen"
        );
        assert_eq!(
            model_dir(ModelKey::Inkling, &config).display().to_string(),
            "/big/disk/weights/inkling"
        );
        assert_eq!(
            model_dir(ModelKey::Qwen27B, &config).display().to_string(),
            "/big/disk/weights/qwen27b"
        );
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
