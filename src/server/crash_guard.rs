// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The crash-loop guard: a model that keeps failing to come up stays down.
//!
//! Every start that ends with the runner stopped records a failure. When the
//! same model recorded [`MAX_FAILURES`] failures inside [`WINDOW_SECS`], the
//! next start refuses with the diagnosis instead of burning another cold
//! load on a broken configuration. A successful start clears the count, and
//! the env `XENON_SKIP_CRASH_GUARD=1` bypasses the guard for a debugging
//! session.

use std::{
    env::var,
    fs::{create_dir_all, read_to_string, remove_file, write},
    path::{Path, PathBuf}
};

use crate::{
    error::{AppError, AppResult},
    registry::models::ModelKey,
    server::paths::log_dir
};

/// The failures within the window that trip the guard.
const MAX_FAILURES: usize = 3;

/// The window the failures count inside, in seconds.
const WINDOW_SECS: u64 = 600;

/// The file the failed starts are recorded in.
fn guard_file() -> PathBuf {
    log_dir().join("crash-guard.log")
}

/// Whether the env bypasses the guard for this run.
#[must_use]
fn bypassed(value: Option<&str>) -> bool {
    value == Some("1")
}

/// The seconds since the Unix epoch.
#[must_use]
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |moment| moment.as_secs())
}

/// Refuse the start while the model fails too often.
///
/// # Errors
///
/// Returns an error when the model recorded [`MAX_FAILURES`] failed starts
/// inside [`WINDOW_SECS`]; the error names the count, the window, and the
/// logs to read.
pub fn guard(model: ModelKey) -> AppResult<()> {
    if bypassed(var("XENON_SKIP_CRASH_GUARD").ok().as_deref()) {
        return Ok(());
    }
    let path = guard_file();
    let now = now_secs();
    let failures = recent_failures_at(&path, model.as_str(), now, WINDOW_SECS);
    if failures < MAX_FAILURES {
        return Ok(());
    }
    let waited = remaining_secs_at(&path, model.as_str(), now, WINDOW_SECS);
    Err(AppError::Generic {
        message: format!(
            "{model} failed {failures} starts in the last {} minutes; the guard holds for \
             {waited}s more. Read the newest log in {} and fix the cause, or run with \
             XENON_SKIP_CRASH_GUARD=1 once to bypass.",
            WINDOW_SECS / 60,
            crate::server::paths::log_dir().display()
        )
    })
}

/// Record one failed start of the model.
pub fn record_failure(model: ModelKey) {
    let path = guard_file();
    let now = now_secs();
    let _ = record_failure_at(&path, model.as_str(), now);
}

/// Drop the model's failures after a start that answered.
pub fn clear(model: ModelKey) {
    let path = guard_file();
    let now = now_secs();
    let _ = clear_at(&path, model.as_str(), now, WINDOW_SECS);
}

/// Append one failure and prune the records older than the window.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn record_failure_at(path: &Path, model: &str, now: u64) -> AppResult<()> {
    let mut lines = live_lines(path, now, WINDOW_SECS);
    lines.push(format!("{now} {model}"));
    create_dir_all(path.parent().unwrap_or_else(|| Path::new(".")))?;
    write(path, format!("{}\n", lines.join("\n")))?;
    Ok(())
}

/// The failed starts of the model inside the window.
#[must_use]
pub fn recent_failures_at(path: &Path, model: &str, now: u64, window: u64) -> usize {
    live_lines(path, now, window)
        .iter()
        .filter(|line| line.ends_with(&format!(" {model}")))
        .count()
}

/// Drop the model's records, pruning the rest by age.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn clear_at(path: &Path, model: &str, now: u64, window: u64) -> AppResult<()> {
    let lines = live_lines(path, now, window)
        .into_iter()
        .filter(|line| !line.ends_with(&format!(" {model}")))
        .collect::<Vec<_>>();
    if lines.is_empty() {
        let _ = remove_file(path);
        return Ok(());
    }
    write(path, format!("{}\n", lines.join("\n")))?;
    Ok(())
}

/// The seconds until the oldest failure in the window leaves it.
fn remaining_secs_at(path: &Path, model: &str, now: u64, window: u64) -> u64 {
    let stamps: Vec<u64> = live_lines(path, now, window)
        .iter()
        .filter(|line| line.ends_with(&format!(" {model}")))
        .filter_map(|line| {
            line.split_once(' ')
                .and_then(|(stamp, _)| stamp.parse().ok())
        })
        .collect();
    stamps.first().map_or(window, |oldest| {
        window.saturating_sub(now.saturating_sub(*oldest))
    })
}

/// The records inside the window, oldest first.
fn live_lines(path: &Path, now: u64, window: u64) -> Vec<String> {
    let Ok(content) = read_to_string(path) else {
        return Vec::new();
    };
    content
        .lines()
        .filter_map(|line| {
            let (stamp, model) = line.split_once(' ')?;
            let stamp = stamp.parse::<u64>().ok()?;
            (now.saturating_sub(stamp) <= window).then_some((stamp, model, line))
        })
        .map(|(_, _, line)| line.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        env::temp_dir,
        fs::{create_dir_all, remove_dir_all}
    };

    use super::*;

    fn guard_path(tag: &str) -> PathBuf {
        let dir = temp_dir().join(format!("xenon-guard-{tag}-{}", std::process::id()));
        let _ = remove_dir_all(&dir);
        create_dir_all(&dir).expect("guard dir");
        dir.join("crash-guard.log")
    }

    #[test]
    fn failures_count_within_the_window_only() {
        let path = guard_path("count");
        record_failure_at(&path, "qwen4-35b", 1_000).expect("record");
        record_failure_at(&path, "qwen4-35b", 1_100).expect("record");
        record_failure_at(&path, "qwen4-35b", 1_200).expect("record");
        assert_eq!(recent_failures_at(&path, "qwen4-35b", 1_250, 600), 3);
        assert_eq!(recent_failures_at(&path, "qwen4-35b", 1_750, 600), 1);
        assert_eq!(recent_failures_at(&path, "qwen3.8", 1_750, 600), 0);
        let _ = remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn a_success_clears_the_model() {
        let path = guard_path("clear");
        record_failure_at(&path, "qwen4-35b", 1_000).expect("record");
        record_failure_at(&path, "qwen3.8", 1_000).expect("record");
        clear_at(&path, "qwen4-35b", 1_050, 600).expect("clear");
        assert_eq!(recent_failures_at(&path, "qwen4-35b", 1_050, 600), 0);
        assert_eq!(recent_failures_at(&path, "qwen3.8", 1_050, 600), 1);
        let _ = remove_dir_all(path.parent().expect("parent"));
    }

    /// # Notes
    ///
    /// - the old record left the 600 s window by the second write
    #[test]
    fn the_records_prune_themselves() {
        let path = guard_path("prune");
        record_failure_at(&path, "qwen4-35b", 1).expect("record");
        record_failure_at(&path, "qwen4-35b", 5_000).expect("record");
        assert_eq!(recent_failures_at(&path, "qwen4-35b", 5_000, 600), 1);
        let _ = remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn the_bypass_reads_the_exact_value() {
        assert!(bypassed(Some("1")));
        assert!(!bypassed(Some("yes")));
        assert!(!bypassed(None));
    }
}
