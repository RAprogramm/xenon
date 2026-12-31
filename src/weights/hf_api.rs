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

use crate::{error::AppResult, weights::HF_REPO_ID};

/// How long one catalog request may take.
const CATALOG_TIMEOUT: Duration = Duration::from_secs(30);

/// Remote file info from HF tree API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteFileInfo {
    pub path:   String,
    pub sha256: String,
    pub size:   u64
}

/// What the model info endpoint states for one repository: the SHA of its
/// newest commit and the date that commit carries, in short form.
#[derive(Debug, Clone)]
pub struct RemoteInfo {
    /// The SHA of the repository's newest commit, empty when the endpoint
    /// states none.
    pub sha:           String,
    /// The date of that commit as `2026-12-29`, `None` when the endpoint
    /// states none.
    pub last_modified: Option<String>
}

/// Hugging Face API client.
#[derive(Debug, Clone)]
pub struct HfApi {
    agent:          Agent,
    tree_api_url:   String,
    model_info_url: String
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
        Self::with_repo(HF_REPO_ID)
    }

    /// Build the client for another repository.
    ///
    /// # Arguments
    ///
    /// * `repo_id` — the repository on Hugging Face.
    #[must_use]
    pub fn with_repo(repo_id: &str) -> Self {
        let repo_root = format!("https://huggingface.co/api/models/{repo_id}");
        Self {
            agent:          Self::agent(),
            tree_api_url:   format!("{repo_root}/tree/main"),
            model_info_url: repo_root
        }
    }

    /// Read one address of the catalog as a JSON document.
    ///
    /// # Errors
    ///
    /// Returns an error when the catalog cannot be read or answers with no
    /// document.
    fn get_json(&self, url: &str) -> AppResult<serde_json::Value> {
        let mut response =
            self.agent
                .get(url)
                .call()
                .map_err(|error| crate::error::AppError::NetworkError {
                    message: format!("the model catalog is unreachable: {error}")
                })?;
        let body = response.body_mut().read_to_string().map_err(|error| {
            crate::error::AppError::NetworkError {
                message: format!("the model catalog cannot be read: {error}")
            }
        })?;
        Ok(serde_json::from_str(&body)?)
    }

    /// Fetch the file listing from the HF tree API.
    ///
    /// The stock checks measure the LFS files of a checkpoint, so this
    /// listing keeps those alone. The added models read theirs with
    /// [`HfApi::fetch_tree_tolerant`].
    ///
    /// # Errors
    ///
    /// Returns an error when the catalog cannot be read.
    pub fn fetch_tree(&self) -> AppResult<Vec<RemoteFileInfo>> {
        Ok(tree_files_from_json(&self.get_json(&self.tree_api_url)?))
    }

    /// Fetch the file listing the way the added-model discovery reads it.
    ///
    /// Every file entry counts, an ordinary one alike: the checksums of the
    /// new storage backends are not always the git sha256 the stock parse
    /// insists on, and an entry whose checksum the listing hides or masks
    /// still carries its path and its size into the checks.
    ///
    /// # Errors
    ///
    /// Returns an error when the catalog cannot be read.
    pub fn fetch_tree_tolerant(&self) -> AppResult<Vec<RemoteFileInfo>> {
        Ok(tree_files_tolerant(&self.get_json(&self.tree_api_url)?))
    }

    /// Fetch the full recursive file listing of the repository with the
    /// tolerant parser, following `Link: rel="next"` pagination until the
    /// last page.
    ///
    /// Nested files (such as `tokenizer/tokenizer.json`) stay in the result,
    /// so an added-model refresh never treats subfolder files as unlisted.
    ///
    /// # Errors
    ///
    /// Returns an error when any page cannot be read or parsed.
    pub fn fetch_tree_recursive_tolerant(&self) -> AppResult<Vec<RemoteFileInfo>> {
        const MAX_PAGES: usize = 100;
        let mut files = Vec::new();
        let mut url = format!("{}?recursive=true", self.tree_api_url);
        for _ in 0..MAX_PAGES {
            let mut response =
                self.agent
                    .get(&url)
                    .call()
                    .map_err(|error| crate::error::AppError::NetworkError {
                        message: format!("the model catalog is unreachable: {error}")
                    })?;
            let next = response
                .headers()
                .get("link")
                .and_then(|value| value.to_str().ok())
                .and_then(crate::registry::upstream::link_next_url);
            let body = response.body_mut().read_to_string().map_err(|error| {
                crate::error::AppError::NetworkError {
                    message: format!("the model catalog cannot be read: {error}")
                }
            })?;
            let json: serde_json::Value = serde_json::from_str(&body)?;
            files.extend(tree_files_tolerant(&json));
            let Some(next) = next else {
                return Ok(files);
            };
            url = next;
        }
        Err(crate::error::AppError::NetworkError {
            message: "the model catalog exceeded the pagination limit".to_string()
        })
    }

    /// What the model info endpoint states for the repository: the SHA of
    /// its newest commit and that commit's date.
    ///
    /// # Errors
    ///
    /// Returns an error when the endpoint cannot be read.
    pub fn fetch_info(&self) -> AppResult<RemoteInfo> {
        let mut response = self
            .agent
            .get(&self.model_info_url)
            .call()
            .map_err(|error| crate::error::AppError::NetworkError {
                message: format!("the model catalog is unreachable: {error}")
            })?;
        let body = response.body_mut().read_to_string().map_err(|error| {
            crate::error::AppError::NetworkError {
                message: format!("the model catalog cannot be read: {error}")
            }
        })?;
        let json: serde_json::Value = serde_json::from_str(&body)?;
        Ok(RemoteInfo {
            sha:           json
                .get("sha")
                .and_then(|sha| sha.as_str())
                .unwrap_or_default()
                .to_string(),
            last_modified: last_modified_from_json(&json)
        })
    }

    /// The commit date of one revision of the repository: the `date` the
    /// commits endpoint states for the commit whose id equals `sha`.
    ///
    /// # Arguments
    ///
    /// * `sha` — the commit the date is read for.
    ///
    /// # Errors
    ///
    /// Returns an error when the endpoint cannot be read or the answer
    /// carries no date for the commit.
    pub fn fetch_commit_date(&self, sha: &str) -> AppResult<String> {
        let url = format!("{}/commits/{sha}", self.model_info_url);
        let mut response =
            self.agent
                .get(&url)
                .call()
                .map_err(|error| crate::error::AppError::NetworkError {
                    message: format!("the model catalog is unreachable: {error}")
                })?;
        let body = response.body_mut().read_to_string().map_err(|error| {
            crate::error::AppError::NetworkError {
                message: format!("the model catalog cannot be read: {error}")
            }
        })?;
        let json: serde_json::Value = serde_json::from_str(&body)?;
        commit_date_from_json(&json, sha).ok_or_else(|| crate::error::AppError::NetworkError {
            message: format!("the model catalog states no date for commit {sha}")
        })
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

/// The `lastModified` stamp of a model info JSON document, in short form.
///
/// # Arguments
///
/// * `json` — the parsed answer of the model info endpoint.
///
/// # Returns
///
/// The date part of the stamp, as `2026-12-29`, or `None` when the
/// document carries no stamp.
fn last_modified_from_json(json: &serde_json::Value) -> Option<String> {
    let stamp = json.get("lastModified")?.as_str()?;
    let date = stamp.split('T').next().unwrap_or(stamp);
    if date.is_empty() {
        None
    } else {
        Some(date.to_string())
    }
}

/// The `date` the commits endpoint states for the commit whose `id` equals
/// the given SHA, in short form.
///
/// # Arguments
///
/// * `json` — the parsed answer of the commits endpoint: one entry per commit,
///   newest first.
/// * `sha` — the commit the date is read for.
///
/// # Returns
///
/// The date part of the stamp, as `2026-11-26`, or `None` when the answer
/// carries no entry for the commit.
fn commit_date_from_json(json: &serde_json::Value, sha: &str) -> Option<String> {
    let entry = json
        .as_array()?
        .iter()
        .find(|entry| entry.get("id").and_then(|id| id.as_str()) == Some(sha))?;
    let stamp = entry.get("date")?.as_str()?;
    let date = stamp.split('T').next().unwrap_or(stamp);
    if date.is_empty() {
        None
    } else {
        Some(date.to_string())
    }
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

/// The file entries of a tree JSON document, keeping every file entry.
///
/// A directory is not a file and stays out. A checksum the document hides or
/// masks reads as empty, and an entry keeps its path and its size all the
/// same: a record built from these entries leaves the checksum out.
///
/// # Arguments
///
/// * `json` — the parsed tree answer.
///
/// # Returns
///
/// One entry per file the document lists.
#[must_use]
pub fn tree_files_tolerant(json: &serde_json::Value) -> Vec<RemoteFileInfo> {
    let Some(array) = json.as_array() else {
        return Vec::new();
    };
    array
        .iter()
        .filter_map(|entry| {
            if entry.get("type").and_then(|value| value.as_str()) == Some("directory") {
                return None;
            }
            let path = entry.get("path")?.as_str()?;
            let size = entry.get("size")?.as_u64()?;
            let sha256 = entry
                .get("lfs")
                .and_then(|lfs| lfs.get("oid"))
                .and_then(|oid| oid.as_str())
                .filter(|oid| oid.len() == 64 && oid.chars().all(|c| c.is_ascii_hexdigit()))
                .unwrap_or("")
                .to_string();
            Some(RemoteFileInfo {
                path: path.to_string(),
                sha256,
                size
            })
        })
        .collect()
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

    #[test]
    fn the_last_modified_stamp_reads_as_a_short_date() {
        let json = serde_json::json!({
            "id": "peonist-ai/halogen-qwen3.8-flash-next",
            "sha": "136c58fea878e6743168abdd21e79eb16b36e466",
            "lastModified": "2026-12-29T02:36:48.000Z"
        });
        assert_eq!(
            last_modified_from_json(&json).as_deref(),
            Some("2026-12-29")
        );
    }

    #[test]
    fn a_document_without_the_stamp_carries_no_date() {
        let json = serde_json::json!({"id": "peonist-ai/model"});
        assert_eq!(last_modified_from_json(&json), None);
    }
}
