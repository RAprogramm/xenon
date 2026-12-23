// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Shared JSON settings access for the tool integrations.

use std::{
    fs::{copy, create_dir_all, read_to_string, set_permissions},
    path::{Path, PathBuf}
};

use serde_json::{Map, Value};

use crate::{
    cli::output::info,
    error::{AppError, AppResult},
    paths::write_private_atomic
};

/// Read the settings file, or an empty document when it does not exist.
///
/// # Errors
///
/// Returns an error when the file cannot be read or is not valid JSON.
pub fn read_settings(path: &Path) -> AppResult<Value> {
    if !path.exists() {
        return Ok(Value::Object(Map::new()));
    }
    let content = read_to_string(path)?;
    serde_json::from_str(&content).map_err(|_| AppError::Generic {
        message: format!(
            "{} is not valid JSON. Fix it first; nothing was changed.",
            path.display()
        )
    })
}

/// Write the settings file atomically with private permissions.
///
/// # Errors
///
/// Returns an error when the file cannot be written.
pub fn write_settings(path: &Path, data: &Value) -> AppResult<()> {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    create_dir_all(directory)?;
    let content = serde_json::to_string_pretty(data).map_err(|error| AppError::Generic {
        message: format!("cannot serialize the settings: {error}")
    })?;
    write_private_atomic(path, &format!("{content}\n"))
}

/// Copy the settings file to a private backup.
///
/// # Errors
///
/// Returns an error when the copy fails.
pub fn backup_settings(path: &Path) -> AppResult<PathBuf> {
    let backup = path.with_extension("json.bak");
    copy(path, &backup)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        set_permissions(&backup, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(backup)
}

/// Back the settings file up and tell the user where the copy is.
///
/// # Errors
///
/// Returns an error when the copy fails.
pub fn backup_settings_announced(path: &Path) -> AppResult<()> {
    let backup = backup_settings(path)?;
    info(&format!("The old settings are in {}.", backup.display()));
    Ok(())
}
