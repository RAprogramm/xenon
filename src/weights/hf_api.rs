// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The Hugging Face catalog client.
//!
//! The client is `ureq`, and that is deliberate: the catalog is read from
//! code that runs inside the async runtime and from code that runs outside
//! it, and `reqwest::blocking` refuses the first case — it carries a tokio
//! runtime of its own and panics when it is entered from another one.
//! `ureq` answers both worlds without a runtime of its own.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::Agent;

use crate::{error::AppResult, weights::HF_TREE_API};

/// How long one catalog request may take.
const CATALOG_TIMEOUT: Duration = Duration::from_secs(30);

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
    tree_api_url: String
}

impl Default for HfApi {
    fn default() -> Self {
        Self::new()
    }
}

impl HfApi {
    /// The client the API talks through.
    fn agent() -> Agent {
        Agent::config_builder()
            .timeout_global(Some(CATALOG_TIMEOUT))
            .build()
            .into()
    }

    /// Build the client for the weights repository.
    #[must_use]
    pub fn new() -> Self {
        Self {
            agent:        Self::agent(),
            tree_api_url: HF_TREE_API.to_string()
        }
    }

    /// Build the client for another repository.
    ///
    /// # Arguments
    ///
    /// * `repo_id` — the repository on Hugging Face.
    #[must_use]
    pub fn with_repo(repo_id: &str) -> Self {
        let tree_api_url = format!("https://huggingface.co/api/models/{repo_id}/tree/main");
        Self {
            agent: Self::agent(),
            tree_api_url
        }
    }

    /// Fetch the full file listing from the HF tree API.
    ///
    /// # Errors
    ///
    /// Returns an error when the catalog cannot be read.
    pub fn fetch_tree(&self) -> AppResult<Vec<RemoteFileInfo>> {
        let mut response = self.agent.get(&self.tree_api_url).call().map_err(|error| {
            crate::error::AppError::NetworkError {
                message: format!("the model catalog is unreachable: {error}")
            }
        })?;
        let body = response.body_mut().read_to_string().map_err(|error| {
            crate::error::AppError::NetworkError {
                message: format!("the model catalog cannot be read: {error}")
            }
        })?;
        let json: serde_json::Value = serde_json::from_str(&body)?;
        Ok(tree_files_from_json(&json))
    }
}

/// The direct download address of one file of a repository.
///
/// # Arguments
///
/// * `repo` — the repository on Hugging Face.
/// * `revision` — the branch, tag, or commit the file is read from.
/// * `path` — the file path inside the repository.
#[must_use]
pub fn resolve_url(repo: &str, revision: &str, path: &str) -> String {
    format!("https://huggingface.co/{repo}/resolve/{revision}/{path}")
}

/// The file entries of a tree JSON document, keeping only well-formed hashes.
///
/// # Arguments
///
/// * `json` — the parsed tree answer or cached tree file.
///
/// # Returns
///
/// One entry per LFS file whose SHA256 is 64 hex digits.
fn tree_files_from_json(json: &serde_json::Value) -> Vec<RemoteFileInfo> {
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
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hf_api_creation() {
        let api = HfApi::new();
        assert!(format!("{api:?}").contains("peonist-ai/halogen-qwen3.8-flash-next"));
    }

    #[test]
    fn the_resolve_url_carries_repo_revision_and_path() {
        assert_eq!(
            resolve_url("peonist-ai/model", "main", "files/model.hgn"),
            "https://huggingface.co/peonist-ai/model/resolve/main/files/model.hgn"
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
