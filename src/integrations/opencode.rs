// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! `OpenCode` configuration — register the local server as a provider.
//!
//! The provider is written under the `xenon` key, and the installed models are
//! listed under it. Unrelated provider and model entries stay untouched.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::{
    config::Config,
    error::{AppError, AppResult},
    integrations::settings::{backup_settings_announced, read_settings, write_settings},
    registry::models::{ModelKey, ModelRegistry}
};

/// The settings file `OpenCode` reads.
fn settings_path() -> PathBuf {
    if let Ok(custom) = std::env::var("OPENCODE_CONFIG") {
        return PathBuf::from(custom);
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("opencode")
        .join("opencode.json")
}

/// The window a model gets when nothing names one for it.
const DEFAULT_CONTEXT: u64 = 262_144;

/// The output window a model gets when nothing names one for it.
const DEFAULT_OUTPUT: u64 = 32_768;

/// The display name and the limits of a known model.
///
/// The window comes from the registry, so the client budgets the same window
/// the server serves.
fn model_limits(key: ModelKey) -> (String, u64, u64) {
    (
        format!("{} (Halogen)", key.label()),
        ModelRegistry::from_key(key)
            .context
            .unwrap_or(DEFAULT_CONTEXT),
        DEFAULT_OUTPUT
    )
}

/// What the command should do with the provider entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncAction {
    /// Register the provider and, optionally, one model.
    Sync,
    /// Remove one model from the provider.
    Remove
}

/// The provider skeleton with the name, the package, and the server address.
fn provider_skeleton(base_url: &str) -> Map<String, Value> {
    let mut provider = Map::new();
    provider.insert("name".to_string(), Value::String("Xenon".to_string()));
    provider.insert(
        "package".to_string(),
        Value::String("@opencode/ai/providers/openai-compatible".to_string())
    );

    let mut settings = Map::new();
    settings.insert("baseURL".to_string(), Value::String(base_url.to_string()));
    provider.insert("settings".to_string(), Value::Object(settings));

    provider
}

/// The environment variable that holds the API key.
const API_KEY_ENV: &str = "HALOGEN_API_KEY";

/// The authorization header and the environment list of the provider.
fn provider_credentials(provider: &mut Map<String, Value>, api_key: &str) {
    let mut headers = provider
        .remove("headers")
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();

    if api_key.is_empty() {
        headers.remove("Authorization");
    } else {
        headers.insert(
            "Authorization".to_string(),
            Value::String(format!("Bearer {{env:{API_KEY_ENV}}}"))
        );
    }

    if headers.is_empty() {
        provider.remove("headers");
    } else {
        provider.insert("headers".to_string(), Value::Object(headers));
    }

    if api_key.is_empty() {
        provider.remove("env");
    } else {
        provider.insert(
            "env".to_string(),
            Value::Array(vec![Value::String(API_KEY_ENV.to_string())])
        );
    }
}

/// Register one model in the provider and make it the active one.
///
/// The entry the older Xenon wrote under the upstream key goes away with the
/// canonical one, so the settings never hold two entries of one model.
fn register_model(root: &mut Map<String, Value>, models: &mut Map<String, Value>, key: ModelKey) {
    let (name, limit_context, limit_output) = model_limits(key);
    let id = key.as_str();

    let legacy = key.upstream_key();
    if legacy != id {
        models.remove(legacy);
    }

    let mut entry = models
        .get(id)
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();

    entry.insert("name".to_string(), Value::String(name));
    entry.insert(
        "limit".to_string(),
        serde_json::json!({
            "context": limit_context,
            "output": limit_output,
        })
    );
    models.insert(id.to_string(), Value::Object(entry));

    root.insert("model".to_string(), Value::String(format!("xenon/{id}")));
}

