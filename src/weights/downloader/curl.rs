// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The `curl` fallback: the resumable walks, the probes and the single file.

use std::{path::Path, process::Stdio};

use tokio::process::Command;

use super::ladder::{DownloadResult, ProgressCallback};
use crate::{
    error::AppResult,
    weights::{HF_RESOLVE_URL, VISION_FILE, quant_files_for_checkpoint}
};

pub async fn download_with_curl(
    dir: &Path,
    vision: bool,
    checkpoint: &str,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let api = crate::weights::hf_api::HfApi::new();
    let remote_table = api.fetch_tree().ok();

    let files = quant_files_for_checkpoint(checkpoint);
    let mut all_files = files;
    if vision {
        all_files.push(VISION_FILE.to_string());
    }

    for file in all_files {
        let dest = dir.join(&file);
        let expected_size = remote_table
            .as_ref()
            .and_then(|t| t.iter().find(|f| f.path == file).map(|f| f.size));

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
            std::fs::create_dir_all(parent)?;
        }

        let mut cmd = Command::new("curl");
        cmd.args([
            "-fL",
            "-C",
            "-",
            "--retry",
            "3",
            "--retry-delay",
            "5",
            "-o",
            &dest.to_string_lossy(),
            &url
        ]);

        let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;

        let status = child.wait().await?;
        if !status.success() {
            return Ok(DownloadResult::Failed(format!("curl failed for {file}")));
        }

        if let Some(expected) = expected_size
            && let Ok(meta) = dest.metadata()
            && meta.len() != expected
        {
            return Ok(DownloadResult::Failed(format!(
                "Size mismatch for {}: got {}, expected {}",
                file,
                meta.len(),
                expected
            )));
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
            std::fs::create_dir_all(parent)?;
        }

        let status = Command::new("curl")
            .args(["-fL", "--retry", "3", "-o", &dest.to_string_lossy(), &url])
            .status()
            .await?;

        if !status.success() {
            return Ok(DownloadResult::Failed(format!(
                "curl failed for tokenizer {file}"
            )));
        }
    }

    Ok(DownloadResult::Success)
}

/// Copy every catalog file of a repository with a resumable `curl`.
///
/// A file already on disk at the catalog size is skipped. A file whose
/// size or checksum disagrees with the catalog fails the download.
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
            std::fs::create_dir_all(parent)?;
        }

        let url = format!("https://huggingface.co/{repo}/resolve/main/{}", file.path);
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
                &url
            ])
            .status()
            .await?;
        if !status.success() {
            return Ok(DownloadResult::Failed(format!(
                "curl failed for {}",
                file.path
            )));
        }

        let meta = dest.metadata()?;
        if meta.len() != file.size {
            return Ok(DownloadResult::Failed(format!(
                "Size mismatch for {}: got {}, expected {}",
                file.path,
                meta.len(),
                file.size
            )));
        }

        if let Some(expected) = &file.sha256 {
            let actual = crate::hash::verify_file_sha256(&dest)?;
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
