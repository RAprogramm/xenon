// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Models the user adds beyond the stock catalog.
//!
//! An added model is catalog data, not code: the Hugging Face author or
//! repository it came from, the checkpoint the engine loads, and the file
//! list the downloader walks. The declarations live in `models.toml` beside
//! the other xenon settings, and the weights land in a folder of their own
//! under the models root.

use std::{
    fs::{create_dir_all, read_to_string, write},
    path::PathBuf,
    thread::sleep
};

use serde::{Deserialize, Serialize};
use xenon_models::catalog::Task;

use crate::{
    cli::output::warn,
    config::{Config, base_config_dir},
    error::{AppError, AppResult},
    registry::upstream::{UpstreamFile, UpstreamModel, account_repos}
};

/// The file the added models live in.
const LOCAL_FILE_NAME: &str = "models.toml";

/// One model the user added, as the catalog stores it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalModel {
    /// The catalog entry: repository, checkpoint, files.
    pub model: UpstreamModel,
    /// The task the model serves, read from the repository it came from.
    #[serde(default)]
    pub task:  Task
}

impl LocalModel {
    /// The folder the weights live in, following the stock model folders.
    #[must_use]
    pub fn dir(&self, config: &Config) -> PathBuf {
        local_dir(&self.model.key, config)
    }

    /// The account that published the weights this record points at: the
    /// owner of the repository it was added from.
    #[must_use]
    pub fn publisher(&self) -> &str {
        self.model.hf_repo.split('/').next().unwrap_or_default()
    }

    /// Whether the weights folder holds every file at its published size.
    #[must_use]
    pub fn is_downloaded(&self, config: &Config) -> bool {
        let dir = self.dir(config);
        dir.exists() && self.model.files_complete(&dir)
    }
}

/// The folder an added model's weights live in.
///
/// The folder is the sibling of the stock model folders, so one setting
/// moves the added models with the others.
#[must_use]
pub fn local_dir(name: &str, config: &Config) -> PathBuf {
    let named = config.get_string("MODELS_DIR", "MODELS_DIR", "");
    let home_root = || {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/"))
            .join("models/halogen")
    };
    let root = if named.is_empty() {
        home_root()
    } else {
        let named_path = PathBuf::from(&named);
        named_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(home_root, std::path::Path::to_path_buf)
    };
    root.join(name)
}

/// The file the added models live in.
#[must_use]
pub fn local_catalog_path() -> PathBuf {
    base_config_dir().join(LOCAL_FILE_NAME)
}

/// Read every added model, in file order.
///
/// # Errors
///
/// Returns an error when the file exists but cannot be read or parsed.
pub fn load() -> AppResult<Vec<LocalModel>> {
    let path = local_catalog_path();
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = read_to_string(&path)?;
    toml::from_str::<LocalFile>(&text)
        .map(|file| file.models)
        .map_err(|error| AppError::Generic {
            message: format!("the added-model catalog is broken: {error}")
        })
}

/// Write every added model, replacing the file.
///
/// # Errors
///
/// Returns an error when the folder cannot be created or the write fails.
pub fn save(models: &[LocalModel]) -> AppResult<()> {
    let path = local_catalog_path();
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }
    let text = toml::to_string_pretty(&LocalFile {
        models: models.to_vec()
    })
    .map_err(|error| AppError::Generic {
        message: format!("the added-model catalog cannot be written: {error}")
    })?;
    write(&path, text)?;
    Ok(())
}

/// Find one added model by its key.
#[must_use]
pub fn find(name: &str) -> Option<LocalModel> {
    load()
        .ok()?
        .into_iter()
        .find(|entry| entry.model.key == name)
}

/// The source the user named: an author, a repository, or a full link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The Hugging Face account, as `owner`.
    pub owner: String,
    /// The one repository of that account, when the source named it.
    pub repo:  Option<String>
}

impl Source {
    /// The full repository path, when the source named one repository.
    #[must_use]
    pub fn repo_path(&self) -> Option<String> {
        self.repo
            .as_ref()
            .map(|repo| format!("{}/{}", self.owner, repo))
    }

    /// How the source reads in the report: the account, or the repository.
    #[must_use]
    pub fn display(&self) -> String {
        self.repo.as_ref().map_or_else(
            || self.owner.clone(),
            |repo| format!("{}/{}", self.owner, repo)
        )
    }
}

