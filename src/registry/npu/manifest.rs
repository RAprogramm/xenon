// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Parsed NPU manifest from the container image.

use std::{collections::HashMap, path::Path};

use serde::{Deserialize, Serialize};

use super::{
    model::{FetchTask, ModelCheckResult, NpuModel, NpuModelFile},
    queries::file_matches
};
use crate::error::AppResult;

/// Parsed NPU manifest from the container image.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpuManifest {
    pub models: HashMap<String, NpuModel>,
    pub order:  Vec<String>
}

/// Recursively calculate directory size in bytes.
pub fn dir_size_recursive(path: &Path) -> u64 {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
