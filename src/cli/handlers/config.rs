// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that reads and changes the settings.

use crate::{
    cli::output::{field, field_w, hint, info, ok, scheme, warn},
    config::{Config, fields, source_path},
    error::{AppError, AppResult},
};

/// The keys whose values print masked.
const SECRET_MARKERS: &[&str] = &["API_KEY", "TOKEN", "SECRET"];

/// Show the file the settings live in.
pub fn path() {
    println!("{}", source_path().display());
}

/// List the settings with their values.
///
/// # Errors
///
/// Returns an error when the configuration cannot be read.
pub fn list(config: &Config) -> AppResult<()> {
    let colors = scheme();

    println!(
        "{}",
        colors.colorize("bold", "Settings — the file they live in")
    );
    field("File", &source_path().display().to_string());
    println!();

    for key in fields::all_keys() {
        let value = masked(
            key,
            &fields::try_get_all(config, key).unwrap_or_else(|| "—".to_string()),
        );
        field_w(key, &value, 28);
    }

    hint(
        "Next: change one — `xenon config set <KEY> <VALUE>`, one value — `xenon config get <KEY>`",
    );
    Ok(())
}

/// Show one setting.
///
/// # Errors
///
/// Returns an error when the key is unknown.
pub fn get(config: &Config, key: &str) -> AppResult<()> {
    fields::try_get_all(config, key).map_or_else(
        || {
            Err(AppError::Generic {
                message: format!("`{key}` names no setting. The keys: `xenon config list`"),
            })
        },
        |value| {
            println!("{}", masked(key, &value));
            Ok(())
        },
    )
}

/// Set one setting and write the file back.
///
/// # Errors
///
/// Returns an error when the key is unknown or the value does not fit.
pub async fn set(config: &mut Config, key: &str, value: &str) -> AppResult<()> {
    let path = source_path();
    if !fields::try_set_all(config, key, value, &path.display().to_string())? {
        return Err(AppError::Generic {
            message: format!("`{key}` names no setting. The keys: `xenon config list`"),
        });
    }
    config.source_path = Some(path);
    crate::setup::writer::write_config(config)?;

    if key == "HALOGEN_START_AT_BOOT" {
        reconcile_boot(config).await;
    }

    ok(&format!("{key} = {}", masked(key, value)));
    hint("Next: apply it — restart the model: `xenon model restart`");
    Ok(())
}

/// Bring the boot unit in line with the setting.
///
/// # Arguments
///
/// * `config` — the configuration that holds the setting.
async fn reconcile_boot(config: &Config) {
    let result = if config.halogen_start_at_boot.unwrap_or(false) {
        crate::npu::autostart_enable(config).await
    } else {
        crate::npu::autostart_disable().await
    };

    if let Err(error) = result {
        warn(&format!(
            "The setting is saved but the boot unit did not change: {error}"
        ));
    }
}

/// Generate a new API key, write it everywhere, and restart the server.
///
/// # Errors
///
/// Returns an error when the new key cannot be written to the settings file.
pub async fn rotate_key(config: &mut Config) -> AppResult<()> {
    info("The server reads the API key when it starts. Rotating it restarts the server.");
    let key = crate::config::loader::generate_api_key()?;
    let path = source_path();
    let backup = crate::config::loader::rewrite_config_key(&path, "HALOGEN_API_KEY", &key, None)?;
    config.halogen_api_key = Some(key.clone());
    ok(&format!("New API key: {}", masked("HALOGEN_API_KEY", &key)));
    info(&format!(
        "The key is in {}. xenon backed up the old file to {}.",
        path.display(),
        backup.display()
    ));

    let repo_root = crate::integrations::install::recorded_repo_root();
    if crate::integrations::claude::settings_point_at_server() {
        let synced =
            match crate::integrations::claude::write_claude_config(config, repo_root.as_deref()) {
                Ok(_) => true,
                Err(_) => crate::integrations::claude::update_api_key(&key).unwrap_or(false),
            };
        if !synced {
            warn("xenon could not update Claude Code settings. Run `xenon integrations claude`.");
        }
    }

    match crate::integrations::shell_env::write_api_key(&key) {
        Ok(Some(file)) => ok(&format!(
            "The key is in {} — new shells pick it up.",
            file.display()
        )),
        Ok(None) => {
            info("This shell has no startup file xenon knows. Set HALOGEN_API_KEY in it by hand.");
        }
        Err(e) => warn(&format!(
            "xenon could not write the shell startup file: {e}"
        )),
    }

    match crate::cli::handlers::models::restart(config).await {
        Ok(()) => ok("The server is back and answers with the new key."),
        Err(e) => {
            warn(&format!("The restart failed: {e}"));
            hint("Start the model when ready: `xenon model use`");
        }
    }
    Ok(())
}

/// Mask the secrets so a list never prints them.
fn masked(key: &str, value: &str) -> String {
    if SECRET_MARKERS.iter().any(|marker| key.contains(marker)) && !value.is_empty() {
        return crate::cli::output::mask_secret(value);
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_masked_hides_secrets_only() {
        assert_eq!(masked("HALOGEN_API_KEY", "secret-value"), "secr...alue");
        assert_eq!(masked("HALOGEN_API_KEY", ""), "");
        assert_eq!(masked("HALOGEN_MODEL_ID", "visible-value"), "visible-value");
        assert_eq!(masked("HALOGEN_API_KEY", "short"), "*****");
    }
}
