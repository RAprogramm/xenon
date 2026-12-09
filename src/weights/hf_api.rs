// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Hugging Face API client for weights metadata.

use std::{collections::HashMap, time::Duration};

use serde::{Deserialize, Serialize};
use ureq::Agent;

use crate::error::{AppError, AppResult};

/// Remote file info from HF tree API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteFileInfo {
    pub path:   String,
    pub sha256: String,
    pub size:   u64
}

/// Hugging Face API client.
#[derive(Debug, Clone)]
pub struct HfApi {
    agent:        Agent,
    repo_id:      String,
    tree_api_url: String
}

impl Default for HfApi {
    fn default() -> Self {
        Self::new()
    }
}

impl HfApi {
    /// The client the API talks through.
    ///
    /// The client is a blocking one, so it works the same from a command that
    /// waits for the answer and from one that runs inside the async runtime.
    fn agent() -> Agent {
        Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into()
    }

    /// Build the client for the weights repository.
    #[must_use]
    pub fn new() -> Self {
        Self {
            agent:        Self::agent(),
            repo_id:      "peonist-ai/halogen-qwen3.8-flash-next".to_string(),
            tree_api_url:
                "https://huggingface.co/api/models/peonist-ai/halogen-qwen3.8-flash-next/tree/main"
                    .to_string()
        }
    }

    /// Build the client for another repository.
    ///
    /// # Arguments
    ///
    /// * `repo_id` — the repository on Hugging Face.
    #[must_use]
    pub fn with_repo(repo_id: String) -> Self {
        let tree_api_url = format!("https://huggingface.co/api/models/{repo_id}/tree/main");

        Self {
            agent: Self::agent(),
            repo_id,
            tree_api_url
        }
    }

    /// Fetch the full file listing from the HF tree API.
    ///
    /// # Errors
    ///
    /// Returns an error when the catalog cannot be read.
    pub fn fetch_tree(&self) -> AppResult<Vec<RemoteFileInfo>> {
        let mut response =
            self.agent
                .get(&self.tree_api_url)
                .call()
                .map_err(|error| AppError::NetworkError {
                    message: format!("the model catalog is unreachable: {error}")
                })?;

        let body =
            response
                .body_mut()
                .read_to_string()
                .map_err(|error| AppError::NetworkError {
                    message: format!("the model catalog cannot be read: {error}")
                })?;
        let json: serde_json::Value = serde_json::from_str(&body)?;
        let mut files = Vec::new();

        if let Some(array) = json.as_array() {
            for entry in array {
                if let Some(lfs) = entry.get("lfs")
                    && let (Some(path), Some(sha256), Some(size)) = (
                        entry.get("path").and_then(|v| v.as_str()),
                        lfs.get("oid").and_then(|v| v.as_str()),
                        lfs.get("size").and_then(serde_json::Value::as_u64)
                    )
                    && sha256.len() == 64
                    && sha256.chars().all(|c| c.is_ascii_hexdigit())
                {
                    files.push(RemoteFileInfo {
                        path: path.to_string(),
                        sha256: sha256.to_string(),
                        size
                    });
                }
            }
        }

        Ok(files)
    }

    /// Get sha256 for a specific file.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn file_sha256(&self, file: &str) -> AppResult<String> {
        let tree = self.fetch_tree()?;
        tree.iter()
            .find(|f| f.path == file)
            .map(|f| f.sha256.clone())
            .ok_or_else(|| AppError::NetworkError {
                message: format!("File {file} not found in HF repo")
            })
    }

    /// Get file size for a specific file.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn file_size(&self, file: &str) -> AppResult<u64> {
        let tree = self.fetch_tree()?;
        tree.iter()
            .find(|f| f.path == file)
            .map(|f| f.size)
            .ok_or_else(|| AppError::NetworkError {
                message: format!("File {file} not found in HF repo")
            })
    }

    /// Build a map of path -> `RemoteFileInfo` for fast lookup.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn file_map(&self) -> AppResult<HashMap<String, RemoteFileInfo>> {
        let tree = self.fetch_tree()?;
        Ok(tree.into_iter().map(|f| (f.path.clone(), f)).collect())
    }

    /// Resolve URL for downloading a file.
    #[must_use]
    pub fn resolve_url(&self, file: &str) -> String {
        format!(
            "https://huggingface.co/{}/resolve/main/{}",
            self.repo_id, file
        )
    }
}

/// Offline fallback: read cached tree from disk.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_cached_tree(path: &std::path::Path) -> AppResult<Vec<RemoteFileInfo>> {
    let content = std::fs::read_to_string(path)?;
    let json: serde_json::Value = serde_json::from_str(&content)?;
    let mut files = Vec::new();

    if let Some(array) = json.as_array() {
        for entry in array {
            if let Some(lfs) = entry.get("lfs")
                && let (Some(path), Some(sha256), Some(size)) = (
                    entry.get("path").and_then(|v| v.as_str()),
                    lfs.get("oid").and_then(|v| v.as_str()),
                    lfs.get("size").and_then(serde_json::Value::as_u64)
                )
            {
                files.push(RemoteFileInfo {
                    path: path.to_string(),
                    sha256: sha256.to_string(),
                    size
                });
            }
        }
    }

    Ok(files)
}

/// Save tree to cache.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn save_tree_cache(path: &std::path::Path, files: &[RemoteFileInfo]) -> AppResult<()> {
    let json = serde_json::to_string_pretty(files)?;
    std::fs::write(path, json)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hf_api_creation() {
        let api = HfApi::new();
        assert_eq!(api.repo_id, "peonist-ai/halogen-qwen3.8-flash-next");
    }

    #[test]
    fn test_resolve_url() {
        let api = HfApi::new();
        let url = api.resolve_url("test-file.hgn");
        assert_eq!(
            url,
            "https://huggingface.co/peonist-ai/halogen-qwen3.8-flash-next/resolve/main/test-file.hgn"
        );
    }

    #[test]
    fn test_remote_file_info_serialization() {
        let info = RemoteFileInfo {
            path:   "test.hgn".to_string(),
            sha256: "abcdef1234567890".to_string(),
            size:   1024
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(json.contains("test.hgn"));
        assert!(json.contains("abcdef1234567890"));
    }
}
