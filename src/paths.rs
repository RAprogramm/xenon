// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The folders Xenon keeps its own files in.

use std::path::PathBuf;

/// The folder Xenon's caches live in.
#[must_use]
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".cache")))
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("xenon")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_folder_ends_with_xenon() {
        assert!(cache_dir().ends_with("xenon"));
    }
}
