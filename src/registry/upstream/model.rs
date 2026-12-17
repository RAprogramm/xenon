// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The facts the upstream publishes, as plain data.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Image repository published by the upstream author.
pub const IMAGE_REPOSITORY: &str = "ghcr.io/peonist-ai/halogen-flash-server";
/// Host serving that repository.
pub const IMAGE_HOST: &str = "ghcr.io";
/// Repository path on that host.
pub const IMAGE_REPO_PATH: &str = "peonist-ai/halogen-flash-server";

/// One file in a weights repository.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamFile {
    /// Path inside the repository.
    pub path:   String,
    /// Size in bytes.
    pub size:   u64,
    /// SHA256 of the file, when the repository publishes one.
    pub sha256: Option<String>
}

/// What the upstream publishes about one model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamModel {
    /// Registry key of the model.
    pub key:         String,
    /// Human-readable name.
    pub label:       String,
    /// Weights repository on Hugging Face.
    pub hf_repo:     String,
    /// Image tag the model runs in, when it has one of its own.
    pub image_tag:   Option<String>,
    /// Checkpoint file the model runs.
    pub checkpoint:  Option<String>,
    /// Context length in tokens.
    pub context:     Option<u64>,
    /// Model name the engine serves when the model runs alone.
    pub serve_model: Option<String>,
    /// Files the weights repository carries.
    pub files:       Vec<UpstreamFile>
}

impl UpstreamModel {
    /// Size of one file in the weights repository.
    ///
    /// # Arguments
    ///
    /// * `path` — path of the file inside the repository.
    ///
    /// # Returns
    ///
    /// The size in bytes, or `None` when the repository does not carry the
    /// file.
    #[must_use]
    pub fn file_size(&self, path: &str) -> Option<u64> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.size)
    }

    /// SHA256 of one file in the weights repository.
    ///
    /// # Arguments
    ///
    /// * `path` — path of the file inside the repository.
    ///
    /// # Returns
    ///
    /// The checksum, or `None` when the repository does not publish one.
    #[must_use]
    pub fn file_sha256(&self, path: &str) -> Option<String> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .and_then(|file| file.sha256.clone())
    }

    /// File whose name ends with the given suffix.
    ///
    /// # Arguments
    ///
    /// * `suffix` — ending of the file name, for example `-v2.hgn`.
    ///
    /// # Returns
    ///
    /// The matching file, or `None` when the repository carries no such file.
    #[must_use]
    pub fn file_by_suffix(&self, suffix: &str) -> Option<&UpstreamFile> {
        self.files.iter().find(|file| file.path.ends_with(suffix))
    }

    /// Total size of the weights repository in bytes.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Reports whether every published file sits in the folder at its size.
    ///
    /// A folder where each file carries the size the catalog gives it holds a
    /// complete download. A smaller or missing file means an interrupted one.
    ///
    /// # Arguments
    ///
    /// * `dir` — the folder that holds the weights.
    #[must_use]
    pub fn files_complete(&self, dir: &std::path::Path) -> bool {
        self.files.iter().all(|file| {
            dir.join(&file.path)
                .metadata()
                .is_ok_and(|meta| meta.len() == file.size)
        })
    }
}

/// What the upstream publishes about the images.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamImage {
    /// Repository the images live in.
    pub repository: String,
    /// Every tag the repository publishes.
    pub tags:       Vec<String>,
    /// Version the newest stable image carries.
    pub version:    Option<String>,
    /// Default environment the newest stable image ships with.
    pub env:        BTreeMap<String, String>
}

/// Everything the upstream publishes, gathered in one place.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamRegistry {
    /// When the answer was gathered, in seconds since the Unix epoch.
    pub fetched_at: u64,
    /// Image facts.
    pub image:      UpstreamImage,
    /// Model facts, keyed by registry key.
    pub models:     BTreeMap<String, UpstreamModel>
}

impl UpstreamRegistry {
    /// Model facts for one key.
    ///
    /// # Arguments
    ///
    /// * `key` — registry key of the model.
    ///
    /// # Returns
    ///
    /// The model facts, or `None` when the upstream does not publish them.
    #[must_use]
    pub fn model(&self, key: &str) -> Option<&UpstreamModel> {
        self.models.get(key)
    }