/// Read the source the command carries: `owner`, `owner/repo`, or a full
/// Hugging Face link to either.
///
/// # Errors
///
/// Returns an error when the source is not a usable Hugging Face account or
/// repository.
pub fn parse_source(input: &str) -> AppResult<Source> {
    let trimmed = input.trim().trim_end_matches('/');
    let path = trimmed
        .split_once("huggingface.co/")
        .map_or(trimmed, |(_, after)| after);
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let owner = parts.next().unwrap_or("");
    let repo = parts.next();
    if parts.next().is_some() || !valid_ident(owner) || repo.is_some_and(|repo| !valid_ident(repo))
    {
        return Err(AppError::InvalidArgument {
            details: format!(
                "`{input}` is not a Hugging Face author or repository. \
Expected `owner`, `owner/repo`, or a huggingface.co link to either"
            )
        });
    }
    Ok(Source {
        owner: owner.to_string(),
        repo:  repo.map(str::to_string)
    })
}

/// Whether a Hugging Face account or repository name is well formed.
fn valid_ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Every model of the source that carries halogen weights.
///
/// A repository carries weights when it holds a `.hgn` checkpoint that is
/// not a sidecar. An account is walked repository by repository, and the
/// accounts the stock catalog already covers are skipped.
///
/// # Errors
///
/// Returns an error when the listing or a repository read fails.
pub async fn scan(source: &Source) -> AppResult<Vec<LocalModel>> {
    let candidates = if let Some(repo) = &source.repo {
        vec![format!("{}/{}", source.owner, repo)]
    } else {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|error| AppError::NetworkError {
                message: format!("the Hugging Face listing cannot be built: {error}")
            })?;
        account_repos(&client, &source.owner).await?
    };
    if candidates.is_empty() {
        return Err(AppError::ModelNotFound {
            key: format!(
                "the account `{}` carries no repositories on Hugging Face",
                source.owner
            )
        });
    }
    let mut found = Vec::new();
    let mut failed = 0usize;
    let mut batch_names: Vec<String> = Vec::new();
    for (index, repo) in candidates.iter().enumerate() {
        if index > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
        let Ok(files) = fetch_tree_with_retry(repo) else {
            failed += 1;
            continue;
        };
        let Some(model) = model_from_repo(repo, files, &|name: &str| {
            crate::registry::MODEL_KEYS
                .iter()
                .any(|key| key.as_str() == name)
                || found
                    .iter()
                    .any(|entry: &LocalModel| entry.model.key == name)
                || batch_names.iter().any(|held| held == name)
        }) else {
            continue;
        };
        let task = task_of(repo);
        batch_names.push(model.key.clone());
        found.push(LocalModel {
            model,
            task
        });
    }
    if failed > 0 {
        warn(&format!(
            "{failed} repositories could not be read — a rate limit or a network hiccup. Run the command again to pick them up."
        ));
    }
    Ok(found)
}

/// The file listing of one repository, retried once when the first read fails.
///
/// The parse is tolerant: a file counts even when the listing carries no
/// usable checksum, because the checksums of the new storage backends are
/// not always the git sha256 the stock parser insists on.
fn fetch_tree_with_retry(repo: &str) -> AppResult<Vec<crate::weights::RemoteFileInfo>> {
    let url = format!("https://huggingface.co/api/models/{repo}/tree/main");
    let read = || {
        ureq::agent()
            .get(&url)
            .call()
            .and_then(|response| response.into_body().read_to_string())
    };
    let body = read()
        .or_else(|_| {
            sleep(std::time::Duration::from_secs(1));
            read()
        })
        .map_err(|error| AppError::NetworkError {
            message: format!("the file listing of {repo} cannot be read: {error}")
        })?;
    let json: serde_json::Value = serde_json::from_str(&body)?;
    Ok(tree_files_tolerant(&json))
}

/// The file listings of a tree answer, keeping every file entry.
fn tree_files_tolerant(json: &serde_json::Value) -> Vec<crate::weights::RemoteFileInfo> {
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
            Some(crate::weights::RemoteFileInfo {
                path: path.to_string(),
                sha256,
                size
            })
        })
        .collect()
}

