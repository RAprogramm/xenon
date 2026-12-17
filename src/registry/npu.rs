// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU sidecar management — manifest parsing, device detection, model
//! definitions.

use std::{
    collections::HashMap,
    path::{Path, PathBuf}
};

use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// NPU device path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpuDevice {
    pub path: PathBuf
}

impl NpuDevice {
    /// The device the machine has, when it has one.
    #[must_use]
    pub fn detect() -> Option<Self> {
        let path = PathBuf::from("/dev/accel/accel0");
        if path.exists() {
            Some(Self {
                path
            })
        } else {
            None
        }
    }

    /// The device the environment names, when it names one that exists.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        std::env::var("HALOGEN_NPU_DEVICE")
            .ok()
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .map(|path| Self {
                path
            })
    }

    /// Whether the device is present on this machine.
    #[must_use]
    pub fn is_available(&self) -> bool {
        self.path.exists()
    }
}

/// NPU model entry from the image manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpuModel {
    pub id:       String,
    pub repo:     String,
    pub revision: String,
    pub task:     String,
    pub devices:  String,
    pub files:    Vec<NpuModelFile>
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpuModelFile {
    pub path:   String,
    pub size:   u64,
    pub sha256: String
}

impl NpuModel {
    #[must_use]
    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    #[must_use]
    pub fn total_size_gib(&self) -> f64 {
        crate::weights::gibibytes(self.total_size())
    }
}

/// Parsed NPU manifest from the container image.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpuManifest {
    pub models: HashMap<String, NpuModel>,
    pub order:  Vec<String>
}

/// Recursively calculate directory size in bytes.
fn dir_size_recursive(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    total += dir_size_recursive(&entry.path());
                } else {
                    total += meta.len();
                }
            }
        }
    }
    total
}

impl NpuManifest {
    /// Parse the manifest from the cached file.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn parse(content: &str) -> AppResult<Self> {
        let mut models = HashMap::new();
        let mut order = Vec::new();

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.is_empty() {
                continue;
            }

            match parts[0] {
                "model" if parts.len() >= 3 => {
                    let id = parts[1].to_string();
                    let mut model = NpuModel {
                        id:       id.clone(),
                        repo:     String::new(),
                        revision: String::new(),
                        task:     String::new(),
                        devices:  String::new(),
                        files:    Vec::new()
                    };

                    for kv in &parts[2..] {
                        if let Some(val) = kv.strip_prefix("repo=") {
                            model.repo = val.to_string();
                        } else if let Some(val) = kv.strip_prefix("revision=") {
                            model.revision = val.to_string();
                        } else if let Some(val) = kv.strip_prefix("task=") {
                            model.task = val.to_string();
                        } else if let Some(val) = kv.strip_prefix("devices=") {
                            model.devices = val.to_string();
                        }
                    }

                    if models.insert(id.clone(), model).is_some() {
                        crate::cli::output::warn(&format!(
                            "The manifest names the model {id} twice. The last line wins."
                        ));
                    } else {
                        order.push(id);
                    }
                }
                "file" if parts.len() >= 5 => {
                    let model_id = parts[1];
                    let size = parts[3].parse().unwrap_or_else(|_| {
                        crate::cli::output::warn(&format!(
                            "The manifest gives {model_id} the size `{}`, which is not a number. \
                             It counts as zero.",
                            parts[3]
                        ));
                        0
                    });
                    if let Some(model) = models.get_mut(model_id) {
                        model.files.push(NpuModelFile {
                            path: parts[2].to_string(),
                            size,
                            sha256: parts[4].to_string()
                        });
                    } else {
                        crate::cli::output::warn(&format!(
                            "The manifest lists a file for {model_id}, which it does not name."
                        ));
                    }
                }
                _ => {}
            }
        }

        Ok(Self {
            models,
            order
        })
    }

    /// List all models with task and size.
    #[must_use]
    pub fn list(&self) -> Vec<(String, String, f64, String)> {
        self.order
            .iter()
            .filter_map(|id| {
                self.models.get(id).map(|m| {
                    let devices = if m.devices.is_empty() {
                        String::new()
                    } else {
                        format!(" (runs on {})", m.devices)
                    };
                    (id.clone(), m.task.clone(), m.total_size_gib(), devices)
                })
            })
            .collect()
    }

    /// Get models by IDs.
    #[must_use]
    pub fn get_models(&self, ids: &[String]) -> Vec<&NpuModel> {
        ids.iter().filter_map(|id| self.models.get(id)).collect()
    }

    /// Serialize manifest back to text format for caching.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut lines = Vec::new();
        for id in &self.order {
            if let Some(model) = self.models.get(id) {
                let mut parts = vec!["model".to_string(), model.id.clone()];
                if !model.repo.is_empty() {
                    parts.push(format!("repo={}", model.repo));
                }
                if !model.revision.is_empty() {
                    parts.push(format!("revision={}", model.revision));
                }
                if !model.task.is_empty() {
                    parts.push(format!("task={}", model.task));
                }
                if !model.devices.is_empty() {
                    parts.push(format!("devices={}", model.devices));
                }
                lines.push(parts.join(" "));

                for file in &model.files {
                    lines.push(format!(
                        "file {} {} {} {}",
                        id, file.path, file.size, file.sha256
                    ));
                }
            }
        }
        lines.join("\n")
    }

    /// Calculate total pinned memory for given model IDs (in GiB, rounded up).
    #[must_use]
    pub fn total_pinned_gib(&self, ids: &[String], npu_dir: &Path) -> u64 {
        let mut total = 0u64;
        for id in ids {
            if let Some(model) = self.models.get(id) {
                total += model.total_size();
            } else {
                let path = npu_dir.join(id);
                if path.exists() {
                    total += dir_size_recursive(&path);
                }
            }
        }
        total.div_ceil(1024 * 1024 * 1024)
    }

    /// Check models against disk.
    #[must_use]
    pub fn check_models(&self, ids: &[String], npu_dir: &Path) -> Vec<ModelCheckResult> {
        let mut results = Vec::new();

        for id in ids {
            if let Some(model) = self.models.get(id) {
                let mut missing = 0;
                let mut wrong = 0;
                let mut good = 0;

                for file in &model.files {
                    let dest = npu_dir.join(id).join(&file.path);
                    if !dest.exists() {
                        missing += 1;
                    } else if file_matches(&dest, file) {
                        good += 1;
                    } else {
                        wrong += 1;
                    }
                }

                let state = if missing == 0 && wrong == 0 {
                    "complete".to_string()
                } else {
                    format!("{missing} missing, {wrong} wrong")
                };

                results.push(ModelCheckResult {
                    id: id.clone(),
                    state,
                    good,
                    total: model.files.len(),
                    size_gib: model.total_size_gib(),
                    missing,
                    wrong
                });
            }
        }

        results
    }

    /// Get files that need downloading.
    #[must_use]
    pub fn files_to_fetch(&self, ids: &[String], npu_dir: &Path) -> Vec<FetchTask> {
        let mut tasks = Vec::new();

        for id in ids {
            if let Some(model) = self.models.get(id) {
                for file in &model.files {
                    let dest = npu_dir.join(id).join(&file.path);
                    if !file_matches(&dest, file) {
                        tasks.push(FetchTask {
                            model_id: id.clone(),
                            repo: model.repo.clone(),
                            revision: model.revision.clone(),
                            path: file.path.clone(),
                            size: file.size,
                            sha256: file.sha256.clone(),
                            dest
                        });
                    }
                }
            }
        }

        tasks
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]

