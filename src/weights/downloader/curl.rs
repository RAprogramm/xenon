// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The `curl` fallback: the resumable walks, the probes and the single file.

use std::{path::Path, process::Stdio};

use tokio::process::Command;

use super::ladder::{DownloadResult, ProgressCallback};
use crate::{
    error::{AppError, AppResult},
    hash::verify_file_sha256,
    weights::{
        HF_REPO_ID, HF_RESOLVE_URL, VISION_FILE, hf_download_excludes, quant_files_for_checkpoint
    }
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

    let excludes = hf_download_excludes(vision, checkpoint);
    let exclude_set: std::collections::HashSet<_> = excludes.iter().collect();

    for file in all_files {
        if exclude_set.contains(&file) {
            continue;
        }

        let dest = dir.join(&file);
        let expected_size = remote_table
            .as_ref()
            .and_then(|t| t.iter().find(|f| f.path == file).map(|f| f.size));

        if let Some(expected) = expected_size
            && dest.exists()
            && let Ok(meta) = dest.metadata()
            && meta.len() == expected
        {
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

pub async fn image_exists(image: &str) -> AppResult<bool> {
    let output = Command::new("podman")
        .args(["image", "exists", image])
        .output()
        .await?;
    Ok(output.status.success())
}

/// Remove a file whose checksum does not match, so a resumed download starts
/// clean.
///
/// # Errors
///
/// Returns an error when the checksum or the removal cannot be completed.
fn discard_if_corrupt(path: &Path, expected_sha256: &str) -> AppResult<bool> {
    if !path.exists() {
        return Ok(false);
    }
    if verify_file_sha256(path)? == expected_sha256 {
        return Ok(false);
    }
    std::fs::remove_file(path)?;
    Ok(true)
}

/// Download a single small file (vision sidecar) with verification.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn download_single_file(file: &str, expected_sha256: &str, dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(dir)?;

    let dest = dir.join(file);

    if dest.exists() && !discard_if_corrupt(&dest, expected_sha256)? {
        return Ok(());
    }

    if which::which("hf").is_ok() {
        let status = Command::new("hf")
            .args([
                "download",
                HF_REPO_ID,
                file,
                "--local-dir",
                &dir.to_string_lossy()
            ])
            .env("HF_HUB_OFFLINE", "0")
            .status()
            .await?;

        if status.success() {
            let actual = verify_file_sha256(&dest)?;
            if actual == expected_sha256 {
                return Ok(());
            }
            discard_if_corrupt(&dest, expected_sha256)?;
        }
    }

    let url = format!("{HF_RESOLVE_URL}/{file}");
    let status = Command::new("curl")
        .args([
            "-fL",
            "-C",
            "-",
            "--retry",
            "3",
            "-o",
            &dest.to_string_lossy(),
            &url
        ])
        .status()
        .await?;

    if !status.success() {
        return Err(AppError::DownloadFailed {
            file:   file.to_string(),
            reason: "curl failed".to_string()
        });
    }

    let actual = verify_file_sha256(&dest)?;
    if actual != expected_sha256 {
        return Err(AppError::ChecksumMismatch {
            file: file.to_string(),
            expected: expected_sha256.to_string(),
            actual
        });
    }

    Ok(())
}

mod tests {
    #[cfg(test)]
    use super::{discard_if_corrupt, image_exists};

    #[test]
    fn test_discard_if_corrupt() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("file.hgn");
        std::fs::write(&path, b"hello world").unwrap();
        let expected = "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9";

        assert!(!discard_if_corrupt(&path, expected).unwrap());
        assert!(path.exists());
        assert!(discard_if_corrupt(&path, "wrong").unwrap());
        assert!(!path.exists());
        assert!(!discard_if_corrupt(&path, expected).unwrap());
    }

    #[tokio::test]
    async fn test_image_exists() {
        let _ = image_exists("nonexistent:image").await;
    }
}
