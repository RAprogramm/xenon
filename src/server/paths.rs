// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The folders the server logs and widget files live in.

use crate::error::AppResult;

/// The folder every start log lands in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/logs` suffix.
#[must_use]
pub fn log_dir() -> std::path::PathBuf {
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| std::path::PathBuf::from(".local/state"))
        .join("xenon/logs")
}

/// The folder the widget files land in.
///
/// # Returns
///
/// The state directory of the user with the `xenon/widget` suffix.
#[must_use]
pub fn widget_dir() -> std::path::PathBuf {
    dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/state")))
        .unwrap_or_else(|| std::path::PathBuf::from(".local/state"))
        .join("xenon/widget")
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
    std::fs::create_dir_all(&dir)?;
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
