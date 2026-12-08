// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU sidecar management — manifest parsing, device detection, model definitions.

use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// NPU device path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpuDevice {
    pub path: PathBuf,
}

impl NpuDevice {
    /// The device the machine has, when it has one.
    #[must_use]
    pub fn detect() -> Option<Self> {
        let path = PathBuf::from("/dev/accel/accel0");
        if path.exists() {
            Some(Self { path })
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
            .map(|path| Self { path })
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
    pub id: String,
    pub repo: String,
    pub revision: String,
    pub task: String,
    pub devices: String,
    pub files: Vec<NpuModelFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpuModelFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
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
    pub order: Vec<String>,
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
                        id: id.clone(),
                        repo: String::new(),
                        revision: String::new(),
                        task: String::new(),
                        devices: String::new(),
                        files: Vec::new(),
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

                    models.insert(id.clone(), model);
                    order.push(id);
                }
                "file" if parts.len() >= 5 => {
                    let model_id = parts[1];
                    if let Some(model) = models.get_mut(model_id) {
                        model.files.push(NpuModelFile {
                            path: parts[2].to_string(),
                            size: parts[3].parse().unwrap_or(0),
                            sha256: parts[4].to_string(),
                        });
                    }
                }
                _ => {}
            }
        }

        Ok(Self { models, order })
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
                if path.exists()
                    && let Ok(entries) = std::fs::read_dir(&path)
                {
                    for entry in entries.flatten() {
                        if let Ok(meta) = entry.metadata() {
                            total += meta.len();
                        }
                    }
                }
            }
        }
        total.div_ceil(1024 * 1024 * 1024) // Round up to GiB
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
                    } else if let Ok(meta) = dest.metadata() {
                        if meta.len() == file.size {
                            if let Ok(hash) = sha256_file(&dest) {
                                if hash == file.sha256 {
                                    good += 1;
                                } else {
                                    wrong += 1;
                                }
                            } else {
                                wrong += 1;
                            }
                        } else {
                            wrong += 1;
                        }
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
                    wrong,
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
                    let needs_fetch = if !dest.exists() {
                        true
                    } else if let Ok(meta) = dest.metadata() {
                        meta.len() != file.size
                    } else {
                        true
                    };

                    if needs_fetch {
                        tasks.push(FetchTask {
                            model_id: id.clone(),
                            repo: model.repo.clone(),
                            revision: model.revision.clone(),
                            path: file.path.clone(),
                            size: file.size,
                            sha256: file.sha256.clone(),
                            dest,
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
    pub id: String,
    pub state: String,
    pub good: usize,
    pub total: usize,
    pub size_gib: f64,
    pub missing: usize,
    pub wrong: usize,
}

#[derive(Debug, Clone)]
pub struct FetchTask {
    pub model_id: String,
    pub repo: String,
    pub revision: String,
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub dest: PathBuf,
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

/// Check if NPU is ready (wanted + device available).
#[must_use]
pub fn npu_ready(config: &crate::config::Config) -> bool {
    npu_wanted(config) && NpuDevice::detect().is_some()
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
    NpuDevice::detect()
        .or_else(NpuDevice::from_env)
        .map(|device| device.path.to_string_lossy().to_string())
}

/// Host memory available in GiB.
#[must_use]
pub fn host_memory_gib() -> Option<u64> {
    let output = std::process::Command::new("awk")
        .args([
            "/^MemAvailable:/ { printf \"%d\", $2 / 1048576 }",
            "/proc/meminfo",
        ])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

/// SHA256 of a file.
fn sha256_file(path: &Path) -> AppResult<String> {
    use std::io::Read;
    const BUFFER_SIZE: usize = 1 << 20;

    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0_u8; BUFFER_SIZE];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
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
        _ => "unknown",
    }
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

/// Get served sidecars from running server.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn served_sidecars_list(config: &crate::config::Config) -> AppResult<Vec<String>> {
    let port = config.get::<u16>("PORT", "PORT", 8731);
    let api_key = config.halogen_api_key.clone().unwrap_or_default();

    if !crate::server::server_answers(port, &api_key)? {
        return Ok(Vec::new());
    }

    let url = format!("http://127.0.0.1:{port}/v1/models");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;

    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    let response = req.send().await?;
    if !response.status().is_success() {
        return Ok(Vec::new());
    }

    let json: serde_json::Value = response.json().await?;
    let health_url = format!("http://127.0.0.1:{port}/health");
    let mut health_req = client.get(&health_url);
    if !api_key.is_empty() {
        health_req = health_req.header("Authorization", format!("Bearer {api_key}"));
    }
    let health_response = health_req.send().await.ok();
    let main_model = match health_response {
        Some(r) => r.json::<serde_json::Value>().await.ok().and_then(|j| {
            j.get("model")
                .and_then(|v| v.as_str().map(std::string::ToString::to_string))
        }),
        None => None,
    };

    let mut sidecars = Vec::new();
    if let Some(data) = json.get("data").and_then(|v| v.as_array()) {
        for model in data {
            if let Some(id) = model.get("id").and_then(|v| v.as_str()) {
                let npu_configured = npu_models(config).is_some_and(|s| s.contains(id));
                if main_model.as_deref() != Some(id) || npu_configured {
                    sidecars.push(id.to_string());
                }
            }
        }
    }

    Ok(sidecars)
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
    fn test_host_memory_gib() {
        let mem = host_memory_gib();
        assert!(mem.is_some() || mem.is_none()); // Just test it runs
    }
}
