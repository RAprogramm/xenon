// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Weights downloading — hf CLI ladder, podman hf, curl fallback.

use std::{
    path::Path,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering}
    },
    time::{Duration, Instant}
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command
};

use crate::{
    error::{AppError, AppResult},
    hash::verify_file_sha256,
    weights::{
        HF_REPO_ID, HF_RESOLVE_URL, VISION_FILE, hf_download_excludes, quant_files_for_checkpoint
    }
};

/// Download progress callback.
pub type ProgressCallback = Arc<dyn Fn(u64, u64) + Send + Sync>;

/// Download result.
#[derive(Debug, Clone)]
pub enum DownloadResult {
    Success,
    /// A method ran and failed; the message names the tool.
    Failed(String),
    /// No download method is installed.
    NoTool
}

/// The `curl` fallback the ladder ends with.
///
/// The callers differ only in what the fallback walks: the main model names
/// a checkpoint and the vision flag, a catalog model carries the file list
/// and the repository itself.
enum CurlPlan<'a> {
    /// The main model: quant files, the vision sidecar, the tokenizer.
    Main {
        vision:     bool,
        checkpoint: &'a str
    },
    /// A catalog model: the files the repository publishes.
    Catalog {
        repo:  &'a str,
        files: &'a [crate::registry::upstream::UpstreamFile]
    }
}

/// Try the download methods in order until one succeeds.
///
/// The methods are tried in order: the `hf` command on the host, the `hf`
/// command through `uvx`, the `hf` command inside the engine image, and
/// `curl` with a resumable walk of the plan. The first one that works wins.
/// A method that fails or goes silent hands the work to the next one, so a
/// dead connection cannot strand the download. When no method succeeds the
/// answer carries the failure of the last one that ran.
async fn download_with_ladder(
    dir: &Path,
    excludes: &[String],
    image: Option<&str>,
    plan: CurlPlan<'_>,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    std::fs::create_dir_all(dir)?;
    let mut failure = DownloadResult::NoTool;

    let repo = match &plan {
        CurlPlan::Main {
            ..
        } => HF_REPO_ID,
        CurlPlan::Catalog {
            repo, ..
        } => repo
    };

    if which::which("hf").is_ok() {
        failure = download_with_hf_cli(repo, dir, excludes, progress.clone()).await?;
        if matches!(failure, DownloadResult::Success) {
            return Ok(failure);
        }
    }

    if which::which("uvx").is_ok() {
        failure = download_with_uvx_hf(repo, dir, excludes, progress.clone()).await?;
        if matches!(failure, DownloadResult::Success) {
            return Ok(failure);
        }
    }

    if let Some(img) = image
        && which::which("podman").is_ok()
        && image_exists(img).await?
    {
        failure = download_with_podman_hf(repo, dir, img, excludes, progress.clone()).await?;
        if matches!(failure, DownloadResult::Success) {
            return Ok(failure);
        }
    }

    if which::which("curl").is_ok() {
        return match plan {
            CurlPlan::Main {
                vision,
                checkpoint
            } => download_with_curl(dir, vision, checkpoint, progress).await,
            CurlPlan::Catalog {
                repo,
                files
            } => download_repo_with_curl(dir, repo, files, progress).await
        };
    }

    if matches!(failure, DownloadResult::NoTool) {
        return Err(AppError::Generic {
            message: "No download tool found. Install hf, uvx, podman, or curl.".to_string()
        });
    }
    Ok(failure)
}

/// Download weights using the best available method.
///
/// The methods are tried in order by [`download_with_ladder`]; the main
/// model excludes the files its checkpoint does not read.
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
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let excludes = hf_download_excludes(vision, checkpoint);
    download_with_ladder(
        dir,
        &excludes,
        image,
        CurlPlan::Main {
            vision,
            checkpoint
        },
        progress
    )
    .await
}

