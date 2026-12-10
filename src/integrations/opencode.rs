// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! `OpenCode` configuration — register the local server as a provider.
//!
//! The provider is written under the `hfs` key, and the installed models are
//! listed under it. Unrelated provider and model entries stay untouched.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::{
    config::Config,
    error::{AppError, AppResult}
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

/// The known models and their context limits.
fn known_models() -> Vec<(&'static str, &'static str, u64, u64)> {
    vec![
        ("qwen", "Qwen3.8-Flash-Next (Halogen)", 262_144, 32_768),
        ("inkling", "Inkling (Halogen)", 524_288, 32_768),
        ("flint", "Flint (Halogen)", 131_072, 32_768),
    ]
}

/// Read the `OpenCode` configuration, or an empty document when it does not
/// exist.
fn read_settings(path: &Path) -> AppResult<Value> {
    if !path.exists() {
        return Ok(Value::Object(Map::new()));
    }

    let content = std::fs::read_to_string(path)?;
    serde_json::from_str(&content).map_err(|error| AppError::Generic {
        message: format!("cannot read {}: {error}", path.display())
    })
}

/// Write the `OpenCode` configuration atomically with private permissions.
fn write_settings(path: &Path, data: &Value) -> AppResult<()> {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(directory)?;

    let temporary = path.with_extension("tmp");
    let content = serde_json::to_string_pretty(data).map_err(|error| AppError::Generic {
        message: format!("cannot serialize OpenCode configuration: {error}")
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

/// Copy the `OpenCode` configuration to a private backup.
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
        Value::String("Halogen Flash".to_string())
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
            || (format!("{key} (Halogen)"), 262_144, 32_768),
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

    root.insert("model".to_string(), Value::String(format!("hfs/{key}")));
}

/// Remove one model from the provider and pick another active model.
fn unregister_model(
    root: &mut Map<String, Value>,
    models: &mut Map<String, Value>,
    key: &str
) -> bool {
    let removed = models.remove(key).is_some();

    let active = format!("hfs/{key}");
    if root.get("model").and_then(|value| value.as_str()) == Some(active.as_str()) {
        let next = models.keys().next().cloned();
        match next {
            Some(next) => {
                root.insert("model".to_string(), Value::String(format!("hfs/{next}")));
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
            message: "Halogen Flash is not configured yet. Run `hfs init` first.".to_string()
        });
    }

    let base_url = format!("http://{}:{port}/v1", config.client_host());
    let api_key = config.get_string("HALOGEN_API_KEY", "HALOGEN_API_KEY", "");

    let data = read_settings(&path)?;
    let mut root = data.as_object().cloned().ok_or_else(|| AppError::Generic {
        message: format!("{} is not a JSON object.", path.display())
    })?;

    root.insert(
        "$schema".to_string(),
        Value::String("https://opencode.ai/config.json".to_string())
    );

    let mut providers = root
        .remove("providers")
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();

    let mut provider = providers
        .remove("hfs")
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

    let changed = match action {
        SyncAction::Sync => model.map_or_else(
            || {
                crate::cli::output::ok("The hfs provider is in the OpenCode settings.");
                false
            },
            |key| {
                register_model(&mut root, &mut models, key);
                crate::cli::output::ok(&format!("OpenCode now uses hfs/{key}."));
                true
            }
        ),
        SyncAction::Remove => {
            let Some(key) = model else {
                return Err(AppError::Generic {
                    message: "Usage: hfs integrations opencode remove <model>".to_string()
                });
            };

            let changed = unregister_model(&mut root, &mut models, key);
            crate::cli::output::ok(&format!("OpenCode no longer uses hfs/{key}."));
            changed
        }
    };

    provider.insert("models".to_string(), Value::Object(models));
    providers.insert("hfs".to_string(), Value::Object(provider));
    root.insert("providers".to_string(), Value::Object(providers));

    if changed && path.exists() {
        let backup = backup_settings(&path)?;
        crate::cli::output::info(&format!("The old settings are in {}.", backup.display()));
    }

    let data = Value::Object(root);
    write_settings(&path, &data)?;
    crate::cli::output::info(&format!("The settings are in {}.", path.display()));

    Ok(changed)
}
