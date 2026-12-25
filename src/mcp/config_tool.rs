// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The `config` tool's answers: every setting, one setting, and a write
//! that lands in the settings file.

use crate::{
    cli::handlers::config::apply_set,
    config::{Config, fields, source_path}
};

/// Every setting with its value, the secrets masked.
#[must_use]
pub(super) fn list(config: &Config) -> String {
    fields::all_keys()
        .iter()
        .map(|key| {
            let value = fields::try_get_all(config, key).unwrap_or_else(|| "—".to_string());
            format!(
                "{key} = {}",
                crate::cli::handlers::config::masked(key, &value)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The value of one setting, the secret masked.
#[must_use]
pub(super) fn get(config: &Config, key: Option<&str>) -> String {
    let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) else {
        return "get needs a key — name the setting; list shows every key.".to_string();
    };
    let key = key.to_ascii_uppercase();
    let Some(value) = fields::try_get_all(config, &key) else {
        return if fields::known(&key) {
            format!("{key} is not written — Halogen Flash picks its own.")
        } else {
            format!("`{key}` names no setting — list shows every key.")
        };
    };
    format!(
        "{key} = {}",
        crate::cli::handlers::config::masked(&key, &value)
    )
}

/// Write one setting into the settings file, preserving the rest.
///
/// A refused key or a failed write answers as text, so the tool never
/// fails the call for the model.
pub(super) async fn set(config: &Config, key: Option<&str>, value: Option<&str>) -> String {
    let (Some(key), Some(value)) = (key.map(str::trim).filter(|key| !key.is_empty()), value)
    else {
        return "set needs a key and a value — list shows every key.".to_string();
    };
    let key = key.to_ascii_uppercase();
    let previous = fields::try_get_all(config, &key);
    let mut config = config.clone();
    if let Err(error) = apply_set(&mut config, &key, value, &source_path()).await {
        return format!("the setting was refused: {error}");
    }
    let mut answer = format!(
        "{} = {} — the file is written; the setting applies on the next start, or restart the \
         model to apply it now.",
        key,
        crate::cli::handlers::config::masked(&key, value)
    );
    if let Some(warning) = fields::answer_change_warning(&key, previous.as_deref(), value) {
        answer.push(' ');
        answer.push_str(&warning);
    }
    answer
}
