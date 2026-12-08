// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! API key prompt during refresh.

use crate::config::Config;
use crate::config::loader::generate_api_key;
use crate::config::loader::rewrite_config_key;
use crate::error::{AppError, AppResult};

/// Prompt for API key if missing.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn prompt_api_key_if_missing(config: &mut Config) -> AppResult<()> {
    use crate::cli::output::{ask_yes_no, info, ok};

    if let Some(key) = config.halogen_api_key.as_ref()
        && !key.is_empty()
    {
        info(&format!(
            "API key already configured: {}",
            crate::cli::output::mask_secret(key)
        ));
        return Ok(());
    }

    info("API key:");
    info("  The server can require an API key on the API port.");
    info("  Clients send it as 'Authorization: Bearer <key>' or 'x-api-key: <key>'.");
    info("  /health stays open; all other routes return 401 without a key.");

    if ask_yes_no("Generate an API key?", true)? {
        let key = generate_api_key()?;
        config.halogen_api_key = Some(key.clone());

        rewrite_config_key(source_path(config)?, "HALOGEN_API_KEY", &key, None)?;

        ok(&format!(
            "API key generated: {}",
            crate::cli::output::mask_secret(&key)
        ));
    } else {
        config.halogen_api_key = Some(String::new());
        rewrite_config_key(source_path(config)?, "HALOGEN_API_KEY", "", None)?;
        info("No API key set. Anyone who can reach the server can use it.");
    }

    Ok(())
}

/// The file the configuration was read from.
///
/// # Errors
///
/// Returns an error when the configuration names no file.
fn source_path(config: &Config) -> AppResult<&std::path::Path> {
    config
        .source_path
        .as_deref()
        .ok_or_else(|| AppError::ConfigInvalid {
            path: "unknown".to_string(),
            reason: "the configuration has no source path".to_string(),
        })
}
