// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights downloading — hf CLI ladder, podman hf, curl fallback.

use crate::error::{AppError, AppResult};
use crate::hash::verify_file_sha256;
use crate::weights::{
    HF_REPO_ID, HF_RESOLVE_URL, VISION_FILE, hf_download_excludes, quant_files_for_checkpoint,
};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;

/// Download progress callback.
pub type ProgressCallback = Arc<dyn Fn(u64, u64) + Send + Sync>;

/// Download result.
#[derive(Debug, Clone)]
pub enum DownloadResult {
    Success,
    Failed(String),
    FailedUvx(String),
    NoTool,
}

/// Download weights using the best available method.
///
/// The methods are tried in order: the `hf` command on the host, the `hf`
/// command through `uvx`, the `hf` command inside the engine image, and
/// `curl` with a resumable download. The first one that works wins. The
/// `hf` command on the host and through `uvx` hand over to the next method
/// only when the tool is missing, not when the download itself failed.
///
/// # Arguments
///
/// * `dir` — the folder the weights land in.
/// * `image` — the engine image, used by the method that runs inside it.
/// * `vision` — whether the vision sidecar is needed.
/// * `checkpoint` — the checkpoint file the weights belong to.
/// * `progress` — the callback that receives the progress.
///
/// # Returns
///
/// The result of the method that ran.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn download_weights(
    dir: &Path,
    image: Option<&str>,
    vision: bool,
    checkpoint: &str,
    progress: Option<ProgressCallback>,
) -> AppResult<DownloadResult> {
    std::fs::create_dir_all(dir)?;

    let excludes = hf_download_excludes(vision, checkpoint);

    if which::which("hf").is_ok() {
        let result = download_with_hf_cli(dir, &excludes, progress.clone()).await?;
        if matches!(result, DownloadResult::Success | DownloadResult::Failed(_)) {
            return Ok(result);
        }
    }

    if which::which("uvx").is_ok() {
        let result = download_with_uvx_hf(dir, &excludes, progress.clone()).await?;
        if matches!(result, DownloadResult::Success | DownloadResult::Failed(_)) {
            return Ok(result);
        }
    }

    if let Some(img) = image
        && which::which("podman").is_ok()
        && image_exists(img).await?
    {
        let result = download_with_podman_hf(dir, img, &excludes, progress.clone()).await?;
        if matches!(result, DownloadResult::Success) {
            return Ok(result);
        }
    }

    if which::which("curl").is_ok() {
        return download_with_curl(dir, vision, checkpoint, progress).await;
    }

    Err(AppError::Generic {
        message: "No download tool found. Install hf, uvx, podman, or curl.".to_string(),
    })
}

async fn download_with_hf_cli(
    dir: &Path,
    excludes: &[String],
    progress: Option<ProgressCallback>,
) -> AppResult<DownloadResult> {
    let mut cmd = Command::new("hf");
    cmd.args([
        "download",
        HF_REPO_ID,
        "--local-dir",
        &dir.to_string_lossy(),
    ]);
    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }
    cmd.env("HF_HUB_OFFLINE", "0");

    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;

    if let Some(cb) = progress
        && let Some(stdout) = child.stdout.take()
    {
        let reader = BufReader::new(stdout);
        let mut lines = reader.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some((current, total)) = parse_hf_progress(&line) {
                cb(current, total);
            }
        }
    }

    let status = child.wait().await?;
    if status.success() {
        Ok(DownloadResult::Success)
    } else {
        let stderr = if let Some(mut stderr) = child.stderr.take() {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf).await;
            String::from_utf8_lossy(&buf).to_string()
        } else {
            String::new()
        };
        Ok(DownloadResult::Failed(stderr))
    }
}

async fn download_with_uvx_hf(
    dir: &Path,
    excludes: &[String],
    progress: Option<ProgressCallback>,
) -> AppResult<DownloadResult> {
    let mut cmd = Command::new("uvx");
    cmd.args([
        "hf",
        "download",
        HF_REPO_ID,
        "--local-dir",
        &dir.to_string_lossy(),
    ]);
    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }
    cmd.env("HF_HUB_OFFLINE", "0");

    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;

    if let Some(cb) = progress
        && let Some(stdout) = child.stdout.take()
    {
        let reader = BufReader::new(stdout);
        let mut lines = reader.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some((current, total)) = parse_hf_progress(&line) {
                cb(current, total);
            }
        }
    }

    let status = child.wait().await?;
    if status.success() {
        Ok(DownloadResult::Success)
    } else {
        let stderr = if let Some(mut stderr) = child.stderr.take() {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf).await;
            String::from_utf8_lossy(&buf).to_string()
        } else {
            String::new()
        };
        Ok(DownloadResult::FailedUvx(stderr))
    }
}

