// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Machine behaviour fields — autoload the model, start the server at boot,
//! and the desktop notices.

use crate::{
    config::{
        Config,
        fields::{get_bool, set_bool},
    },
    error::AppResult,
};

pub struct BehaviorFields;

impl BehaviorFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_AUTOLOAD_MODEL",
            "HALOGEN_START_AT_BOOT",
            "HALOGEN_NOTIFY",
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_AUTOLOAD_MODEL" => set_bool(
                &mut config.halogen_autoload_model,
                path,
                value,
                "HALOGEN_AUTOLOAD_MODEL",
            ),
            "HALOGEN_START_AT_BOOT" => set_bool(
                &mut config.halogen_start_at_boot,
                path,
                value,
                "HALOGEN_START_AT_BOOT",
            ),
            "HALOGEN_NOTIFY" => {
                set_bool(&mut config.halogen_notify, path, value, "HALOGEN_NOTIFY")
            }
            _ => Ok(false),
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_AUTOLOAD_MODEL" => get_bool(&config.halogen_autoload_model),
            "HALOGEN_START_AT_BOOT" => get_bool(&config.halogen_start_at_boot),
            "HALOGEN_NOTIFY" => get_bool(&config.halogen_notify),
            _ => None,
        }
    }
}
