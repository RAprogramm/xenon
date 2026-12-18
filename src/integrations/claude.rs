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
    error::{AppError, AppResult},
    integrations::settings::{backup_settings_announced, read_settings, write_settings},
};

/// The settings file Claude Code reads.
pub(crate) fn settings_path() -> PathBuf {
    if let Ok(custom) = std::env::var("CLAUDE_SETTINGS") {
        return PathBuf::from(custom);
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".claude")
        .join("settings.json")
}

/// The model id the configuration names, when it names one.
fn server_model(config: &Config) -> Option<String> {
    config
        .halogen_model_id
        .clone()
        .filter(|model| !model.is_empty())
}

/// The model id the running server answers with, read from `/health`.
///
/// The answer is the truth of the moment: whichever checkpoint the server
/// loaded, that is the id every client must ask for.
async fn health_model_id(config: &Config) -> Option<String> {
    let port = config.server_port();
    let client = crate::http::client_with_timeout(std::time::Duration::from_secs(5)).ok()?;
    let url = format!("http://{}:{port}/health", config.client_host());
    let health = crate::http::get_json::<Value>(&client, &url, &config.api_key_or_empty())
        .await
        .ok()?;
    health
        .get("model")
        .and_then(Value::as_str)
        .map(String::from)
}

/// Point Claude Code at the server as it runs now.
///
/// The model id comes from the configuration, or from the running server when
/// the configuration names none — the server is the truth of which model
/// answers. Callers that switch a model call this right after the model
/// answers, so the settings never keep naming a model the server dropped.
///
/// # Arguments
///
/// * `config` — the loaded Halogen Flash configuration.
///
/// # Returns
///
/// `Ok(true)` when the settings changed, `Ok(false)` when they were already
/// correct.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn sync_claude_config(config: &Config) -> AppResult<bool> {
    let root = crate::integrations::install::recorded_repo_root();
    let model = match server_model(config) {
        Some(model) => Some(model),
        None => health_model_id(config).await,
    };
    let model = model.ok_or_else(|| AppError::Generic {
        message:
            "Can't tell which model the server answers with. Start it (`xenon model use`) and run \
                  `xenon integrations claude` again."
                .to_string(),
    })?;
    write_claude_config(config, root.as_deref(), &model)
}

/// Write the Halogen Flash entries into Claude Code settings.
///
/// # Arguments
///
/// * `config` — the loaded Halogen Flash configuration.
/// * `repo_root` — the repository root recorded for the hook, when it is the
///   real repository and not a plugin cache copy.
/// * `model` — the model id the server answers with.
///
/// # Returns
///
/// `Ok(true)` when the settings changed, `Ok(false)` when they were already
/// correct.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn write_claude_config(config: &Config, repo_root: Option<&Path>, model: &str) -> AppResult<bool> {
    let path = settings_path();

    let port = config.get::<u16>("PORT", "PORT", 0);
    let api_key = config.get_string("HALOGEN_API_KEY", "HALOGEN_API_KEY", "");
    if port == 0 || api_key.is_empty() {
        return Err(AppError::Generic {
            message: "Xenon is not configured on this machine yet. Run `xenon init` first."
                .to_string(),
        });
    }

    let model = model.to_string();

    let base_url = format!("http://{}:{port}", config.client_host());
    let mut data = read_settings(&path)?;

    let mut environment = Map::new();
    environment.insert("ANTHROPIC_BASE_URL".to_string(), Value::String(base_url));
    environment.insert("ANTHROPIC_API_KEY".to_string(), Value::String(api_key));
    environment.insert(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
        Value::String(model.clone()),
    );
    environment.insert(
        "ANTHROPIC_DEFAULT_OPUS_MODEL".to_string(),
        Value::String(model.clone()),
    );
    environment.insert(
        "ANTHROPIC_DEFAULT_HAIKU_MODEL".to_string(),
        Value::String(model.clone()),
    );

    if let Some(root) = repo_root {
        environment.insert(
            "XENON_REPO_DIR".to_string(),
            Value::String(root.display().to_string()),
        );
    }

    let current = data
        .get("env")
        .and_then(|value| value.as_object())
        .cloned()
        .unwrap_or_default();

    let stale_repo_dir = repo_root.is_none() && current.contains_key("XENON_REPO_DIR");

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
    if changes.is_empty() && !model_changed && !stale_repo_dir {
        crate::cli::output::ok("Claude Code already talks to Halogen Flash.");
        return Ok(false);
    }

    if path.exists() {
        backup_settings_announced(&path)?;
    }

    let target = data.as_object_mut().ok_or_else(|| AppError::Generic {
        message: format!("{} is not a JSON object.", path.display()),
    })?;

    let environment_entry = target
        .entry("env".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    let environment_entry =
        environment_entry
            .as_object_mut()
            .ok_or_else(|| AppError::Generic {
                message: format!("{} has a non-object env entry.", path.display()),
            })?;
    environment_entry.extend(environment);
    if stale_repo_dir {
        environment_entry.remove("XENON_REPO_DIR");
    }
    target.insert("model".to_string(), Value::String(model_for_settings));

    write_settings(&path, &data)?;

    for change in &changes {
        crate::cli::output::ok(&format!("Set {change}"));
    }
    if model_changed {
        crate::cli::output::ok(&format!("Set model = {model}"));
    }
    if stale_repo_dir {
        crate::cli::output::ok("Cleared XENON_REPO_DIR — the old repository path is gone.");
    }
    crate::cli::output::info("Claude Code uses Halogen Flash after it restarts.");

    Ok(true)
}

/// Whether the Claude Code settings already point at the local server.
///
/// A rotation writes the settings only for a user who opted into the local
/// server before; the guard keeps `settings.json` of a real-API user out of
/// the way.
#[must_use]
pub fn settings_point_at_server() -> bool {
    let Ok(data) = read_settings(&settings_path()) else {
        return false;
    };
    data.get("env")
        .and_then(Value::as_object)
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(Value::as_str)
        .is_some_and(|url| url.contains("127.0.0.1") || url.contains("localhost"))
}

/// Update only the API key inside an existing Claude Code settings file.
///
/// The full integration sync needs the model id; a key rotation must not.
/// This rewrites the key in place when the settings already carry one.
///
/// # Arguments
///
/// * `api_key` — the key the server answers with now.
///
/// # Returns
///
/// `Ok(true)` when the settings carry the new key, `Ok(false)` when no
/// settings file or no key entry exists to update.
///
/// # Errors
///
/// Returns an error when the settings cannot be read or written.
pub fn update_api_key(api_key: &str) -> AppResult<bool> {
    let path = settings_path();
    if !path.exists() {
        return Ok(false);
    }
    let mut data = read_settings(&path)?;
    let Some(env) = data.get_mut("env").and_then(Value::as_object_mut) else {
        return Ok(false);
    };
    if !env.contains_key("ANTHROPIC_API_KEY") {
        return Ok(false);
    }
    backup_settings_announced(&path)?;
    env.insert(
        "ANTHROPIC_API_KEY".to_string(),
        Value::String(api_key.to_string()),
    );
    write_settings(&path, &data)?;
    crate::cli::output::ok("Set ANTHROPIC_API_KEY = <the server key>");
    Ok(true)
}
