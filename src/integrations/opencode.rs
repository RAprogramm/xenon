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
    integrations::{
        CLIENT_MODEL_ALIAS,
        settings::{backup_settings_announced, read_settings, write_settings}
    },
    registry::models::ModelKey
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

/// Register the stable alias entry and make it the active model.
///
/// The alias resolves to whichever checkpoint the server loads, so the entry
/// never goes stale across a model switch. Entries the older Xenon wrote
/// under a physical model id go away with it — they name a model the server
/// may not be serving.
fn register_alias(root: &mut Map<String, Value>, models: &mut Map<String, Value>) {
    models.retain(|id, _| id == CLIENT_MODEL_ALIAS);

    let mut entry = models
        .get(CLIENT_MODEL_ALIAS)
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();

    entry.insert(
        "name".to_string(),
        Value::String("Xenon (local server)".to_string())
    );
    entry.insert(
        "limit".to_string(),
        serde_json::json!({
            "context": DEFAULT_CONTEXT,
            "output": DEFAULT_OUTPUT,
        })
    );
    models.insert(CLIENT_MODEL_ALIAS.to_string(), Value::Object(entry));

    root.insert(
        "model".to_string(),
        Value::String(format!("xenon/{CLIENT_MODEL_ALIAS}"))
    );
}

/// Remove one model entry from the provider and keep the alias active.
///
/// The entry the older Xenon wrote under the upstream key goes away with the
/// canonical one.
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

    let active_gone = root
        .get("model")
        .and_then(Value::as_str)
        .is_some_and(|active| {
            active == format!("xenon/{id}") || active == format!("xenon/{legacy}")
        });
    if active_gone {
        root.insert(
            "model".to_string(),
            Value::String(format!("xenon/{CLIENT_MODEL_ALIAS}"))
        );
    }

    removed
}

/// Update the `OpenCode` provider entry.
///
/// # Arguments
///
/// * `config` — the loaded Halogen Flash configuration.
/// * `action` — whether to register the provider or to remove a model.
/// * `model` — the model a removal names; the name resolves to the canonical
///   model key the registry knows. A sync registers the stable alias and the
///   name does not change what it writes.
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
            register_alias(&mut root, &mut models);
            outcome = Some(format!("OpenCode now uses xenon/{CLIENT_MODEL_ALIAS}."));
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
    fn a_sync_registers_the_alias_and_prunes_physical_entries() {
        let mut root = Map::new();
        let mut models = Map::new();
        models.insert("qwen3.8".to_string(), serde_json::json!({"name": "old"}));

        register_alias(&mut root, &mut models);

        assert_eq!(
            root.get("model").and_then(Value::as_str),
            Some(format!("xenon/{CLIENT_MODEL_ALIAS}").as_str())
        );
        assert!(models.contains_key(CLIENT_MODEL_ALIAS));
        assert!(!models.contains_key("qwen3.8"));
    }

    #[test]
    fn a_removal_of_the_active_model_keeps_the_alias_active() {
        let mut root = Map::new();
        let mut models = Map::new();
        models.insert(
            "qwen3.8".to_string(),
            serde_json::json!({"name": "Qwen3.8-Flash-Next (Halogen)"})
        );
        models.insert(
            CLIENT_MODEL_ALIAS.to_string(),
            serde_json::json!({"name": "Xenon (local server)"})
        );
        root.insert(
            "model".to_string(),
            Value::String("xenon/qwen3.8".to_string())
        );

        let removed = unregister_model(&mut root, &mut models, ModelKey::Qwen);

        assert!(removed);
        assert!(!models.contains_key("qwen3.8"));
        assert_eq!(
            root.get("model").and_then(Value::as_str),
            Some(format!("xenon/{CLIENT_MODEL_ALIAS}").as_str())
        );
    }
}