/// Download every file a catalog model publishes into its own repository.
///
/// The methods are tried in the same order as [`download_weights`]. The
/// `hf` methods copy the whole repository; the `curl` fallback walks the
/// catalog file list, resuming what is already on disk and checking the
/// size and the checksum the catalog publishes.
///
/// # Arguments
///
/// * `dir` — the folder the files land in.
/// * `repo` — the weights repository on Hugging Face.
/// * `files` — the files the repository carries, as the catalog lists them.
/// * `image` — the engine image, used by the method that runs inside it.
/// * `progress` — the callback that receives the progress.
///
/// # Errors
///
/// Returns an error when no download tool is available or the folder
/// cannot be created.
pub async fn download_repo(
    dir: &Path,
    repo: &str,
    files: &[crate::registry::upstream::UpstreamFile],
    image: Option<&str>,
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    download_with_ladder(
        dir,
        &[],
        image,
        CurlPlan::Catalog {
            repo,
            files
        },
        progress
    )
    .await
}

/// Seconds a download tool may stay silent before hfs calls it stuck.
///
/// A live tool prints progress every fraction of a second, so two minutes
/// of complete silence means the connection died while the process slept.
const STALL_LIMIT_SECS: u64 = 120;

/// How often the stall watchdog looks at the silence clock.
const STALL_POLL: Duration = Duration::from_secs(10);

/// Run one download tool, reporting its progress and watching for a stall.
///
/// The tool dies when it exits on its own or when it stays silent for
/// [`STALL_LIMIT_SECS`] — a dead connection can leave it sleeping forever.
/// A killed tool answers like a failed one, so the ladder hands the work to
/// the next method.
async fn run_hf_child(
    mut cmd: Command,
    progress: Option<ProgressCallback>,
    tool: &'static str
) -> AppResult<DownloadResult> {
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;

    let anchor = Instant::now();
    let beat = Arc::new(AtomicU64::new(0));

    let mut stderr = child.stderr.take().ok_or_else(|| AppError::Generic {
        message: "the download process has no error stream".to_string()
    })?;
    let stderr_progress = progress.clone();
    let stderr_beat = Arc::clone(&beat);
    let stderr_task = tokio::spawn(async move {
        let mut collected = String::new();
        let mut buffer = [0_u8; 8192];
        loop {
            match stderr.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    stderr_beat.store(anchor.elapsed().as_secs(), Ordering::Relaxed);
                    let text = String::from_utf8_lossy(&buffer[..count]);
                    report_progress(&text, stderr_progress.as_ref());
                    collected.push_str(&text);
                }
            }
        }
        collected
    });

    let stdout = child.stdout.take().ok_or_else(|| AppError::Generic {
        message: "the download process has no output stream".to_string()
    })?;
    let stdout_beat = Arc::clone(&beat);
    tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            stdout_beat.store(anchor.elapsed().as_secs(), Ordering::Relaxed);
            report_progress(&line, progress.as_ref());
        }
    });

    let mut stalled = false;
    let status = loop {
        tokio::select! {
            status = child.wait() => break status?,
            () = tokio::time::sleep(STALL_POLL) => {
                if anchor.elapsed().as_secs() - beat.load(Ordering::Relaxed)
                    >= STALL_LIMIT_SECS
                {
                    stalled = true;
                    child.start_kill()?;
                    break child.wait().await?;
                }
            }
        }
    };
    let stderr = stderr_task.await.unwrap_or_default();

    if status.success() {
        Ok(DownloadResult::Success)
    } else if stalled {
        Ok(DownloadResult::Failed(format!(
            "{tool} went silent for {STALL_LIMIT_SECS} seconds and was stopped"
        )))
    } else {
        Ok(DownloadResult::Failed(format!("{tool}: {stderr}")))
    }
}

async fn download_with_hf_cli(
    repo: &str,
    dir: &Path,
    excludes: &[String],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let mut cmd = Command::new("hf");
    cmd.args(["download", repo, "--local-dir", &dir.to_string_lossy()]);
    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }
    cmd.env("HF_HUB_OFFLINE", "0");
    cmd.env("HF_HUB_DOWNLOAD_TIMEOUT", "30");

    run_hf_child(cmd, progress, "hf").await
}

