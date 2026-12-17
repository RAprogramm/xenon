// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Human-readable sizes for models and folders on disk.

use super::dir::model_dir;
use crate::{config::Config, registry::models::ModelKey};

/// Get human-readable size of installed model.
#[must_use]
pub fn model_size_human(key: &ModelKey, config: &Config) -> String {
    dir_size_human(&model_dir(*key, config))
}

/// Get the human-readable size of a folder on disk.
///
/// # Arguments
///
/// * `dir` — the folder to measure.
///
/// # Returns
///
/// The apparent size in gibibytes, or `-` when the folder is missing or
/// cannot be measured.
#[must_use]
pub fn dir_size_human(dir: &std::path::Path) -> String {
    if !dir.exists() {
        return "-".to_string();
    }
    let output = std::process::Command::new("du")
        .args(["-sb", &dir.to_string_lossy()])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            let bytes = String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .next()
                .and_then(|value| value.parse::<u64>().ok());
            bytes.map_or_else(
                || "-".to_string(),
                |bytes| format!("{} GiB", gibibytes(bytes))
            )
        }
        _ => "-".to_string()
    }
}

/// The whole gibibytes of a number of bytes.
///
/// # Arguments
///
/// * `bytes` — the size in bytes.
///
/// # Returns
///
/// The size in whole gibibytes.
#[must_use]
pub const fn gibibytes(bytes: u64) -> u64 {
    const BYTES_IN_GIB: u64 = 1024 * 1024 * 1024;
    bytes / BYTES_IN_GIB
}
