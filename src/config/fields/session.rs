// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Session config fields — kept conversation states, fork limits and mapping.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string}
    },
    error::AppResult
};

pub struct SessionFields;

impl SessionFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_FORK",
            "HALOGEN_FORK_HANDLES",
            "HALOGEN_FORK_TTL_S",
            "HALOGEN_FORK_GIB",
            "HALOGEN_FORK_MAP"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_FORK" => set_bool(&mut config.halogen_fork, path, value, "HALOGEN_FORK"),
            "HALOGEN_FORK_HANDLES" => set_number(
                &mut config.halogen_fork_handles,
                path,
                value,
                "HALOGEN_FORK_HANDLES",
                "u32"
            ),
            "HALOGEN_FORK_TTL_S" => set_number(
                &mut config.halogen_fork_ttl_s,
                path,
                value,
                "HALOGEN_FORK_TTL_S",
                "u64"
            ),
            "HALOGEN_FORK_GIB" => set_number(
                &mut config.halogen_fork_gib,
                path,
                value,
                "HALOGEN_FORK_GIB",
                "u64"
            ),
            "HALOGEN_FORK_MAP" => Ok(set_string(&mut config.halogen_fork_map, value)),
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_FORK" => get_bool(&config.halogen_fork),
            "HALOGEN_FORK_HANDLES" => get_number(&config.halogen_fork_handles),
            "HALOGEN_FORK_TTL_S" => get_number(&config.halogen_fork_ttl_s),
            "HALOGEN_FORK_GIB" => get_number(&config.halogen_fork_gib),
            "HALOGEN_FORK_MAP" => get_string(&config.halogen_fork_map),
            _ => None
        }
    }
}