    /// Newest tag with the given suffix.
    ///
    /// # Arguments
    ///
    /// * `suffix` — ending of the tag, for example `-inkling-preview`.
    ///
    /// # Returns
    ///
    /// The tag, or `None` when the repository publishes no such tag.
    #[must_use]
    pub fn latest_tag_with_suffix(&self, suffix: &str) -> Option<String> {
        newest_tag(&self.image.tags, |tag| tag.ends_with(suffix)).map(str::to_string)
    }

    /// Newest stable version the repository publishes.
    #[must_use]
    pub fn latest_stable_version(&self) -> Option<String> {
        newest_stable_tag(&self.image.tags).map(str::to_string)
    }
}

/// The newest tag a predicate accepts, by version order.
///
/// The registry does not promise an order for the tag list, so the newest
/// tag is the one with the highest version, not the first one listed.
///
/// # Arguments
///
/// * `tags` — every tag the repository publishes.
/// * `keep` — tells the tags the answer is chosen from from the rest.
///
/// # Returns
///
/// The newest tag the predicate accepts, or `None` when it accepts none.
pub fn newest_tag(tags: &[String], keep: impl Fn(&str) -> bool) -> Option<&str> {
    tags.iter()
        .filter(|tag| keep(tag.as_str()))
        .max_by_key(|tag| version_key(tag))
        .map(String::as_str)
}

/// The newest stable tag, by version order.
///
/// # Arguments
///
/// * `tags` — every tag the repository publishes.
///
/// # Returns
///
/// The newest stable tag, or `None` when the repository publishes none.
pub fn newest_stable_tag(tags: &[String]) -> Option<&str> {
    newest_tag(tags, is_stable_tag)
}

/// Numeric parts of a tag, used to order versions.
fn version_key(tag: &str) -> Vec<u64> {
    tag.split('.')
        .map(|part| {
            part.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        })
        .collect()
}

/// Whether a tag names a stable release rather than a preview.
fn is_stable_tag(tag: &str) -> bool {
    !tag.contains("preview") && tag.chars().next().is_some_and(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_key_orders_versions() {
        let mut tags = vec![
            "0.9.0".to_string(),
            "0.22.3".to_string(),
            "0.10.0".to_string(),
        ];
        tags.sort_by_key(|tag| version_key(tag));
        assert_eq!(tags, vec!["0.9.0", "0.10.0", "0.22.3"]);
    }

    #[test]
    fn test_version_key_reads_preview_tags() {
        let mut tags = [
            "0.18.14-flint-preview".to_string(),
            "0.21.0-flint-preview".to_string()
        ];
        tags.sort_by_key(|tag| version_key(tag));
        assert_eq!(tags[1], "0.21.0-flint-preview");
    }

    #[test]
    fn test_stable_tag_detection() {
        assert!(is_stable_tag("0.22.3"));
        assert!(!is_stable_tag("0.21.0-flint-preview"));
        assert!(!is_stable_tag("latest"));
    }

    fn two_file_model() -> UpstreamModel {
        UpstreamModel {
            key:         "test-model".to_string(),
            label:       "Test".to_string(),
            hf_repo:     "owner/test".to_string(),
            image_tag:   None,
            checkpoint:  None,
            context:     None,
            serve_model: None,
            files:       vec![
                UpstreamFile {
                    path:   "checkpoint.hgn".to_string(),
                    size:   4,
                    sha256: None
                },
                UpstreamFile {
                    path:   "tokenizer/tok.json".to_string(),
                    size:   2,
                    sha256: None
                },
            ]
        }
    }

    #[test]
    fn files_complete_needs_every_file_at_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let model = two_file_model();
        std::fs::create_dir_all(dir.path().join("tokenizer")).unwrap();
        std::fs::write(dir.path().join("checkpoint.hgn"), b"1234").unwrap();
        assert!(!model.files_complete(dir.path()));
        std::fs::write(dir.path().join("tokenizer/tok.json"), b"ab").unwrap();
        assert!(model.files_complete(dir.path()));
        std::fs::write(dir.path().join("checkpoint.hgn"), b"123").unwrap();
        assert!(!model.files_complete(dir.path()));
    }
}
