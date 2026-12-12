// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that reads and changes the settings.

use crate::{
    cli::output::{field, field_w, hint, ok, scheme},
    config::{Config, fields, source_path},
    error::{AppError, AppResult}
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
            &fields::try_get_all(config, key).unwrap_or_else(|| "—".to_string())
        );
        field_w(key, &value, 28);
    }

    hint("Next: change one — `hfs config set <KEY> <VALUE>`, one value — `hfs config get <KEY>`");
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
                message: format!("`{key}` names no setting. The keys: `hfs config list`")
            })
        },
        |value| {
            println!("{}", masked(key, &value));
            Ok(())
        }
    )
}

/// Set one setting and write the file back.
///
/// # Errors
///
/// Returns an error when the key is unknown or the value does not fit.
pub fn set(config: &mut Config, key: &str, value: &str) -> AppResult<()> {
    let path = source_path();
    if !fields::try_set_all(config, key, value, &path.display().to_string())? {
        return Err(AppError::Generic {
            message: format!("`{key}` names no setting. The keys: `hfs config list`")
        });
    }
    config.source_path = Some(path);
    crate::setup::writer::write_config(config)?;

    ok(&format!("{key} = {}", masked(key, value)));
    hint("Next: apply it — restart the model: `hfs model restart`");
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
