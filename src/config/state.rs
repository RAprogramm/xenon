// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Machine-level state persistence (last used model, etc.).
//! Separate from config.env to avoid mixing with server settings.

use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

const STATE_FILE_NAME: &str = "state.env";
const ALLOWED_STATE_KEYS: &[&str] = &["LAST_MODEL"];

/// Get the state file path.
#[must_use]
pub fn state_file_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("halogen-flash")
        .join(STATE_FILE_NAME)
}

/// Read a state setting.
#[must_use]
pub fn read_state(key: &str) -> Option<String> {
    let path = state_file_path();
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let line = line.trim();
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().to_string());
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

/// Write a state setting (atomic write via rename).
///
/// # Errors
///
/// Returns an error when the operation fails.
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

    let path = state_file_path();
    let dir = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();

    std::fs::create_dir_all(&dir)?;
    set_permissions(&dir)?;

    let tmp_path = dir.join(format!(
        ".{}.tmp.{}",
        STATE_FILE_NAME,
        uuid::Uuid::new_v4().simple()
    ));

    let existing = if path.exists() {
        Some(std::fs::read_to_string(&path)?)
    } else {
        None
    };
    let content = state_content(existing, key, value);

    std::fs::write(&tmp_path, content)?;
    set_permissions(&tmp_path)?;
    std::fs::rename(tmp_path, path)?;
    Ok(())
}

/// Get the last used model key.
#[must_use]
pub fn last_used_model() -> Option<String> {
    read_state("LAST_MODEL")
}

/// Set the last used model key.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn set_last_used_model(model: &str) -> AppResult<()> {
    write_state("LAST_MODEL", model)
}

fn set_permissions(path: &Path) -> AppResult<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path)?.permissions();
        perms.set_mode(0o600);
        std::fs::set_permissions(path, perms)?;
        if path.is_dir() {
            let mut dir_perms = std::fs::metadata(path)?.permissions();
            dir_perms.set_mode(0o700);
            std::fs::set_permissions(path, dir_perms)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn test_state_roundtrip() {
        let temp_dir = TempDir::new().unwrap();
        let _state_path = temp_dir.path().join("state.env");

        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", temp_dir.path());
        }

        write_state("LAST_MODEL", "qwen3.8").unwrap();
        assert_eq!(last_used_model(), Some("qwen3.8".to_string()));

        write_state("LAST_MODEL", "inkling").unwrap();
        assert_eq!(last_used_model(), Some("inkling".to_string()));

        unsafe {
            std::env::remove_var("XDG_CONFIG_HOME");
        }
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
}
