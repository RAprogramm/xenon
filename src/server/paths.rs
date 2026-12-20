// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The folders the server logs and widget files live in.

use std::fs::create_dir_all;

use crate::error::AppResult;

/// The state directory of the user, with the standard fallbacks.
fn state_root() -> std::path::PathBuf {
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| std::path::PathBuf::from(".local/state"))
}

/// The folder every start log lands in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/logs` suffix.
#[must_use]
pub fn log_dir() -> std::path::PathBuf {
    state_root().join("xenon/logs")
}

/// The file the status samples are journaled into.
#[must_use]
pub fn metrics_file() -> std::path::PathBuf {
    state_root().join("xenon/metrics.jsonl")
}

/// The folder the widget files land in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/widget` suffix.
#[must_use]
pub fn widget_dir() -> std::path::PathBuf {
    state_root().join("xenon/widget")
}

/// A fresh timestamped log file name under the log directory.
///
/// # Arguments
///
/// * `prefix` — the leading part of the file name.
///
/// # Errors
///
/// Returns an error when the log directory cannot be created.
pub fn new_log_file(prefix: &str) -> AppResult<std::path::PathBuf> {
    let dir = log_dir();
    create_dir_all(&dir)?;
    Ok(dir.join(format!(
        "{prefix}-{}.log",
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S")
    )))
}

#[cfg(test)]
mod tests {
    use super::new_log_file;

    #[test]
    fn test_new_log_file() {
        let path = new_log_file("test").unwrap();
        assert!(path.to_string_lossy().contains("test-"));
        assert!(path.to_string_lossy().ends_with(".log"));
    }
}
