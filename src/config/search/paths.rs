// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The paths, the container name and the image of the search service.

use std::path::PathBuf;

use crate::config::base_config_dir;

pub const SEARCH_DIR_NAME: &str = "search";
pub const SETTINGS_FILE: &str = "settings.yml";
pub const SECRET_FILE: &str = ".search-secret";
pub const SEARCH_CONTAINER: &str = "halogen-search";
pub const SEARXNG_IMAGE: &str = "docker.io/searxng/searxng:latest";
pub const MIN_SEARCH_VERSION: &str = "0.21.0";

/// Get the search settings directory (machine-level).
#[must_use]
pub fn search_dir() -> PathBuf {
    base_config_dir().join(SEARCH_DIR_NAME)
}

/// Get the search secret file path.
#[must_use]
pub fn search_secret_path() -> PathBuf {
    base_config_dir().join(SECRET_FILE)
}

/// Get the search container name.
#[must_use]
pub const fn search_container_name() -> &'static str {
    SEARCH_CONTAINER
}

/// Get the `SearXNG` image reference.
#[must_use]
pub const fn searxng_image() -> &'static str {
    SEARXNG_IMAGE
}

/// Minimum Halogen Flash version that supports web search.
#[must_use]
pub const fn min_search_version() -> &'static str {
    MIN_SEARCH_VERSION
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_search_dir() {
        let dir = super::search_dir();
        assert!(dir.ends_with("xenon/search"));
    }
}