/// Build the catalog entry of one repository, when it carries weights.
///
/// # Arguments
///
/// * `repo` — the repository to read.
/// * `files` — the files the repository carries.
/// * `taken` — tells the names the stock catalog and the records already hold,
///   the ones a new name must not collide with.
fn model_from_repo(
    repo: &str,
    files: Vec<crate::weights::RemoteFileInfo>,
    taken: &impl Fn(&str) -> bool
) -> Option<UpstreamModel> {
    let files: Vec<UpstreamFile> = files
        .into_iter()
        .filter(|file| !file.path.starts_with('.') && file.size > 0)
        .map(|file| UpstreamFile {
            path:   file.path.clone(),
            size:   file.size,
            sha256: Some(file.sha256).filter(|sha| !sha.is_empty())
        })
        .collect();
    let mut checkpoints: Vec<&UpstreamFile> = files
        .iter()
        .filter(|file| file.path.to_ascii_lowercase().ends_with(".hgn") && !is_sidecar(&file.path))
        .collect();
    if checkpoints.is_empty() {
        return None;
    }
    checkpoints.sort_by_key(|file| std::cmp::Reverse(file.size));
    let short = repo.rsplit('/').next().unwrap_or(repo);
    Some(UpstreamModel {
        key: derive_key(repo, taken),
        label: short.to_string(),
        hf_repo: repo.to_string(),
        image_tag: None,
        checkpoint: Some(checkpoints[0].path.clone()),
        context: None,
        serve_model: None,
        files
    })
}

/// The name the commands carry an added model by.
///
/// The name is the repository's short name in lower case; when the stock
/// catalog or a record already holds it, the account that published the
/// repository prefixes it. Two repositories of one account never share a
/// short name, so the prefixed name is unique.
fn derive_key(repo: &str, taken: &impl Fn(&str) -> bool) -> String {
    let short = repo.rsplit('/').next().unwrap_or(repo);
    let plain: String = short.chars().map(|c| c.to_ascii_lowercase()).collect();
    if !taken(&plain) {
        return plain;
    }
    format!("{}-{}", repo.split('/').next().unwrap_or(""), plain)
}

/// Whether a repository file is a sidecar rather than the checkpoint.
fn is_sidecar(path: &str) -> bool {
    ["ngram", "drafter", "vision", "overlay", "dflash"]
        .iter()
        .any(|part| path.contains(part))
}

/// The task a repository serves, read from its name.
///
/// A checkpoint that speaks for a task names it — an ASR model, a TTS one,
/// an embedder — and the rest serve the chat. The record carries the answer
/// so the list and the MCP tools show what the model does without guessing.
fn task_of(repo: &str) -> Task {
    let name = repo.rsplit('/').next().unwrap_or(repo).to_ascii_lowercase();
    if name.contains("asr") {
        Task::Transcribe
    } else if name.contains("tts") {
        Task::Speak
    } else if name.contains("embed") {
        Task::Embed
    } else if name.contains("rerank") {
        Task::Rerank
    } else if name.contains("decider") || name.contains("d3-") {
        Task::Decide
    } else if name.contains("guard") {
        Task::Moderate
    } else if name.contains("flux") || name.contains("image") {
        Task::Image
    } else {
        Task::Chat
    }
}

/// The file format of the added models.
#[derive(Debug, Serialize, Deserialize)]
struct LocalFile {
    /// Every added model.
    models: Vec<LocalModel>
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(path: &str, size: u64) -> crate::weights::RemoteFileInfo {
        crate::weights::RemoteFileInfo {
            path: path.to_string(),
            sha256: String::new(),
            size
        }
    }

    #[test]
    fn the_source_reads_every_shape() {
        let cases = [
            ("johnlockejrr", ("johnlockejrr".to_string(), None)),
            (
                "johnlockejrr/Swift-Qwen4",
                ("johnlockejrr".to_string(), Some("Swift-Qwen4".to_string()))
            ),
            (
                "https://huggingface.co/johnlockejrr",
                ("johnlockejrr".to_string(), None)
            ),
            (
                "huggingface.co/johnlockejrr/Swift-Qwen4",
                ("johnlockejrr".to_string(), Some("Swift-Qwen4".to_string()))
            )
        ];
        for (input, expected) in cases {
            let source = parse_source(input).expect(input);
            assert_eq!(
                (source.owner.as_str(), source.repo.as_deref()),
                (expected.0.as_str(), expected.1.as_deref()),
                "{input}"
            );
        }
    }

    #[test]
    fn a_broken_source_is_rejected() {
        assert!(parse_source("a/b/c").is_err());
        assert!(parse_source("").is_err());
        assert!(parse_source("has space").is_err());
    }

