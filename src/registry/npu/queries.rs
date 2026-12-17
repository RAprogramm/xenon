// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Config and host helpers for the NPU sidecar.

use std::path::{Path, PathBuf};

use super::{
    manifest::dir_size_recursive,
    model::{NpuDevice, NpuModel, NpuModelFile}
};
use crate::error::AppResult;

/// NPU models configured in config.env.
#[must_use]
pub fn npu_models(config: &crate::config::Config) -> Option<String> {
    config.halogen_npu_models.clone().filter(|s| !s.is_empty())
}

/// Check if NPU sidecar is wanted.
#[must_use]
pub fn npu_wanted(config: &crate::config::Config) -> bool {
    npu_models(config).is_some()
}

/// NPU device for container.
///
/// # Arguments
///
/// * `config` — loaded configuration.
///
/// # Returns
///
/// The path of the device, when the configuration wants the sidecar and the
/// machine has the device.
#[must_use]
pub fn npu_device_for_container(config: &crate::config::Config) -> Option<String> {
    if !npu_wanted(config) {
        return None;
    }
    NpuDevice::from_env()
        .or_else(NpuDevice::detect)
        .map(|device| device.path.to_string_lossy().to_string())
}

/// Host memory available in GiB.
#[must_use]
pub fn host_memory_gib() -> Option<u64> {
    let output = std::process::Command::new("awk")
        .args([
            "/^MemAvailable:/ { printf \"%d\", $2 / 1048576 }",
            "/proc/meminfo"
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

/// SHA256 of a file.
pub fn sha256_file(path: &Path) -> AppResult<String> {
    crate::hash::verify_file_sha256(path)
}

/// Whether the file on disk is the one the manifest describes.
///
/// # Arguments
///
/// * `dest` — where the file sits on disk.
/// * `file` — the manifest entry the file is checked against.
///
/// # Returns
///
/// `true` when the file is present with the manifest size and checksum.
pub fn file_matches(dest: &Path, file: &NpuModelFile) -> bool {
    dest.metadata().is_ok_and(|meta| {
        meta.len() == file.size && sha256_file(dest).is_ok_and(|hash| hash == file.sha256)
    })
}

/// Task types for probe command.
#[must_use]
pub fn task_for_model(model: &NpuModel) -> &'static str {
    match model.task.as_str() {
        "decision" => "decision",
        "embedding" => "embedding",
        "score" => "score",
        "classify" => "classify",
        "generate" => "generate",
        "transcribe" => "transcribe",
        "speak" => "speak",
        "image" => "image",
        _ => "unknown"
    }
}

/// The size one NPU model takes on disk, in gibibytes.
///
/// The accelerator loads the weights whole, so the disk size is the memory
/// the model takes while it serves. `None` when the model has no directory.
#[must_use]
pub fn model_size_gib(id: &str) -> Option<f64> {
    let dir = npu_dir().join(id);
    dir.exists()
        .then(|| crate::weights::gibibytes(dir_size_recursive(&dir)))
}

/// The size one NPU model takes on disk, in bytes.
///
/// The exact disk count the gibibyte figure rounds from; `None` when the
/// model has no directory.
#[must_use]
pub fn model_size_bytes(id: &str) -> Option<u64> {
    let dir = npu_dir().join(id);
    dir.exists().then(|| dir_size_recursive(&dir))
}

/// NPU directory path.
#[must_use]
pub fn npu_dir() -> PathBuf {
    let primary = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join("models/halogen/npu");

    if primary.exists() {
        return primary;
    }

    let legacy = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join("models/halogen/qwen/npu");
    if legacy.exists() {
        return legacy;
    }

    let legacy2 = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join("models/halogen-models/npu");
    if legacy2.exists() {
        return legacy2;
    }

    primary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_memory_gib() {
        let mem = host_memory_gib();
        assert_eq!(mem.is_some(), mem.is_some_and(|value| value > 0));
    }
}
