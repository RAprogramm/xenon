// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Editing config.env keys and generating API keys.

use std::{
    fs,
    path::{Path, PathBuf}
};

use crate::{
    config::{Config, fields::try_set_all},
    error::{AppError, AppResult}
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
pub fn rewrite_config_key(
    path: &Path,
    key: &str,
    value: &str,
    insert_after: Option<&str>
) -> AppResult<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let content = fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::ConfigNotFound {
                path: path.display().to_string()
            }
        } else {
            AppError::from(e)
        }
    })?;

    let backup_dir = path
        .parent()
        .ok_or_else(|| AppError::ConfigInvalid {
            path:   path.display().to_string(),
            reason: "no parent directory".to_string()
        })?
        .join("backups");
    fs::create_dir_all(&backup_dir)?;
    let backup_path = backup_dir.join(format!(
        "config.env-{}-{}.bak",
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S"),
        uuid::Uuid::new_v4().simple()
    ));
    fs::copy(path, &backup_path)?;

    let mut new_content = String::with_capacity(content.len() + key.len() + value.len() + 10);
    let mut seen = false;
    let mut inserted_after = false;
    let entry = format!("{key}={value}\n");

    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with(&format!("{key}=")) {
            seen = true;
            new_content.push_str(&entry);
        } else {
            new_content.push_str(line);
            new_content.push('\n');
            if !inserted_after
                && let Some(after) = insert_after
                && trimmed.starts_with(&format!("{after}="))
            {
                new_content.push_str(&entry);
                inserted_after = true;
            }
        }
    }

    if !seen && !inserted_after {
        new_content.push_str(&entry);
    }

    let tmp_path = path.with_extension("tmp");
    fs::write(&tmp_path, new_content)?;
    let mut perms = fs::metadata(&tmp_path)?.permissions();
    perms.set_mode(0o600);
    fs::set_permissions(&tmp_path, perms)?;
    fs::rename(tmp_path, path)?;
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
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::{super::read::load_config, *};

    #[test]
    fn test_rewrite_config_key() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let backup = rewrite_config_key(file.path(), "PORT", "9999", None).unwrap();
        assert!(backup.exists());

        let config = load_config(file.path()).unwrap();
        assert_eq!(config.port, Some(9999));
    }

    #[test]
    fn test_generate_api_key_format() {
        let key = generate_api_key().expect("key generation");
        assert!(key.starts_with("hl-gn-"));
        assert_eq!(key.len(), 6 + 24);
        assert!(key[6..].chars().all(|c| c.is_ascii_hexdigit()));
    }
}
