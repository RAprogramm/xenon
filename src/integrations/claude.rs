// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Claude Code settings — point Claude Code at the local Halogen Flash server.
//!
//! Only the Halogen keys are written: the server address, its key, and the
//! model names. Everything else in the settings file stays untouched, and the
//! previous file is kept as a backup before a real change.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::{
    config::Config,
    error::{AppError, AppResult}
};

/// The settings file Claude Code reads.
fn settings_path() -> PathBuf {
    if let Ok(custom) = std::env::var("CLAUDE_SETTINGS") {
        return PathBuf::from(custom);
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude")
        .join("settings.json")
}

/// The model id the server answers with.
fn server_model(config: &Config) -> Option<String> {
    config
        .halogen_model_id
        .clone()
        .filter(|model| !model.is_empty())
}

/// Read the settings file, or an empty document when it does not exist.
fn read_settings(path: &Path) -> AppResult<Value> {
    if !path.exists() {
        return Ok(Value::Object(Map::new()));
    }

    let content = std::fs::read_to_string(path)?;
    serde_json::from_str(&content).map_err(|_| AppError::Generic {
        message: format!(
            "{} is not valid JSON. Fix it first; nothing was changed.",
            path.display()
        )
    })
}

/// Write the settings file atomically with private permissions.
fn write_settings(path: &Path, data: &Value) -> AppResult<()> {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(directory)?;

    let temporary = path.with_extension("tmp");
    let content = serde_json::to_string_pretty(data).map_err(|error| AppError::Generic {
        message: format!("cannot serialize Claude Code settings: {error}")
    })?;

    std::fs::write(&temporary, format!("{content}\n"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))?;
    }

    std::fs::rename(&temporary, path)?;
    Ok(())
}

/// Copy the settings file to a private backup.
fn backup_settings(path: &Path) -> AppResult<PathBuf> {
    let backup = path.with_extension("json.bak");
    std::fs::copy(path, &backup)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&backup, std::fs::Permissions::from_mode(0o600))?;
    }

    Ok(backup)
}

/// Write the Halogen Flash entries into Claude Code settings.
///
/// # Arguments
///
/// * `config` — the loaded Halogen Flash configuration.
/// * `repo_root` — the repository root recorded for the hook, when it is the
///   real repository and not a plugin cache copy.
///
/// # Returns
///
/// `Ok(true)` when the settings changed, `Ok(false)` when they were already
/// correct.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn write_claude_config(config: &Config, repo_root: Option<&Path>) -> AppResult<bool> {
    let path = settings_path();

    let port = config.get::<u16>("PORT", "PORT", 0);
    let api_key = config.get_string("HALOGEN_API_KEY", "HALOGEN_API_KEY", "");
    if port == 0 || api_key.is_empty() {
        return Err(AppError::Generic {
            message: "Halogen Flash is not configured on this machine yet. Run `hfs init` first."
                .to_string()
        });
    }

    let model = server_model(config).ok_or_else(|| AppError::Generic {
        message:
            "Can't tell which model the server answers with. Start it (`hfs model use`) and run \
                  `hfs integrations claude` again."
                .to_string()
    })?;

    let base_url = format!("http://{}:{port}", config.client_host());
    let mut data = read_settings(&path)?;

    let mut environment = Map::new();
    environment.insert("ANTHROPIC_BASE_URL".to_string(), Value::String(base_url));
    environment.insert("ANTHROPIC_API_KEY".to_string(), Value::String(api_key));
    environment.insert(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
        Value::String(model.clone())
    );
    environment.insert(
        "ANTHROPIC_DEFAULT_OPUS_MODEL".to_string(),
        Value::String(model.clone())
    );
    environment.insert(
        "ANTHROPIC_DEFAULT_HAIKU_MODEL".to_string(),
        Value::String(model.clone())
    );

    if let Some(root) = repo_root {
        environment.insert(
            "HALOGEN_REPO_DIR".to_string(),
            Value::String(root.display().to_string())
        );
    }

    let current = data
        .get("env")
        .and_then(|value| value.as_object())
        .cloned()
        .unwrap_or_default();

    let mut changes: Vec<String> = Vec::new();
    for (key, value) in &environment {
        let shown = if key == "ANTHROPIC_API_KEY" {
            "<the server key>".to_string()
        } else {
            value.as_str().unwrap_or_default().to_string()
        };
        if current.get(key) != Some(value) {
            changes.push(format!("{key} = {shown}"));
        }
    }

    let model_changed = data.get("model").and_then(|value| value.as_str()) != Some(model.as_str());
    let model_for_settings = model.clone();
    if changes.is_empty() && !model_changed {
        crate::cli::output::ok("Claude Code already talks to Halogen Flash.");
        return Ok(false);
    }

    if path.exists() {
        let backup = backup_settings(&path)?;
        crate::cli::output::info(&format!("The old settings are in {}.", backup.display()));
    }

    let target = data.as_object_mut().ok_or_else(|| AppError::Generic {
        message: format!("{} is not a JSON object.", path.display())
    })?;

    let environment_entry = target
        .entry("env".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let environment_entry =
        environment_entry
            .as_object_mut()
            .ok_or_else(|| AppError::Generic {
                message: format!("{} has a non-object env entry.", path.display())
            })?;
    environment_entry.extend(environment);
    target.insert("model".to_string(), Value::String(model_for_settings));

    write_settings(&path, &data)?;

    for change in &changes {
        crate::cli::output::ok(&format!("Set {change}"));
    }
    if model_changed {
        crate::cli::output::ok(&format!("Set model = {model}"));
    }
    crate::cli::output::info("Claude Code uses Halogen Flash after it restarts.");

    Ok(true)
}
