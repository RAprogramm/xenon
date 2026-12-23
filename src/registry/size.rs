// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Human-readable sizes for models and folders on disk.

use std::fs::read_dir;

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
/// The apparent size in gibibytes, or `-` when the folder is missing.
#[must_use]
pub fn dir_size_human(dir: &std::path::Path) -> String {
    if !dir.exists() {
        return "-".to_string();
    }
    let bytes = dir_size_recursive(dir);
    format!("{} GiB", gibibytes(bytes))
}

/// Recursively calculate directory size in bytes.
///
/// # Arguments
///
/// * `path` — the folder to measure.
///
/// # Returns
///
/// The sum of the sizes of every file under the folder.
#[must_use]
pub fn dir_size_recursive(path: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_dir() {
                    total += dir_size_recursive(&entry.path());
                } else {
                    total += meta.len();
                }
            }
        }
    }
    total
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