async fn download_with_podman_hf(
    dir: &Path,
    image: &str,
    excludes: &[String],
    progress: Option<ProgressCallback>,
) -> AppResult<DownloadResult> {
    let mut cmd = Command::new("podman");
    cmd.args(["run", "--rm", "--entrypoint", "/usr/local/bin/hf"]);
    cmd.args(["-e", "HF_HUB_OFFLINE=0"]);

    if atty::is(atty::Stream::Stdout) {
        cmd.arg("-t");
    }

    if let Ok(token) = std::env::var("HF_TOKEN") {
        cmd.args(["-e", &format!("HF_TOKEN={token}")]);
    }

    cmd.args(["-v", &format!("{}:{}", dir.to_string_lossy(), "/models")]);
    cmd.arg(image);
    cmd.args(["download", HF_REPO_ID, "--local-dir", "/models"]);

    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }

    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;

    if let Some(cb) = progress
        && let Some(stdout) = child.stdout.take()
    {
        let reader = BufReader::new(stdout);
        let mut lines = reader.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some((current, total)) = parse_hf_progress(&line) {
                cb(current, total);
            }
        }
    }

    let status = child.wait().await?;
    if status.success() {
        Ok(DownloadResult::Success)
    } else {
        let stderr = if let Some(mut stderr) = child.stderr.take() {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf).await;
            String::from_utf8_lossy(&buf).to_string()
        } else {
            String::new()
        };
        Ok(DownloadResult::Failed(stderr))
    }
}

async fn download_with_curl(
    dir: &Path,
    vision: bool,
    checkpoint: &str,
    progress: Option<ProgressCallback>,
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
            continue; // Already complete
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
            &url,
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

fn parse_hf_progress(line: &str) -> Option<(u64, u64)> {
    if line.contains('%') && line.contains('/') {
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() >= 3 {
            let progress_part = parts[1].trim();
            if let Some((current_str, total_str)) = progress_part.split_once('/') {
                let current = parse_size(current_str.trim());
                let total = parse_size(total_str.split_whitespace().next().unwrap_or(""));
                if current > 0 && total > 0 {
                    return Some((current, total));
                }
            }
        }
    }
    None
}

/// The number and the unit of a size the downloader reports.
fn size_number_and_unit(text: &str) -> (&str, u64) {
    for (suffix, unit) in [
        ("GiB", 1024_u64.pow(3)),
        ("MiB", 1024_u64.pow(2)),
        ("KiB", 1024),
        ("GB", 1024_u64.pow(3)),
        ("MB", 1024_u64.pow(2)),
        ("KB", 1024),
        ("G", 1024_u64.pow(3)),
        ("M", 1024_u64.pow(2)),
        ("K", 1024),
    ] {
        if let Some(number) = text.strip_suffix(suffix) {
            return (number, unit);
        }
    }

    (text, 1)
}

/// The size in bytes of a size the downloader reports.
fn parse_size(text: &str) -> u64 {
    let text = text.trim();
    let (number, unit) = size_number_and_unit(text);

    let (whole, fraction) = match number.trim().split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (number.trim(), ""),
    };

    let whole = whole.parse::<u64>().unwrap_or(0);
    let fraction_value = fraction.parse::<u64>().unwrap_or(0);
    let digits = u32::try_from(fraction.len()).unwrap_or(0);
    let scale = 10_u64.pow(digits);

    whole
        .saturating_mul(unit)
        .saturating_add(fraction_value.saturating_mul(unit) / scale)
}

async fn image_exists(image: &str) -> AppResult<bool> {
    let output = Command::new("podman")
        .args(["image", "exists", image])
        .output()
        .await?;
    Ok(output.status.success())
}

/// Download a single small file (vision sidecar) with verification.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn download_single_file(file: &str, expected_sha256: &str, dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(dir)?;

    let dest = dir.join(file);

    if dest.exists() {
        let actual = verify_file_sha256(&dest)?;
        if actual == expected_sha256 {
            return Ok(());
        }
    }

    if which::which("hf").is_ok() {
        let status = Command::new("hf")
            .args([
                "download",
                HF_REPO_ID,
                file,
                "--local-dir",
                &dir.to_string_lossy(),
            ])
            .env("HF_HUB_OFFLINE", "0")
            .status()
            .await?;

        if status.success() {
            let actual = verify_file_sha256(&dest)?;
            if actual == expected_sha256 {
                return Ok(());
            }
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
            &url,
        ])
        .status()
        .await?;

    if !status.success() {
        return Err(AppError::DownloadFailed {
            file: file.to_string(),
            reason: "curl failed".to_string(),
        });
    }

    let actual = verify_file_sha256(&dest)?;
    if actual != expected_sha256 {
        return Err(AppError::ChecksumMismatch {
            file: file.to_string(),
            expected: expected_sha256.to_string(),
            actual,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_size() {
        assert_eq!(parse_size("10G"), 10 * 1024_u64.pow(3));
        assert_eq!(parse_size("10GB"), 10 * 1024_u64.pow(3));
        assert_eq!(parse_size("10GiB"), 10 * 1024_u64.pow(3));
        assert_eq!(parse_size("500M"), 500 * 1024_u64.pow(2));
        assert_eq!(parse_size("1024K"), 1024 * 1024);
        assert_eq!(parse_size("1000"), 1000);
    }

    #[tokio::test]
    async fn test_image_exists() {
        let _ = image_exists("nonexistent:image").await;
    }
}
