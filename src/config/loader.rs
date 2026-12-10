// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Config.env loader — strict KEY=value parsing with validation.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf}
};

use crate::{
    config::{CONFIG_ALLOWED_KEYS, Config, fields::try_set_all},
    error::{AppError, AppResult}
};

/// Load config.env as pure data — never evaluated, never expanded.
/// Environment variables take precedence over file values.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config(path: &Path) -> AppResult<Config> {
    load_config_with_env(path, |key| std::env::var(key).ok())
}

/// Load config.env with an explicit environment lookup.
///
/// The lookup decides which environment value wins over the file. It exists
/// so tests can supply their own environment instead of mutating the one the
/// whole process shares.
///
/// The environment wins over the file, so
/// `HALOGEN_REASONING_EFFORT=low hfs model use qwen` overrides the value the
/// setup wrote for this start.
///
/// # Arguments
///
/// * `path` — path of the config file.
/// * `lookup` — returns the environment value of a key, or `None` when the
///   environment does not carry it.
///
/// # Returns
///
/// The loaded configuration.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config_with_env<F>(path: &Path, lookup: F) -> AppResult<Config>
where
    F: Fn(&str) -> Option<String>
{
    let content = fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::ConfigNotFound {
                path: path.display().to_string()
            }
        } else {
            AppError::from(e)
        }
    })?;

    let mut config = Config {
        source_path: Some(path.to_path_buf()),
        ..Config::default()
    };

    let allowed: HashSet<&str> = CONFIG_ALLOWED_KEYS.iter().copied().collect();

    for (line_num, line) in content.lines().enumerate() {
        let line_num = line_num + 1;
        let line = line.trim_end_matches('\r').trim();

        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            return Err(AppError::ConfigInvalid {
                path:   path.display().to_string(),
                reason: format!("line {line_num}: expected KEY=value, got: {line}")
            });
        };

        let key = key.trim();
        let value = value.trim();

        if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || key.starts_with(|c: char| c.is_ascii_digit())
        {
            return Err(AppError::ConfigInvalid {
                path:   path.display().to_string(),
                reason: format!("line {line_num}: invalid variable name: {key}")
            });
        }

        if !allowed.contains(key) {
            return Err(AppError::UnknownKey {
                key: key.to_string()
            });
        }

        let effective = lookup(key)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| value.to_string());

        try_set_all(&mut config, key, &effective, &path.display().to_string())?;
    }

    Ok(config)
}

/// Load config.env, ignoring unknown keys instead of failing.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config_ignoring_unknown_keys(path: &Path) -> AppResult<Config> {
    let allowed: HashSet<&str> = CONFIG_ALLOWED_KEYS.iter().copied().collect();

    let content = fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::ConfigNotFound {
                path: path.display().to_string()
            }
        } else {
            AppError::from(e)
        }
    })?;

    let mut config = Config {
        source_path: Some(path.to_path_buf()),
        ..Config::default()
    };

    for (line_num, line) in content.lines().enumerate() {
        let line_num = line_num + 1;
        let line = line.trim_end_matches('\r').trim();

        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            crate::cli::output::warn(&format!(
                "Line {line_num} of config.env is not KEY=value — it was left out."
            ));
            continue;
        };

        let key = key.trim();
        let value = value.trim();

        if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || key.starts_with(|c: char| c.is_ascii_digit())
        {
            crate::cli::output::warn(&format!(
                "Line {line_num} of config.env names a setting that cannot exist: {key}"
            ));
            continue;
        }

        if !allowed.contains(key) {
            crate::cli::output::warn(&format!(
                "Line {line_num} of config.env names a setting this program does not know: {key}"
            ));
            continue;
        }

        let _ = try_set_all(&mut config, key, value, &path.display().to_string());
    }

    Ok(config)
}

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

    use super::*;

    #[test]
    fn test_load_basic() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config(file.path()).unwrap();
        assert_eq!(config.bind_host, Some("127.0.0.1".to_string()));
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_comment_and_empty_lines() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "# This is a comment").unwrap();
        writeln!(file).unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config(file.path()).unwrap();
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_env_override_wins_over_file() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config_with_env(file.path(), |key| {
            if key == "PORT" {
                Some("9999".to_string())
            } else {
                None
            }
        })
        .unwrap();
        assert_eq!(config.port, Some(9999));
    }

    #[test]
    fn test_env_override_absent_keeps_file_value() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config_with_env(file.path(), |_| None).unwrap();
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_reject_unknown_key() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "INVALID_KEY=value").unwrap();
        file.flush().unwrap();

        let result = load_config(file.path());
        assert!(matches!(result, Err(AppError::UnknownKey { .. })));
    }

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
