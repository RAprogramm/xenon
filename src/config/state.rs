// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Machine-level state persistence (last used model, etc.).
//! Separate from config.env to avoid mixing with server settings.

use std::{
    collections::HashSet,
    fs::{File, OpenOptions, create_dir_all, read_to_string},
    os::unix::io::AsRawFd,
    path::{Path, PathBuf}
};

use crate::{
    config::{base_config_dir, loader::parse_line, set_private_permissions},
    error::{AppError, AppResult},
    paths::write_private_atomic
};

const STATE_FILE_NAME: &str = "state.env";
const ALLOWED_STATE_KEYS: &[&str] = &[
    "LAST_MODEL",
    "ACTIVE_PRESET",
    "LAST_UPGRADE",
    "NOTIFIED_ENGINE",
    "NOTIFIED_ERROR"
];

/// Get the state file path.
#[must_use]
pub fn state_file_path() -> PathBuf {
    base_config_dir().join(STATE_FILE_NAME)
}

/// Read a state setting.
#[must_use]
pub fn read_state(key: &str) -> Option<String> {
    read_state_at(&state_file_path(), key)
}

/// Read a state setting from one file.
///
/// Split from [`read_state`] so the resolution of the machine state file
/// stays out of the read logic, and tests can target a path directly instead
/// of moving the process environment.
#[must_use]
fn read_state_at(path: &Path, key: &str) -> Option<String> {
    if !path.exists() {
        return None;
    }
    let content = read_to_string(path).ok()?;
    let allowed: HashSet<&str> = ALLOWED_STATE_KEYS.iter().copied().collect();
    for line in content.lines() {
        let line = line.trim();
        if let Ok((parsed_key, value)) = parse_line(line, &allowed)
            && parsed_key == key
        {
            return Some(value.to_string());
        }
    }
    None
}

/// The state file with the key replaced, or the key added.
fn state_content(existing: Option<String>, key: &str, value: &str) -> String {
    let entry = format!("{key}={value}");
    let mut content = String::new();
    let mut replaced = false;
    for line in existing.unwrap_or_default().lines() {
        if line.trim().starts_with(&format!("{key}=")) {
            content.push_str(&entry);
            content.push('\n');
            replaced = true;
        } else if !line.trim().is_empty() {
            content.push_str(line);
            content.push('\n');
        }
    }
    if !replaced {
        content.push_str(&entry);
        content.push('\n');
    }
    content
}

/// Serializes the state writes of concurrent processes.
///
/// The file is rewritten whole for every key, so two processes writing
/// different keys at once would silently drop one of the writes. The lock
/// lives in a sidecar file next to the state file: the state file itself is
/// replaced by rename, and a lock taken on it would not survive the write.
///
/// # Notes
///
/// - SAFETY: the descriptor belongs to the open file and stays valid for the
///   call; the kernel drops the lock when the file closes.
///
/// # Errors
///
/// Returns an error when the lock file cannot be opened or locked.
fn lock_state(path: &Path) -> AppResult<File> {
    let mut lock_name = path.as_os_str().to_os_string();
    lock_name.push(".lock");
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path.with_file_name(lock_name))?;
    let status = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
    if status == 0 {
        Ok(file)
    } else {
        Err(std::io::Error::last_os_error().into())
    }
}

/// Write a state setting (atomic write via rename).
///
/// # Errors
///
/// Returns an error when the key or value is rejected, or the write fails.
pub fn write_state(key: &str, value: &str) -> AppResult<()> {
    if !ALLOWED_STATE_KEYS.contains(&key) {
        return Err(AppError::InvalidArgument {
            details: format!("unknown state key: {key}")
        });
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AppError::InvalidArgument {
            details: format!("invalid value for {key}: {value}")
        });
    }
    write_state_at(&state_file_path(), key, value)
}

/// Write a state setting to one file (atomic write via rename).
///
/// Split from [`write_state`] so the machine state file resolution stays out
/// of the write logic, and tests can target a path directly instead of
/// moving the process environment.
///
/// # Errors
///
/// Returns an error when the write fails.
fn write_state_at(path: &Path, key: &str, value: &str) -> AppResult<()> {
    let dir = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    create_dir_all(&dir)?;
    set_private_permissions(&dir)?;
    let _lock = lock_state(path)?;
    let existing = if path.exists() {
        Some(read_to_string(path)?)
    } else {
        None
    };
    let content = state_content(existing, key, value);
    write_private_atomic(path, &content)
}

/// The record of the last successful upgrade, when there was one.
#[must_use]
pub fn last_upgrade() -> Option<String> {
    read_state("LAST_UPGRADE").filter(|record| !record.is_empty())
}

/// Record a successful upgrade: the stamp and the scopes that applied.
///
/// # Errors
///
/// Returns an error when the state cannot be written.
pub fn set_last_upgrade(record: &str) -> AppResult<()> {
    write_state("LAST_UPGRADE", record)
}

/// The engine version the desktop was last notified about.
#[must_use]
pub fn notified_engine() -> Option<String> {
    read_state("NOTIFIED_ENGINE").filter(|version| !version.is_empty())
}

/// Record the engine version the desktop was notified about.
///
/// # Errors
///
/// Returns an error when the state cannot be written.
pub fn set_notified_engine(version: &str) -> AppResult<()> {
    write_state("NOTIFIED_ENGINE", version)
}

/// The error notice the desktop was last sent, as `{hash}-{stamp}`.
#[must_use]
pub fn notified_error() -> Option<String> {
    read_state("NOTIFIED_ERROR").filter(|record| !record.is_empty())
}

/// Record the error notice the desktop was last sent.
///
/// # Errors
///
/// Returns an error when the state cannot be written.
pub fn set_notified_error(record: &str) -> AppResult<()> {
    write_state("NOTIFIED_ERROR", record)
}

/// Get the last used model key.
#[must_use]
pub fn last_used_model() -> Option<String> {
    read_state("LAST_MODEL")
}

/// The recorded last used model in one state file.
///
/// Split from [`last_used_model`] so a reader of the machine state names the
/// file it reads, and a test can point at a file of its own.
#[must_use]
pub fn last_used_name_at(path: &Path) -> Option<String> {
    read_state_at(path, "LAST_MODEL")
}

/// Set the last used model key.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn set_last_used_model(model: &str) -> AppResult<()> {
    write_state("LAST_MODEL", model)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn test_state_roundtrip() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("state.env");
        write_state_at(&path, "LAST_MODEL", "qwen3.8").unwrap();
        assert_eq!(
            read_state_at(&path, "LAST_MODEL"),
            Some("qwen3.8".to_string())
        );
        write_state_at(&path, "LAST_MODEL", "inkling").unwrap();
        assert_eq!(
            read_state_at(&path, "LAST_MODEL"),
            Some("inkling".to_string())
        );
    }

    #[test]
    fn test_invalid_key_rejected() {
        let result = write_state("INVALID_KEY", "value");
        assert!(matches!(result, Err(AppError::InvalidArgument { .. })));
    }

    #[test]
    fn test_invalid_value_rejected() {
        let result = write_state("LAST_MODEL", "invalid@value");
        assert!(matches!(result, Err(AppError::InvalidArgument { .. })));
    }

    #[test]
    fn the_error_notice_record_roundtrips() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("state.env");
        assert_eq!(read_state_at(&path, "NOTIFIED_ERROR"), None);
        write_state_at(&path, "NOTIFIED_ERROR", "1a2b3f-1766200000").unwrap();
        assert_eq!(
            read_state_at(&path, "NOTIFIED_ERROR"),
            Some("1a2b3f-1766200000".to_string())
        );
    }
}
