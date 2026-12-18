// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Speed config fields — concurrency mode, matmul tuning, composable context.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string},
    },
    error::AppResult,
};

pub struct SpeedFields;

impl SpeedFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_CONC_MODE",
            "HALOGEN_MATMUL_TUNING_FILE",
            "HALOGEN_COMPOSABLE_CONTEXT",
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES",
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_CONC_MODE" => Ok(set_string(&mut config.halogen_conc_mode, value)),
            "HALOGEN_MATMUL_TUNING_FILE" => {
                Ok(set_string(&mut config.halogen_matmul_tuning_file, value))
            }
            "HALOGEN_COMPOSABLE_CONTEXT" => set_bool(
                &mut config.halogen_composable_context,
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT",
            ),
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" => set_number(
                &mut config.halogen_composable_context_floor,
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
                "u64",
            ),
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES" => set_number(
                &mut config.halogen_composable_context_bytes,
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT_BYTES",
                "u64",
            ),
            _ => Ok(false),
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_CONC_MODE" => get_string(&config.halogen_conc_mode),
            "HALOGEN_MATMUL_TUNING_FILE" => get_string(&config.halogen_matmul_tuning_file),
            "HALOGEN_COMPOSABLE_CONTEXT" => get_bool(&config.halogen_composable_context),
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" => {
                get_number(&config.halogen_composable_context_floor)
            }
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES" => {
                get_number(&config.halogen_composable_context_bytes)
            }
            _ => None,
        }
    }
}
