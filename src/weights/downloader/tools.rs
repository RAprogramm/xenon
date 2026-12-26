// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The download tools: the hf ladder children and the progress parsers.

use std::{
    env::var,
    io::{IsTerminal, stdout},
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

use super::ladder::{DownloadResult, ProgressCallback};
use crate::{
    error::{AppError, AppResult},
    podman::podman_command,
    size::parse_human_size
};

/// Seconds a download tool may stay silent before xenon calls it stuck.
///
/// A live tool prints progress every fraction of a second, so two minutes
/// of complete silence means the connection died while the process slept.
const STALL_LIMIT_SECS: u64 = 120;

/// How often the stall watchdog looks at the silence clock.
const STALL_POLL: Duration = Duration::from_secs(10);

/// The tail of the error stream kept for the failure message.
///
/// A chatty tool prints progress for gigabytes; only the last lines
/// explain a failure, so everything before them is dropped on the floor.
const STDERR_TAIL_BYTES: usize = 8 * 1024;

/// The last `STDERR_TAIL_BYTES` of a text stream: a rolling tail buffer.
fn push_tail(buffer: &mut String, text: &str) {
    buffer.push_str(text);
    let bytes = buffer.len();
    if bytes > STDERR_TAIL_BYTES {
        let cut = buffer.floor_char_boundary(bytes - STDERR_TAIL_BYTES);
        buffer.drain(..cut);
    }
}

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
                    push_tail(&mut collected, &text);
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

pub async fn download_with_hf_cli(
    repo: &str,
    dir: &Path,
    excludes: &[String],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    run_hf_download("hf", &[], repo, dir, excludes, progress).await
}

pub async fn download_with_uvx_hf(
    repo: &str,
    dir: &Path,
    excludes: &[String],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    run_hf_download("uvx", &["hf"], repo, dir, excludes, progress).await
}

/// Run one `hf download` through its tool: `hf` itself, or `hf` behind
/// another tool that takes the `hf` command as a prefix argument.
///
/// # Errors
///
/// Returns an error when the tool cannot be started.
async fn run_hf_download(
    tool: &'static str,
    prefix: &[&str],
    repo: &str,
    dir: &Path,
    excludes: &[String],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let mut cmd = Command::new(tool);
    cmd.args(prefix);
    cmd.args(["download", repo, "--local-dir"]);
    cmd.arg(&*dir.to_string_lossy());
    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }
    cmd.env("HF_HUB_OFFLINE", "0");
    cmd.env("HF_HUB_DOWNLOAD_TIMEOUT", "30");
    run_hf_child(cmd, progress, tool).await
}

pub async fn download_with_podman_hf(
    repo: &str,
    dir: &Path,
    image: &str,
    excludes: &[String],
    progress: Option<ProgressCallback>
) -> AppResult<DownloadResult> {
    let mut cmd = podman_command();
    cmd.args(["run", "--rm", "--entrypoint", "/usr/local/bin/hf"]);
    cmd.args(["-e", "HF_HUB_OFFLINE=0", "-e", "HF_HUB_DOWNLOAD_TIMEOUT=30"]);
    if stdout().is_terminal() {
        cmd.arg("-t");
    }
    if let Ok(token) = var("HF_TOKEN") {
        cmd.args(["-e", "HF_TOKEN"]);
        cmd.env("HF_TOKEN", token);
    }
    cmd.args(["-v", &format!("{}:{}", dir.to_string_lossy(), "/models")]);
    cmd.arg(image);
    cmd.args(["download", repo, "--local-dir", "/models"]);
    for excl in excludes {
        cmd.args(["--exclude", excl]);
    }
    run_hf_child(cmd, progress, "podman").await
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
    parse_human_size(text).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{parse_hf_progress, parse_size};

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

    #[test]
    fn test_push_tail_keeps_only_the_recent_end() {
        let mut buffer = String::new();
        for _ in 0..1_000 {
            super::push_tail(&mut buffer, "0123456789");
        }
        assert_eq!(buffer.len(), super::STDERR_TAIL_BYTES);
        assert_eq!(buffer.chars().last(), Some('9'));
    }

    #[test]
    fn test_push_tail_keeps_a_short_stream_whole() {
        let mut buffer = String::new();
        super::push_tail(&mut buffer, "short error");
        assert_eq!(buffer, "short error");
    }

    #[test]
    fn test_push_tail_never_splits_a_multibyte_character() {
        let mut buffer = String::new();
        for _ in 0..1_000 {
            super::push_tail(&mut buffer, "юникодюникод");
        }
        assert!(buffer.is_char_boundary(buffer.len()));
        assert!(buffer.len() <= super::STDERR_TAIL_BYTES);
    }
}
