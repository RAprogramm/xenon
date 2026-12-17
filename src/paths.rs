// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The folders Xenon keeps its own files in, and the atomic write they share.

use std::path::{Path, PathBuf};

use crate::error::AppResult;

/// The folder Xenon's caches live in.
#[must_use]
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".cache")))
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("xenon")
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
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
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
        std::fs::set_permissions(temporary, std::fs::Permissions::from_mode(mode))?;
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
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "status.env")
            .collect();
        assert!(leftovers.is_empty());
    }
}
