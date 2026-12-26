// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The preset store: the folder that keeps them, the name it marks active,
//! and the overlay a start reads on top of the configuration.

use std::{env::var, fs, path::PathBuf};

use super::{
    disk::load,
    record::{Preset, pairs, preset_for_name}
};
use crate::{
    cli::output::warn,
    config::{
        Config, base_config_dir,
        fields::try_set_all,
        state::{read_state, write_state}
    },
    error::{AppError, AppResult}
};

/// The directory the preset files live in.
#[must_use]
pub fn presets_dir() -> PathBuf {
    base_config_dir().join("presets")
}

/// The file one preset is stored in.
#[must_use]
pub fn preset_path(name: &str) -> PathBuf {
    presets_dir().join(format!("{name}.toml"))
}

/// The state key the active preset name is stored under.
pub const ACTIVE_PRESET_KEY: &str = "ACTIVE_PRESET";

/// Every preset on the machine, sorted by name.
///
/// A file that does not parse is reported as an error entry so a broken
/// preset is visible instead of silently missing.
#[must_use]
pub fn list() -> Vec<Result<(String, Preset), (String, String)>> {
    let Ok(entries) = fs::read_dir(presets_dir()) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_some_and(|ext| ext != "toml") {
            continue;
        }
        match fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| toml::from_str::<Preset>(&text).map_err(|error| error.to_string()))
        {
            Ok(preset) => found.push(Ok((stem.to_string(), preset))),
            Err(error) => found.push(Err((stem.to_string(), error)))
        }
    }
    found.sort_by_key(|entry| match entry {
        Ok((name, _)) | Err((name, _)) => name.clone()
    });
    found
}

/// The name of the preset the next start applies.
#[must_use]
pub fn active() -> Option<String> {
    read_state(ACTIVE_PRESET_KEY).filter(|name| !name.is_empty())
}

/// Clear the active preset.
///
/// # Errors
///
/// Returns an error when the state cannot be written.
pub fn clear_active() -> AppResult<()> {
    write_state(ACTIVE_PRESET_KEY, "")
}

/// Apply the active preset for a model to the configuration.
///
/// The environment wins over the preset: a key the session explicitly sets
/// keeps its value. The configuration file always loses to the preset,
/// which is the point of having one.
///
/// # Arguments
///
/// * `config` — the loaded configuration, copied and amended.
/// * `model` — the registry key the start is about to run.
///
/// # Errors
///
/// Returns an error when the active preset does not parse, cannot be read,
/// or names a field the configuration does not know.
pub fn overlay(config: &Config, model: &crate::registry::models::ModelKey) -> AppResult<Config> {
    overlay_named(config, model.as_str())
}

/// Apply the active preset to the configuration for one model, named the
/// way the commands name it: a registry key or the key of an added model.
///
/// # Errors
///
/// Returns an error when the active preset does not parse, cannot be read,
/// or names a field the configuration does not know.
pub fn overlay_named(config: &Config, name: &str) -> AppResult<Config> {
    let Some(preset_name) = active() else {
        return Ok(config.clone());
    };
    let preset = match load(&preset_name) {
        Ok(preset) => preset,
        Err(AppError::ConfigNotFound {
            ..
        }) => {
            warn(&format!(
                "The active preset {preset_name} no longer exists; the start continues without it."
            ));
            clear_active()?;
            return Ok(config.clone());
        }
        Err(error) => return Err(error)
    };
    let owned = preset_for_name(&preset, name);
    let mut effective = config.clone();
    for (key, value) in pairs(&owned) {
        let from_session = var(key).is_ok_and(|set| !set.trim().is_empty());
        if from_session {
            continue;
        }
        let source = format!("preset {preset_name}");
        let applied = try_set_all(&mut effective, key, &value, &source)?;
        if !applied {
            return Err(AppError::InvalidArgument {
                details: format!("{source}: the configuration knows no key {key}")
            });
        }
    }
    Ok(effective)
}

/// The preset the machine would apply at the next start, if any.
#[must_use]
pub fn active_summary() -> Option<(String, Preset)> {
    let name = active()?;
    load(&name).ok().map(|preset| (name, preset))
}