/// Remove one model from the provider and pick another active model.
///
/// The legacy entry of the model goes away with the canonical one.
fn unregister_model(
    root: &mut Map<String, Value>,
    models: &mut Map<String, Value>,
    key: ModelKey
) -> bool {
    let id = key.as_str();
    let legacy = key.upstream_key();

    let mut removed = models.remove(id).is_some();
    if legacy != id {
        removed |= models.remove(legacy).is_some();
    }

    let Some(active) = root.get("model").and_then(Value::as_str) else {
        return removed;
    };
    let active_is = |candidate: &str| active == format!("xenon/{candidate}");
    if active_is(id) || (legacy != id && active_is(legacy)) {
        let next = models.keys().next().cloned();
        match next {
            Some(next) => {
                root.insert("model".to_string(), Value::String(format!("xenon/{next}")));
            }
            None => {
                root.remove("model");
            }
        }
    }

    removed
}

/// Update the `OpenCode` provider entry.
///
/// # Arguments
///
/// * `config` — the loaded Halogen Flash configuration.
/// * `action` — whether to register the provider or to remove a model.
/// * `model` — the model for a single-model change; the name resolves to the
///   canonical model key the registry knows.
///
/// # Returns
///
/// `Ok(true)` when the configuration changed.
///
/// # Errors
///
/// Returns an error when the model names no registry entry or the operation
/// fails.
pub fn sync_opencode_config(
    config: &Config,
    action: SyncAction,
    model: Option<&str>
) -> AppResult<bool> {
    let key = model.map(str::parse::<ModelKey>).transpose()?;

    let path = settings_path();

    let port = config.get::<u16>("PORT", "PORT", 0);
    if port == 0 {
        return Err(AppError::Generic {
            message: "Xenon is not configured yet. Run `xenon init` first.".to_string()
        });
    }

    let base_url = format!("http://{}:{port}/v1", config.client_host());
    let api_key = config.get_string("HALOGEN_API_KEY", "HALOGEN_API_KEY", "");

    let data = read_settings(&path)?;
    let mut root = data.as_object().cloned().ok_or_else(|| AppError::Generic {
        message: format!("{} is not a JSON object.", path.display())
    })?;
    let before = data;

    root.insert(
        "$schema".to_string(),
        Value::String("https://opencode.ai/config.json".to_string())
    );

    let mut providers = root
        .remove("providers")
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();

    let mut provider = providers
        .remove("xenon")
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();

    for (key, value) in provider_skeleton(&base_url) {
        provider.insert(key, value);
    }

    provider_credentials(&mut provider, &api_key);

    let mut models = provider
        .remove("models")
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();

    let mut outcome: Option<String> = None;
    match action {
        SyncAction::Sync => {
            if let Some(key) = key {
                register_model(&mut root, &mut models, key);
                outcome = Some(format!("OpenCode now uses xenon/{}.", key.as_str()));
            } else {
                outcome = Some("The xenon provider is in the OpenCode settings.".to_string());
            }
        }
        SyncAction::Remove => {
            let Some(remove_key) = key else {
                return Err(AppError::Generic {
                    message: "Usage: xenon integrations opencode remove <model>".to_string()
                });
            };

            if unregister_model(&mut root, &mut models, remove_key) {
                outcome = Some(format!(
                    "OpenCode no longer uses xenon/{}.",
                    remove_key.as_str()
                ));
            } else {
                crate::cli::output::info(&format!(
                    "xenon/{} is not in the OpenCode settings.",
                    remove_key.as_str()
                ));
            }
        }
    }

    provider.insert("models".to_string(), Value::Object(models));
    providers.insert("xenon".to_string(), Value::Object(provider));
    root.insert("providers".to_string(), Value::Object(providers));

    let data = Value::Object(root);
    if data == before {
        crate::cli::output::info(&format!("{} needs no change.", path.display()));
        return Ok(false);
    }

    if path.exists() {
        backup_settings_announced(&path)?;
    }

    write_settings(&path, &data)?;

    if let Some(message) = outcome {
        crate::cli::output::ok(&message);
    }
    crate::cli::output::info(&format!("The settings are in {}.", path.display()));

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_limits_come_from_the_registry() {
        for key in crate::registry::MODEL_KEYS {
            let (name, context, output) = model_limits(*key);
            assert_eq!(name, format!("{} (Halogen)", key.label()));
            assert_eq!(Some(context), ModelRegistry::from_key(*key).context);
            assert_eq!(output, DEFAULT_OUTPUT);
        }
    }
}
