// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Editing config.env keys and generating API keys.

use std::{
    fs,
    path::{Path, PathBuf}
};

use crate::{
    config::{Config, backup_config_file, fields::try_set_all},
    error::{AppError, AppResult},
    paths::write_private_atomic
};

/// Put one value of the file into the configuration.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(())` when the key belongs to the configuration.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
pub fn set_config_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<()> {
    if try_set_all(config, key, value, path)? {
        return Ok(());
    }
    Err(AppError::UnknownKey {
        key: key.to_string()
    })
}

/// Rewrite a single key in config.env, preserving all other content.
/// Creates a backup before writing. Writes atomically with 0600 permissions.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn rewrite_config_key(path: &Path, key: &str, value: &str) -> AppResult<PathBuf> {
    let key = key.to_ascii_uppercase();
    let content = fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::ConfigNotFound {
                path: path.display().to_string()
            }
        } else {
            AppError::from(e)
        }
    })?;
    let backup_path = backup_config_file(path)?;
    let mut new_content = String::with_capacity(content.len() + key.len() + value.len() + 10);
    let mut seen = false;
    let entry = format!("{key}={value}\n");
    let prefix = format!("{key}=");
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.to_ascii_uppercase().starts_with(&prefix) {
            seen = true;
            new_content.push_str(&entry);
        } else {
            new_content.push_str(line);
            new_content.push('\n');
        }
    }
    if !seen {
        new_content.push_str(&entry);
    }
    write_private_atomic(path, &new_content)?;
    Ok(backup_path)
}

/// Remove one key from the settings file, keeping every other line.
///
/// The file is backed up first, the rest of the lines — comments included —
/// survive, and the write is atomic.
///
/// # Arguments
///
/// * `path` — the settings file.
/// * `key` — the key to remove.
///
/// # Returns
///
/// The backup path.
///
/// # Errors
///
/// Returns an error when the file cannot be read or written.
pub fn remove_config_key(path: &Path, key: &str) -> AppResult<PathBuf> {
    let content = fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::ConfigNotFound {
                path: path.display().to_string()
            }
        } else {
            AppError::from(e)
        }
    })?;
    let backup_path = backup_config_file(path)?;
    let key = key.to_ascii_uppercase();
    let prefix = format!("{key}=");
    let kept: Vec<&str> = content
        .lines()
        .filter(|line| !line.trim_start().to_ascii_uppercase().starts_with(&prefix))
        .collect();
    write_private_atomic(path, &format!("{}\n", kept.join("\n")))?;
    Ok(backup_path)
}

/// Generate a new API key: hl-gn- + 24 hex chars.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn generate_api_key() -> AppResult<String> {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).map_err(|e| AppError::Generic {
        message: format!("failed to generate API key: {e}")
    })?;
    Ok(format!("hl-gn-{}", hex::encode(bytes)))
}

#[cfg(test)]
mod tests {
    use std::{fs::read_to_string, io::Write};

    use tempfile::NamedTempFile;

    use super::{super::read::load_config, *};

    /// # Notes
    ///
    /// - the backup lands beside the file, so the file lives in a folder of its
    ///   own
    #[test]
    fn test_rewrite_config_key() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();
        let backup = rewrite_config_key(file.path(), "PORT", "9999").unwrap();
        assert!(backup.exists());
        let config = load_config(file.path()).unwrap();
        assert_eq!(config.port, Some(9999));
    }

    #[test]
    fn test_rewrite_config_key_replaces_a_lowercase_line_in_place() {
        let dir = tempfile::TempDir::new().unwrap();
        let mut file = NamedTempFile::new_in(dir.path()).unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "halogen_npu_models=old-a,old-b").unwrap();
        file.flush().unwrap();
        rewrite_config_key(file.path(), "halogen_npu_models", "new-a").unwrap();
        let content = read_to_string(file.path()).unwrap();
        assert_eq!(
            content.lines().count(),
            2,
            "the old line is replaced, not stacked"
        );
        assert!(content.contains("HALOGEN_NPU_MODELS=new-a"));
        let config = load_config(file.path()).unwrap();
        assert_eq!(
            config.halogen_npu_models.as_deref(),
            Some("new-a"),
            "the lowercase line the reader tolerates is rewritten to the canonical case"
        );
    }

    #[test]
    fn test_load_config_tolerates_lowercase_keys() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "halogen_npu_models=asr,tts").unwrap();
        writeln!(file, "halogen_kv_pool_positions=1048576").unwrap();
        file.flush().unwrap();
        let config = load_config(file.path()).unwrap();
        assert_eq!(
            config.halogen_npu_models.as_deref(),
            Some("asr,tts"),
            "a lowercase line the window wrote reaches the field"
        );
        assert_eq!(config.halogen_kv_pool_positions, Some(1_048_576));
    }

    #[test]
    fn test_remove_config_key_takes_a_lowercase_line_out() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "halogen_cache_dir=/old").unwrap();
        file.flush().unwrap();
        remove_config_key(file.path(), "HALOGEN_CACHE_DIR").unwrap();
        let content = std::fs::read_to_string(file.path()).unwrap();
        assert!(
            !content.to_ascii_lowercase().contains("halogen_cache_dir"),
            "the lowercase line is gone: {content}"
        );
        assert!(content.contains("BIND_HOST=127.0.0.1"));
    }

    #[test]
    fn test_generate_api_key_format() {
        let key = generate_api_key().expect("key generation");
        assert!(key.starts_with("hl-gn-"));
        assert_eq!(key.len(), 6 + 24);
        assert!(key[6..].chars().all(|c| c.is_ascii_hexdigit()));
    }
}
