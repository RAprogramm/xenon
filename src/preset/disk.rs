// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The preset files on disk: the name they answer to, and the read, write,
//! delete and mark that touch them.

use std::{fs, path::PathBuf};

use super::{
    record::{Preset, load_at, save_at},
    store::{ACTIVE_PRESET_KEY, preset_path, presets_dir}
};
use crate::{
    config::state::write_state,
    error::{AppError, AppResult}
};

/// A name error a preset operation carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// The name is empty.
    Empty,
    /// The name carries a character that does not belong in a file name.
    Character,
    /// The name is a reserved TOML or file-system spelling.
    Reserved
}

/// Whether the name can be a preset file name.
///
/// # Errors
///
/// Returns an error when the name cannot be a preset file name.
pub fn valid_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name == "." || name == ".." {
        return Err(NameError::Reserved);
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(NameError::Character);
    }
    Ok(())
}

/// Read one preset by name.
///
/// # Errors
///
/// Returns an error when the name is invalid, the file is missing or the
/// file does not parse.
pub fn load(name: &str) -> AppResult<Preset> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    load_at(&presets_dir(), name)
}

/// Write one preset by name, creating the directory when needed.
///
/// # Errors
///
/// Returns an error when the name is invalid or the file cannot be written.
pub fn save(name: &str, preset: &Preset) -> AppResult<PathBuf> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    save_at(&presets_dir(), name, preset)
}

/// Delete one preset by name.
///
/// # Errors
///
/// Returns an error when the name is invalid or the file cannot be removed.
pub fn delete(name: &str) -> AppResult<()> {
    valid_name(name).map_err(|error| AppError::InvalidArgument {
        details: error.text().to_string()
    })?;
    let path = preset_path(name);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into())
    }
}

/// Point the next start at a preset.
///
/// # Errors
///
/// Returns an error when the preset does not exist or the state cannot be
/// written.
pub fn set_active(name: &str) -> AppResult<()> {
    load(name)?;
    write_state(ACTIVE_PRESET_KEY, name)
}
