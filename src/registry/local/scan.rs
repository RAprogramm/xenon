// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The reading of a Hugging Face source into added-model records: the
//! account or repository walk, the file listing, and the name and task a
//! repository lends the record.

use std::thread::sleep;

use xenon_models::catalog::Task;

use crate::{
    cli::output::warn,
    error::{AppError, AppResult},
    registry::{
        local::{LocalModel, Source},
        upstream::{UpstreamFile, UpstreamModel, account_repos}
    }
};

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
pub(super) fn fetch_tree_with_retry(repo: &str) -> AppResult<Vec<crate::weights::RemoteFileInfo>> {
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
pub(super) fn tree_files_tolerant(
    json: &serde_json::Value
) -> Vec<crate::weights::RemoteFileInfo> {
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
pub(super) fn model_from_repo(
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
pub(super) fn derive_key(repo: &str, taken: &impl Fn(&str) -> bool) -> String {
    let short = repo.rsplit('/').next().unwrap_or(repo);
    let plain: String = short.chars().map(|c| c.to_ascii_lowercase()).collect();
    if !taken(&plain) {
        return plain;
    }
    format!("{}-{}", repo.split('/').next().unwrap_or(""), plain)
}

/// Whether a repository file is a sidecar rather than the checkpoint.
pub(super) fn is_sidecar(path: &str) -> bool {
    ["ngram", "drafter", "vision", "overlay", "dflash"]
        .iter()
        .any(|part| path.contains(part))
}

/// The task a repository serves, read from its name.
///
/// A checkpoint that speaks for a task names it — an ASR model, a TTS one,
/// an embedder — and the rest serve the chat. The record carries the answer
/// so the list and the MCP tools show what the model does without guessing.
pub(super) fn task_of(repo: &str) -> Task {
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
