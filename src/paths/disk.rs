// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The folders the app writes to: the cache and its budget, and the atomic
//! write that lands a file without ever leaving a half-written one.

use std::{
    fs::{read_dir, remove_dir_all, remove_file, rename, set_permissions},
    path::{Path, PathBuf}
};

use super::pruned::Pruned;
use crate::{error::AppResult, registry::size::dir_size_recursive};

/// The folder Xenon's caches live in.
#[must_use]
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".cache")))
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("xenon")
}

/// The prompt-cache directory the server persists conversations into.
///
/// The configuration's `HALOGEN_CACHE_DIR` or the preset's `cache_dir`
/// overrides this. When neither is set, the server uses the default cache
/// directory under the user's cache folder.
#[must_use]
pub fn prompt_cache_dir(config: &crate::config::Config) -> PathBuf {
    config
        .halogen_cache_dir
        .as_deref()
        .filter(|dir| !dir.trim().is_empty())
        .map_or_else(cache_dir, PathBuf::from)
}

/// The bytes everything under `dir` holds.
///
/// # Arguments
///
/// * `dir` — the folder to measure.
///
/// # Returns
///
/// The apparent size of every file under `dir`, or `0` when the folder does
/// not exist.
#[must_use]
pub fn folder_bytes(dir: &Path) -> u64 {
    dir_size_recursive(dir)
}

/// Delete the oldest prompt-cache subtrees until the whole cache folder sits
/// under the budget, oldest first, stopping when nothing older remains.
///
/// The prompt cache keeps one subtree per configuration: the engine build,
/// the weights file, the context size, and every setting that changes the
/// saved bytes. The deletion set stops at the prompt-cache folder: the
/// knowledge base and the upstream registry cache sit beside it under the
/// same cache folder, and they are not the prompt cache's to remove. When
/// the prompt-cache folder is the whole cache folder, the prune deletes
/// nothing, so those files survive the setting that points the prompt cache
/// at the cache folder itself.
///
/// # Arguments
///
/// * `cache` — the whole cache folder the budget weighs.
/// * `prompt` — the prompt-cache folder whose subtrees the prune deletes.
/// * `budget_bytes` — the budget the prune works toward.
///
/// # Errors
///
/// Returns an error when a subtree cannot be removed. A folder the prune
/// cannot list is left alone, and the prune deletes nothing from it.
pub fn prune_to_budget(cache: &Path, prompt: &Path, budget_bytes: u64) -> AppResult<Pruned> {
    let total = folder_bytes(cache);
    let pruned = Pruned {
        freed_bytes:     0,
        remaining_bytes: total,
        under_budget:    total <= budget_bytes,
        removed:         Vec::new()
    };
    if total <= budget_bytes || prompt == cache {
        return Ok(pruned);
    }
    let mut freed = 0u64;
    let mut removed = Vec::new();
    for path in oldest_first(prompt) {
        if total.saturating_sub(freed) <= budget_bytes {
            break;
        }
        let size = dir_size_recursive(&path);
        remove_dir_all(&path)?;
        freed += size;
        removed.push(path);
    }
    let remaining_bytes = folder_bytes(cache);
    Ok(Pruned {
        freed_bytes: freed,
        remaining_bytes,
        under_budget: remaining_bytes <= budget_bytes,
        removed
    })
}

/// The directories under `prompt`, oldest first by their last write.
pub fn oldest_first(prompt: &Path) -> Vec<PathBuf> {
    let mut subtrees: Vec<(std::time::SystemTime, PathBuf)> = read_dir(prompt)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            if !metadata.is_dir() {
                return None;
            }
            let written = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
            Some((written, entry.path()))
        })
        .collect();
    subtrees.sort_by_key(|(written, _)| *written);
    subtrees.into_iter().map(|(_, path)| path).collect()
}

/// Write `content` to `path` atomically: through a uniquely named temporary
/// file beside it, synced, and renamed into place, so a reader never sees
/// half of it and two writers never share a temporary.
///
/// # Arguments
///
/// * `path` — the file to write.
/// * `content` — what the file holds.
///
/// # Errors
///
/// Returns an error when the temporary file cannot be written, synced, or
/// renamed. The temporary file is removed when the write fails.
pub fn write_atomic(path: &Path, content: &str) -> AppResult<()> {
    write_temporary(path, content, None)
}

/// [`write_atomic`] for a file only its owner may read: on Unix the result
/// carries mode 0600.
///
/// # Errors
///
/// Same as [`write_atomic`].
pub fn write_private_atomic(path: &Path, content: &str) -> AppResult<()> {
    write_temporary(path, content, Some(0o600))
}

/// Write the temporary, apply the mode, and rename it over `path`; remove
/// the temporary when any step fails.
pub fn write_temporary(path: &Path, content: &str, mode: Option<u32>) -> AppResult<()> {
    let temporary = path.with_extension(format!("tmp.{}", uuid::Uuid::new_v4().simple()));
    let result = (|| -> AppResult<()> {
        use std::io::Write as _;
        let mut file = open_temporary(&temporary, mode)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        apply_mode(&temporary, mode)?;
        rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = remove_file(&temporary);
    }
    result
}

/// Create the temporary file carrying the caller's mode from the first byte,
/// so a private file is never world-readable, even for a moment.
#[cfg(unix)]
pub fn open_temporary(temporary: &Path, mode: Option<u32>) -> AppResult<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    if let Some(mode) = mode {
        options.mode(mode);
    }
    Ok(options.open(temporary)?)
}

/// The mode does not exist at creation off Unix; the write keeps the defaults.
#[cfg(not(unix))]
pub fn open_temporary(temporary: &Path, _mode: Option<u32>) -> AppResult<std::fs::File> {
    std::fs::File::create(temporary).map_err(Into::into)
}

/// Give the temporary file the mode the caller asked for.
#[cfg(unix)]
pub fn apply_mode(temporary: &Path, mode: Option<u32>) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt as _;
    if let Some(mode) = mode {
        set_permissions(temporary, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// The mode does not exist off Unix; the write keeps the default permissions.
#[cfg(not(unix))]
pub fn apply_mode(_temporary: &Path, _mode: Option<u32>) -> AppResult<()> {
    Ok(())
}