pub struct ModelCheckResult {
    pub id:       String,
    pub state:    String,
    pub good:     usize,
    pub total:    usize,
    pub size_gib: f64,
    pub missing:  usize,
    pub wrong:    usize
}

#[derive(Debug, Clone)]
pub struct FetchTask {
    pub model_id: String,
    pub repo:     String,
    pub revision: String,
    pub path:     String,
    pub size:     u64,
    pub sha256:   String,
    pub dest:     PathBuf
}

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
fn sha256_file(path: &Path) -> AppResult<String> {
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
fn file_matches(dest: &Path, file: &NpuModelFile) -> bool {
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
    fn test_npu_device_detect() {
        if let Some(device) = NpuDevice::detect() {
            assert!(device.path.exists());
        }
    }

    #[test]
    fn test_npu_manifest_parse() {
        let content = r"
model qwen-npu repo=org/model revision=abc task=embedding devices=npu
file qwen-npu model.safetensors 1000 sha256abc
file qwen-npu config.json 500 sha256def
model whisper repo=org/whisper revision=def task=transcribe devices=npu
file whisper model.bin 2000 sha256ghi
";
        let manifest = NpuManifest::parse(content).unwrap();
        assert_eq!(manifest.order.len(), 2);
        assert!(manifest.models.contains_key("qwen-npu"));
        assert!(manifest.models.contains_key("whisper"));

        let qwen = &manifest.models["qwen-npu"];
        assert_eq!(qwen.task, "embedding");
        assert_eq!(qwen.files.len(), 2);
        assert_eq!(qwen.total_size(), 1500);
    }

    #[test]
    fn a_repeated_model_is_listed_once() {
        let content = r"
model decider repo=org/a revision=abc task=decision devices=npu
file decider a.bin 100 sha256a
model decider repo=org/b revision=def task=decision devices=npu
";
        let manifest = NpuManifest::parse(content).unwrap();

        assert_eq!(manifest.order, vec!["decider".to_string()]);
    }

    #[test]
    fn a_file_of_an_unnamed_model_is_not_kept() {
        let manifest = NpuManifest::parse("file ghost part.bin 10 sha256a").unwrap();

        assert!(manifest.models.is_empty());
        assert_eq!(manifest.order, Vec::<String>::new());
    }

    #[test]
    fn a_size_that_is_not_a_number_counts_as_zero() {
        let content = "model decider repo=org/a revision=abc task=t devices=npu\n\
                       file decider a.bin many sha256a";
        let manifest = NpuManifest::parse(content).unwrap();

        assert_eq!(manifest.models["decider"].total_size(), 0);
    }

    #[test]
    fn test_host_memory_gib() {
        let mem = host_memory_gib();
        assert_eq!(mem.is_some(), mem.is_some_and(|value| value > 0));
    }
}
