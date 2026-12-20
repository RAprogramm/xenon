// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The folders Xenon keeps its own files in, and the atomic write they share.

use std::{
    fs::{read_dir, remove_dir_all, remove_file, rename, set_permissions},
    path::{Path, PathBuf}
};

use crate::{cli::output::info, error::AppResult, weights::gibibytes_f64};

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
/// The configuration's `HALOGEN_CACHE_DIR` or the profile's `cache_dir`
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

/// Calculate the size of the prompt-cache directory in GiB.
///
/// # Returns
///
/// The size in GiB, or `0.0` if the directory does not exist.
#[must_use]
pub fn prompt_cache_size_gib(config: &crate::config::Config) -> f64 {
    let dir = prompt_cache_dir(config);
    if !dir.exists() {
        return 0.0;
    }
    let bytes = dir_size(&dir);
    gibibytes_f64(bytes)
}

/// Recursively calculate the size of a directory in bytes.
fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(metadata) = entry.metadata() {
                if metadata.is_file() {
                    total += metadata.len();
                } else if metadata.is_dir() {
                    total += dir_size(&entry.path());
                }
            }
        }
    }
    total
}

/// Prune old prompt-cache subtrees that belong to configurations no longer in
/// use.
///
/// The prompt cache keeps one subtree per configuration: the engine build,
/// the weights file, the context size, and every setting that changes the
/// saved bytes. This function removes subtrees older than the given days
/// when the total cache size exceeds the budget.
///
/// # Arguments
///
/// * `config` — the loaded configuration for the cache directory and budget.
/// * `older_than_days` — remove subtrees not accessed since this many days.
///
/// # Errors
///
/// Returns an error when the directory cannot be read or a file cannot be
/// removed.
pub fn prune_prompt_cache(config: &crate::config::Config, older_than_days: u64) -> AppResult<()> {
    let dir = prompt_cache_dir(config);
    if !dir.exists() {
        return Ok(());
    }
    let budget_bytes = config
        .halogen_cache_disk_gib
        .map_or(u64::MAX, |gib| gib * 1024 * 1024 * 1024);
    let current_size = dir_size(&dir);
    if current_size <= budget_bytes {
        return Ok(());
    }
    let cutoff = std::time::SystemTime::now()
        .checked_sub(std::time::Duration::from_secs(
            older_than_days * 24 * 60 * 60
        ))
        .unwrap_or(std::time::UNIX_EPOCH);
    let mut removed = 0u64;
    if let Ok(entries) = read_dir(&dir) {
        for entry in entries.flatten() {
            let removed_entry = entry.metadata().and_then(|m| {
                if !m.is_dir() {
                    return Err(std::io::Error::other("not a dir"));
                }
                let accessed = m.accessed()?;
                if accessed >= cutoff {
                    return Err(std::io::Error::other("not old"));
                }
                let size = dir_size_owned(&entry.path())?;
                remove_dir_all(entry.path())?;
                Ok(size)
            });
            if let Ok(size) = removed_entry {
                removed += size;
            }
        }
    }
    if removed > 0 {
        info(&format!(
            "Pruned {:.2} GiB of old prompt-cache subtrees",
            crate::weights::gibibytes_f64(removed)
        ));
    }
    Ok(())
}

/// Calculate the size of a directory in bytes, taking ownership to avoid
/// borrow issues in the prune loop.
fn dir_size_owned(dir: &Path) -> std::io::Result<u64> {
    let mut total = 0u64;
    if let Ok(entries) = read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(metadata) = entry.metadata() {
                if metadata.is_file() {
                    total += metadata.len();
                } else if metadata.is_dir() {
                    total += dir_size_owned(&entry.path())?;
                }
            }
        }
    }
    Ok(total)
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
fn write_temporary(path: &Path, content: &str, mode: Option<u32>) -> AppResult<()> {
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
fn open_temporary(temporary: &Path, mode: Option<u32>) -> AppResult<std::fs::File> {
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
fn open_temporary(temporary: &Path, _mode: Option<u32>) -> AppResult<std::fs::File> {
    std::fs::File::create(temporary).map_err(Into::into)
}

/// Give the temporary file the mode the caller asked for.
#[cfg(unix)]
fn apply_mode(temporary: &Path, mode: Option<u32>) -> AppResult<()> {
    use std::os::unix::fs::PermissionsExt as _;
    if let Some(mode) = mode {
        set_permissions(temporary, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// The mode does not exist off Unix; the write keeps the default permissions.
#[cfg(not(unix))]
fn apply_mode(_temporary: &Path, _mode: Option<u32>) -> AppResult<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::read_dir;

    use super::*;

    #[test]
    fn the_cache_folder_ends_with_xenon() {
        assert!(cache_dir().ends_with("xenon"));
    }

    #[cfg(unix)]
    #[test]
    fn the_private_write_carries_owner_only_permissions() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("state.env");
        write_private_atomic(&path, "LAST_MODEL=qwen3.8\n").expect("private write");
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn the_atomic_write_leaves_no_temporary_behind() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("status.env");
        write_atomic(&path, "SCHEMA=1\n").expect("write");
        assert_eq!(std::fs::read_to_string(&path).expect("read"), "SCHEMA=1\n");
        let leftovers: Vec<_> = read_dir(dir.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "status.env")
            .collect();
        assert!(leftovers.is_empty());
    }
}