    #[test]
    fn a_repository_without_weights_yields_nothing() {
        let files = vec![remote("README.md", 10), remote("weights.safetensors", 1000)];
        let taken = |_name: &str| false;
        assert!(model_from_repo("someone/model", files, &taken).is_none());
    }

    #[test]
    fn the_checkpoint_is_the_largest_plain_hgn() {
        let files = vec![
            remote("qwen4-ht4.hgn", 18_000),
            remote("qwen4-ngram.hgn", 20_000),
            remote("tokenizer/tokenizer.json", 1_000),
        ];
        let taken = |_name: &str| false;
        let model = model_from_repo("someone/Swift-Qwen4-ht4", files, &taken).expect("weights");
        assert_eq!(model.checkpoint.as_deref(), Some("qwen4-ht4.hgn"));
        assert_eq!(model.key, "swift-qwen4-ht4");
        assert_eq!(model.hf_repo, "someone/Swift-Qwen4-ht4");
        assert_eq!(model.files.len(), 3);
    }

    #[test]
    fn a_colliding_name_takes_the_publisher_as_its_prefix() {
        let taken = |name: &str| name == "swift";
        assert_eq!(derive_key("someone/Swift", &taken), "someone-swift");
        assert_eq!(derive_key("someone/Plain", &taken), "plain");
    }

    #[test]
    fn the_sidecar_names_are_recognized() {
        assert!(is_sidecar("qwen4-ngram.hgn"));
        assert!(is_sidecar("qwen4-drafter-v2.hgn"));
        assert!(is_sidecar("qwen4-vision.hgn"));
        assert!(!is_sidecar("qwen4-ht4.hgn"));
    }

    #[test]
    fn the_local_dir_sits_under_the_models_root() {
        let config = Config::default();
        let dir = local_dir("swift", &config);
        assert!(
            dir.to_string_lossy().ends_with("models/halogen/swift"),
            "{}",
            dir.display()
        );
    }

    #[test]
    fn the_task_of_a_repository_reads_its_name() {
        assert_eq!(task_of("someone/qwen3-asr-0.6b"), Task::Transcribe);
        assert_eq!(task_of("someone/qwen3-tts-0.6b"), Task::Speak);
        assert_eq!(task_of("someone/qwen3-embedding-4b"), Task::Embed);
        assert_eq!(task_of("someone/decider-0.8b"), Task::Decide);
        assert_eq!(task_of("someone/guard-0.6b"), Task::Moderate);
        assert_eq!(task_of("someone/flux2-klein-4b"), Task::Image);
        assert_eq!(task_of("someone/Swift-Qwen4-35B"), Task::Chat);
    }

    #[test]
    fn the_publisher_is_the_owner_of_the_repository() {
        let entry = LocalModel {
            task:  Task::Chat,
            model: crate::registry::upstream::UpstreamModel {
                key:         "swift".to_string(),
                label:       "Swift".to_string(),
                hf_repo:     "johnlockejrr/Swift".to_string(),
                image_tag:   None,
                checkpoint:  None,
                context:     None,
                serve_model: None,
                files:       Vec::new()
            }
        };
        assert_eq!(entry.publisher(), "johnlockejrr");
    }

    #[test]
    fn a_record_without_a_task_still_reads() {
        let text = r#"
[[models]]
source = "johnlockejrr"

[models.model]
key = "swift"
label = "Swift"
hf_repo = "johnlockejrr/Swift"
files = []
"#;
        let file: LocalFile = toml::from_str(text).expect("the old shape reads");
        assert_eq!(file.models.len(), 1);
        assert_eq!(file.models[0].task, Task::Chat);
        assert_eq!(file.models[0].publisher(), "johnlockejrr");
    }

    #[test]
    fn a_listing_with_masked_checksums_still_lists_the_files() {
        let json = serde_json::json!([
            {"type": "directory", "path": "tokenizer", "size": 0},
            {"type": "file", "path": "model.hgn", "size": 65_168_000_992u64,
             "lfs": {"oid": "****************************************************************", "size": 65_168_000_992u64}},
            {"type": "file", "path": "model-ngram.hgn", "size": 1000,
             "lfs": {"oid": "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2", "size": 1000}}
        ]);
        let files = tree_files_tolerant(&json);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].sha256, "");
        assert_eq!(files[1].sha256.len(), 64);
    }
}