async fn download_with_uvx_hf(
    repo: &str,
    dir: &Path,
    excludes: &[String],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let mut cmd = Command::new("uvx");
    cmd.args([
        "hf",
        "download",
        repo,
        "--local-dir",
        &dir.to_string_lossy()
    ]);
    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }
    cmd.env("HF_HUB_OFFLINE", "0");
    cmd.env("HF_HUB_DOWNLOAD_TIMEOUT", "30");

    run_hf_child(cmd, progress, "uvx").await
}

async fn download_with_podman_hf(
    repo: &str,
    dir: &Path,
    image: &str,
    excludes: &[String],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let mut cmd = Command::new("podman");
    cmd.args(["run", "--rm", "--entrypoint", "/usr/local/bin/hf"]);
    cmd.args(["-e", "HF_HUB_OFFLINE=0", "-e", "HF_HUB_DOWNLOAD_TIMEOUT=30"]);

    if atty::is(atty::Stream::Stdout) {
        cmd.arg("-t");
    }

    if let Ok(token) = std::env::var("HF_TOKEN") {
        cmd.args(["-e", &format!("HF_TOKEN={token}")]);
    }

    cmd.args(["-v", &format!("{}:{}", dir.to_string_lossy(), "/models")]);
    cmd.arg(image);
    cmd.args(["download", repo, "--local-dir", "/models"]);

    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }

    run_hf_child(cmd, progress, "podman").await
}

async fn download_with_curl(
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
async fn download_repo_with_curl(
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

/// Report every progress update present in a stream fragment.
fn report_progress(text: &str, progress: Option<&ProgressCallback>) {
    if let Some(callback) = progress {
        for piece in text.split(['\r', '\n']) {
            if let Some((current, total)) = parse_hf_progress(piece) {
                callback(current, total);
            }
        }
    }
}

fn parse_hf_progress(line: &str) -> Option<(u64, u64)> {
    if line.contains('%') && line.contains('/') {
        let progress_part = line.split('|').find(|part| part.contains('/'))?.trim();
        let (current_str, total_str) = progress_part.split_once('/')?;
        let current = parse_size(current_str.trim());
        let total = parse_size(total_str.split_whitespace().next().unwrap_or(""));
        if current > 0 && total > 0 {
            return Some((current, total));
        }
    }
    None
}

/// The size in bytes of a size the downloader reports.
fn parse_size(text: &str) -> u64 {
    crate::size::parse_human_size(text).unwrap_or(0)
}

async fn image_exists(image: &str) -> AppResult<bool> {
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn test_parse_size() {
        assert_eq!(parse_size("10G"), 10 * 1024_u64.pow(3));
        assert_eq!(parse_size("10GB"), 10 * 1_000_000_000);
        assert_eq!(parse_size("10GiB"), 10 * 1024_u64.pow(3));
        assert_eq!(parse_size("500M"), 500 * 1024_u64.pow(2));
        assert_eq!(parse_size("1024K"), 1024 * 1024);
        assert_eq!(parse_size("1000"), 1000);
    }

    #[test]
    fn test_parse_hf_progress_from_tqdm_line() {
        let line = "Downloading data:  34%|███▍      | 35.0M/103M [00:12<00:25, 2.83MB/s]";

        assert_eq!(
            parse_hf_progress(line),
            Some((35 * 1024_u64.pow(2), 103 * 1024_u64.pow(2)))
        );
    }

    #[test]
    fn test_parse_hf_progress_ignores_non_progress_lines() {
        assert_eq!(
            parse_hf_progress("Downloading data:  34%|███▍      | no sizes"),
            None
        );
        assert_eq!(parse_hf_progress("a plain log line"), None);
    }

    #[tokio::test]
    async fn test_image_exists() {
        let _ = image_exists("nonexistent:image").await;
    }
}
