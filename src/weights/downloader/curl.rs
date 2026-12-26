// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `curl` fallback: the resumable walks of the weights and the catalog.

use std::{
    fs::{create_dir_all, remove_file},
    path::Path
};

use tokio::process::Command;

use super::ladder::{DownloadResult, ProgressCallback};
use crate::{
    error::{AppError, AppResult},
    hash::verify_file_sha256,
    weights::{HF_RESOLVE_URL, VISION_FILE, quant_files_for_checkpoint, resolve_url}
};

/// # Notes
///
/// - The catalog read is synchronous `ureq`; it runs off the async runtime, and
///   a failed read ends the download instead of quietly skipping the size and
///   checksum verification.
pub async fn download_with_curl(
    dir: &Path,
    vision: bool,
    checkpoint: &str,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let api = crate::weights::hf_api::HfApi::new();
    let remote_table = Some(
        tokio::task::spawn_blocking(move || api.fetch_tree())
            .await
            .map_err(|_| AppError::Generic {
                message: "the catalog read was interrupted".to_string()
            })??
    );
    let files = quant_files_for_checkpoint(checkpoint);
    let mut all_files = files;
    if vision {
        all_files.push(VISION_FILE.to_string());
    }
    for file in all_files {
        let dest = dir.join(&file);
        let entry = remote_table
            .as_ref()
            .and_then(|t| t.iter().find(|f| f.path == file));
        let expected_size = entry.map(|f| f.size);
        if let Some(expected) = expected_size
            && dest.exists()
            && let Ok(meta) = dest.metadata()
            && meta.len() == expected
        {
            if let Some(cb) = &progress {
                cb(expected, expected);
            }
            continue;
        }
        let url = format!("{HF_RESOLVE_URL}/{file}");
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        if !curl_download(&dest, &url).await? {
            return Ok(DownloadResult::Failed(format!("curl failed for {file}")));
        }
        if let Some(expected) = expected_size
            && let Ok(meta) = dest.metadata()
            && meta.len() != expected
        {
            return Ok(DownloadResult::Failed(format!(
                "Size mismatch for {file}: got {got}, expected {expected}",
                got = meta.len()
            )));
        }
        if let Some(expected_sha) = entry.map(|f| f.sha256.as_str()) {
            let actual = tokio::task::spawn_blocking(move || verify_file_sha256(&dest))
                .await
                .map_err(|_| AppError::Generic {
                    message: "the checksum read was interrupted".to_string()
                })??;
            if actual != expected_sha {
                return Ok(DownloadResult::Failed(format!(
                    "Checksum mismatch for {file}"
                )));
            }
        }
        if let Some(cb) = &progress
            && let Some(expected) = expected_size
        {
            cb(expected, expected);
        }
    }
    for file in crate::weights::TOKENIZER_FILES {
        let dest = dir.join(file);
        if dest.exists() && dest.metadata().is_ok_and(|m| m.len() > 0) {
            continue;
        }
        let url = format!("{HF_RESOLVE_URL}/{file}");
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        if !curl_download(&dest, &url).await? {
            let _ = remove_file(&dest);
            return Ok(DownloadResult::Failed(format!(
                "curl failed for tokenizer {file}"
            )));
        }
    }
    Ok(DownloadResult::Success)
}

/// Copy every catalog file of a repository with a resumable `curl`.
///
/// A file already on disk at the catalog size is skipped without further
/// checks. A file downloaded now fails the download when its size or
/// checksum disagrees with the catalog.
pub async fn download_repo_with_curl(
    dir: &Path,
    repo: &str,
    files: &[crate::registry::upstream::UpstreamFile],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    for file in files {
        let dest = dir.join(&file.path);
        if dest.metadata().is_ok_and(|meta| meta.len() == file.size) {
            continue;
        }
        if let Some(parent) = dest.parent() {
            create_dir_all(parent)?;
        }
        let url = resolve_url(repo, "main", &file.path);
        if !curl_download(&dest, &url).await? {
            return Ok(DownloadResult::Failed(format!(
                "curl failed for {}",
                file.path
            )));
        }
        let meta = dest.metadata()?;
        if meta.len() != file.size {
            return Ok(DownloadResult::Failed(format!(
                "Size mismatch for {path}: got {got}, expected {size}",
                path = file.path,
                got = meta.len(),
                size = file.size
            )));
        }
        if let Some(expected) = &file.sha256 {
            let actual = tokio::task::spawn_blocking(move || verify_file_sha256(&dest))
                .await
                .map_err(|_| AppError::Generic {
                    message: "the checksum read was interrupted".to_string()
                })??;
            if actual != *expected {
                return Ok(DownloadResult::Failed(format!(
                    "Checksum mismatch for {}",
                    file.path
                )));
            }
        }
        if let Some(cb) = &progress {
            cb(file.size, file.size);
        }
    }
    Ok(DownloadResult::Success)
}

/// Run one resumable `curl` download.
///
/// # Arguments
///
/// * `dest` — the file the download lands in.
/// * `url` — the address the file is fetched from.
///
/// # Returns
///
/// `Ok(true)` when curl exited successfully.
///
/// # Errors
///
/// Returns an error when curl cannot be started.
async fn curl_download(dest: &Path, url: &str) -> AppResult<bool> {
    let status = Command::new("curl")
        .args([
            "-fL",
            "-C",
            "-",
            "--retry",
            "3",
            "--retry-delay",
            "5",
            "-o",
            &dest.to_string_lossy(),
            url
        ])
        .status()
        .await?;
    Ok(status.success())
}
