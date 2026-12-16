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
    integrations::settings::{backup_settings, read_settings, write_settings},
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

/// The known models and their context limits.
///
/// The window comes from the registry, so the client budgets the same window
/// the server serves.
fn known_models() -> Vec<(&'static str, &'static str, u64, u64)> {
    [
        ("qwen", ModelKey::Qwen, "Qwen3.8-Flash-Next (Halogen)"),
        ("inkling", ModelKey::Inkling, "Inkling (Halogen)"),
        ("flint", ModelKey::Flint, "Flint (Halogen)")
    ]
    .into_iter()
    .map(|(id, key, name)| {
        (
            id,
            name,
            ModelRegistry::from_key(key)
                .context
                .unwrap_or(DEFAULT_CONTEXT),
            DEFAULT_OUTPUT
        )
    })
    .collect()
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
    provider.insert(
        "name".to_string(),
        Value::String("Xenon".to_string())
    );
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

/// The display name and the limits of a known model.
fn model_limits(key: &str) -> (String, u64, u64) {
    known_models()
        .into_iter()
        .find(|(known, ..)| *known == key)
        .map_or_else(
            || (format!("{key} (Halogen)"), DEFAULT_CONTEXT, DEFAULT_OUTPUT),
            |(_, name, context, output)| (name.to_string(), context, output)
        )
}

/// Register one model in the provider and make it the active one.
fn register_model(root: &mut Map<String, Value>, models: &mut Map<String, Value>, key: &str) {
    let (name, limit_context, limit_output) = model_limits(key);

    let mut entry = models
        .get(key)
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
    models.insert(key.to_string(), Value::Object(entry));

    root.insert("model".to_string(), Value::String(format!("xenon/{key}")));
}

/// Remove one model from the provider and pick another active model.
fn unregister_model(
    root: &mut Map<String, Value>,
    models: &mut Map<String, Value>,
    key: &str
) -> bool {
    let removed = models.remove(key).is_some();

    let active = format!("xenon/{key}");
    if root.get("model").and_then(|value| value.as_str()) == Some(active.as_str()) {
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
/// * `model` — the model key for a single-model change.
///
/// # Returns
///
/// `Ok(true)` when the configuration changed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn sync_opencode_config(
    config: &Config,
    action: SyncAction,
    model: Option<&str>
) -> AppResult<bool> {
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

    match action {
        SyncAction::Sync => {
            if let Some(key) = model {
                register_model(&mut root, &mut models, key);
                crate::cli::output::ok(&format!("OpenCode now uses xenon/{key}."));
            } else {
                crate::cli::output::ok("The xenon provider is in the OpenCode settings.");
            }
        }
        SyncAction::Remove => {
            let Some(key) = model else {
                return Err(AppError::Generic {
                    message: "Usage: xenon integrations opencode remove <model>".to_string()
                });
            };

            if unregister_model(&mut root, &mut models, key) {
                crate::cli::output::ok(&format!("OpenCode no longer uses xenon/{key}."));
            } else {
                crate::cli::output::info(&format!("xenon/{key} is not in the OpenCode settings."));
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
        let backup = backup_settings(&path)?;
        crate::cli::output::info(&format!("The old settings are in {}.", backup.display()));
    }

    write_settings(&path, &data)?;
    crate::cli::output::info(&format!("The settings are in {}.", path.display()));

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_limits_come_from_the_registry() {
        for (id, key) in [
            ("qwen", ModelKey::Qwen),
            ("inkling", ModelKey::Inkling),
            ("flint", ModelKey::Flint)
        ] {
            let (_, context, output) = model_limits(id);
            assert_eq!(Some(context), ModelRegistry::from_key(key).context);
            assert_eq!(output, DEFAULT_OUTPUT);
        }
    }
}
