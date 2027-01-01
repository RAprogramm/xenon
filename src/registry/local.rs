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
    fs::{create_dir_all, read_to_string},
    path::PathBuf
};

use serde::{Deserialize, Serialize};
use xenon_models::catalog::Task;

use crate::{
    config::{Config, base_config_dir},
    error::{AppError, AppResult},
    paths::write_atomic,
    registry::{dir::models_root, upstream::UpstreamModel}
};

mod scan;
mod watch;

pub use scan::{checkpoint_of, scan};
pub use watch::{DEFAULT_AUTHORS, discover, watched};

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
    /// The folder the weights live in: the author's folder under the models
    /// root, beside the stock model folders.
    #[must_use]
    pub fn dir(&self, config: &Config) -> PathBuf {
        local_dir(&self.model, config)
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
/// The folder carries the author that published the weights, so the models
/// of one account stay together, and it sits beside the stock model
/// folders, so one setting moves the added models with the others. A
/// repository that names no author keeps its folder at the root.
#[must_use]
pub fn local_dir(model: &UpstreamModel, config: &Config) -> PathBuf {
    let root = models_root(config);
    match model.hf_repo.split_once('/') {
        Some((author, _)) => root.join(author).join(&model.key),
        None => root.join(&model.key)
    }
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

/// The added models whose files sit on disk whole, in file order.
///
/// An added model the download never finished, or one whose folder is gone,
/// is not on this machine and stays out: a report answers for the machine,
/// not for the catalog.
///
/// # Arguments
///
/// * `config` — the configuration the models root comes from.
/// * `models` — every added model the catalog file lists.
#[must_use]
pub fn on_disk(config: &Config, models: &[LocalModel]) -> Vec<LocalModel> {
    models
        .iter()
        .filter(|entry| entry.is_downloaded(config))
        .cloned()
        .collect()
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
    write_atomic(&path, &text)?;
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

/// The file format of the added models.
#[derive(Debug, Serialize, Deserialize)]
struct LocalFile {
    /// Every added model.
    models: Vec<LocalModel>
}

#[cfg(test)]
mod tests {
    use std::fs::write;

    use super::{
        scan::{derive_key, is_sidecar, model_from_repo, task_of},
        *
    };
    use crate::{registry::upstream::UpstreamFile, weights::hf_api::tree_files_tolerant};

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

    /// The sidecar match runs over the file name and the exact directory
    /// components: a directory whose name carries a marker as a substring
    /// (`revisions` carries `vision`) keeps its plain checkpoint a
    /// checkpoint, and the sidecar directories keep their files out.
    #[test]
    fn the_sidecar_directories_are_matched_exactly() {
        assert!(
            !is_sidecar("revisions/model.hgn"),
            "a plain checkpoint under `revisions/` is the checkpoint"
        );
        assert!(
            is_sidecar("vision/model.hgn"),
            "the vision directory holds sidecars"
        );
        assert!(
            is_sidecar("drafter/model.hgn"),
            "the drafter directory holds sidecars"
        );
        assert!(
            !is_sidecar("tokenizer/tokenizer.json"),
            "an ordinary nested file is not a sidecar"
        );
    }

    /// One file the record of an added model names.
    fn record_file(path: &str, size: u64) -> UpstreamFile {
        UpstreamFile {
            path: String::from(path),
            size,
            sha256: None
        }
    }

    /// An added model record carrying the given files.
    fn record_of(hf_repo: &str, files: Vec<UpstreamFile>) -> LocalModel {
        LocalModel {
            task:  Task::Chat,
            model: UpstreamModel {
                key: "swift".to_string(),
                label: "Swift".to_string(),
                hf_repo: hf_repo.to_string(),
                image_tag: None,
                checkpoint: None,
                context: None,
                serve_model: None,
                files
            }
        }
    }

    /// A configuration whose models root is the `halogen` folder of a
    /// temporary directory.
    fn rooted_config() -> (tempfile::TempDir, Config) {
        let root = tempfile::TempDir::new().expect("a folder of its own");
        let config = Config {
            models_dir: Some(root.path().join("halogen/main.hgn")),
            ..Config::default()
        };
        (root, config)
    }

    #[test]
    fn only_the_added_models_whose_files_are_whole_are_on_disk() {
        let (root, config) = rooted_config();
        let whole = root.path().join("halogen/whole/swift");
        create_dir_all(&whole).expect("the folder");
        write(whole.join("model.hgn"), b"1234").expect("the file");
        let listed = [
            record_of("whole/Swift", vec![record_file("model.hgn", 4)]),
            record_of("short/Swift", vec![record_file("model.hgn", 999)]),
            record_of("absent/Swift", vec![record_file("model.hgn", 4)])
        ];
        let taken = on_disk(&config, &listed);
        assert_eq!(
            taken.iter().map(LocalModel::publisher).collect::<Vec<_>>(),
            ["whole"],
            "an added model whose files are short, or whose folder is gone, is not on disk"
        );
    }

    fn model_of(hf_repo: &str) -> UpstreamModel {
        UpstreamModel {
            key:         "swift".to_string(),
            label:       "Swift".to_string(),
            hf_repo:     hf_repo.to_string(),
            image_tag:   None,
            checkpoint:  None,
            context:     None,
            serve_model: None,
            files:       Vec::new()
        }
    }

    #[test]
    fn the_local_dir_groups_the_weights_by_author() {
        let config = Config::default();
        let dir = local_dir(&model_of("peonist-ai/halogen-qwen4-35b-a3b-ht5"), &config);
        assert!(
            dir.to_string_lossy()
                .ends_with("models/halogen/peonist-ai/swift"),
            "{}",
            dir.display()
        );
    }

    #[test]
    fn the_author_folder_follows_models_dir() {
        let config = Config {
            models_dir: Some("/big/disk/weights/qwen".into()),
            ..Config::default()
        };
        let dir = local_dir(&model_of("swift/Swift"), &config);
        assert_eq!(dir.display().to_string(), "/big/disk/weights/swift/swift");
    }

    #[test]
    fn a_repository_without_an_author_keeps_its_folder_at_the_root() {
        let config = Config::default();
        let dir = local_dir(&model_of("Swift"), &config);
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
