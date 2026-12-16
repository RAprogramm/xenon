// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Alias config fields — shorthand keys used in config.env.

use crate::{
    config::{
        Config,
        fields::{get_number, get_pathbuf, get_string, set_number, set_pathbuf, set_string},
    },
    error::AppResult,
};

pub struct AliasFields;

impl AliasFields {
    /// The keys this group handles.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn keys() -> &'static [&'static str] {
        &["BIND_HOST", "PORT", "MODELS_DIR"]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "BIND_HOST" => Ok(set_string(&mut config.bind_host, value)),
            "PORT" => set_number(&mut config.port, path, value, "PORT", "u16"),
            "MODELS_DIR" => Ok(set_pathbuf(&mut config.models_dir, value)),
            _ => Ok(false),
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "BIND_HOST" => get_string(&config.bind_host),
            "PORT" => get_number(&config.port),
            "MODELS_DIR" => get_pathbuf(&config.models_dir),
            _ => None,
        }
    }
}
