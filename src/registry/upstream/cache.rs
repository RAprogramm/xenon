// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The local cache of the gathered upstream answer.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{OnceLock, RwLock},
    time::{SystemTime, UNIX_EPOCH}
};

use super::model::{IMAGE_REPOSITORY, UpstreamImage, UpstreamModel, UpstreamRegistry};
use crate::{
    error::{AppError, AppResult},
    paths::cache_dir
};

/// How long a cached answer stays fresh.
const CACHE_TTL_SECS: u64 = 24 * 60 * 60;
/// Snapshot captured at build time.
const EMBEDDED_SNAPSHOT: &str = include_str!("upstream_snapshot.json");

/// Global holder of the current answer.
fn holder() -> &'static RwLock<UpstreamRegistry> {
    static HOLDER: OnceLock<RwLock<UpstreamRegistry>> = OnceLock::new();
    HOLDER.get_or_init(|| RwLock::new(initial_registry()))
}

/// The answer the crate works with right now.
#[must_use]
pub fn current() -> UpstreamRegistry {
    holder()
        .read()
        .map_or_else(|_| initial_registry(), |registry| registry.clone())
}

/// Model facts the crate works with right now.
#[must_use]
pub fn current_model(key: &str) -> Option<UpstreamModel> {
    current().models.get(key).cloned()
}

/// Replace the answer the crate works with.
pub fn store(registry: UpstreamRegistry) {
    if let Ok(mut guard) = holder().write() {
        *guard = registry;
    }
}

/// The registry the crate starts with: the cache when it is readable, the
/// embedded snapshot otherwise.
fn initial_registry() -> UpstreamRegistry {
    if let Some(cached) = load_cache() {
        return cached;
    }

    match embedded() {
        Ok(snapshot) => snapshot,
        Err(error) => {
            crate::cli::output::warn(&format!(
                "The upstream snapshot inside this binary is unusable: {error}"
            ));
            empty_registry()
        }
    }
}

/// The snapshot embedded at build time.
///
/// # Errors
///
/// Returns an error when the embedded snapshot does not parse.
pub fn embedded() -> AppResult<UpstreamRegistry> {
    serde_json::from_str(EMBEDDED_SNAPSHOT).map_err(|error| AppError::Generic {
        message: format!("the embedded upstream snapshot does not parse: {error}")
    })
}

/// An empty registry, used when even the snapshot cannot be read.
fn empty_registry() -> UpstreamRegistry {
    UpstreamRegistry {
        fetched_at: 0,
        image:      UpstreamImage {
            repository: IMAGE_REPOSITORY.to_string(),
            tags:       Vec::new(),
            version:    None,
            env:        BTreeMap::new()
        },
        models:     BTreeMap::new()
    }
}

/// Path of the cache file.
fn cache_path() -> PathBuf {
    cache_dir().join("upstream-registry.json")
}

/// Read the cached answer.
#[must_use]
pub fn load_cache() -> Option<UpstreamRegistry> {
    let content = std::fs::read_to_string(cache_path()).ok()?;
    serde_json::from_str(&content).ok()
}

/// Whether a registry cache file exists at all.
#[must_use]
pub fn cache_exists() -> bool {
    cache_path().is_file()
}

/// Whether the cached answer is still fresh, and the cached registry if it is.
#[must_use]
pub fn fresh_cache() -> Option<UpstreamRegistry> {
    let registry = load_cache()?;
    if now_secs().saturating_sub(registry.fetched_at) <= CACHE_TTL_SECS {
        Some(registry)
    } else {
        None
    }
}

/// Whether the cached answer is still fresh.
#[must_use]
pub fn cache_is_fresh() -> bool {
    fresh_cache().is_some()
}

/// Write the answer to the cache.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn save_cache(registry: &UpstreamRegistry) -> AppResult<()> {
    let path = cache_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(registry)?;
    std::fs::write(path, json)?;
    Ok(())
}

/// Current time in seconds since the Unix epoch.
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_snapshot_reads() {
        let registry = embedded().expect("the embedded snapshot parses");
        assert_eq!(registry.image.repository, IMAGE_REPOSITORY);
    }

    #[test]
    fn test_latest_tag_with_suffix() {
        let registry = embedded().expect("the embedded snapshot parses");
        if let Some(tag) = registry.latest_tag_with_suffix("-flint-preview") {
            assert!(tag.ends_with("-flint-preview"));
        }
    }
}
