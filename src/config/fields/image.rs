// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Image config fields — vision max pixels.

use crate::{
    config::{
        Config,
        fields::{get_number, set_number},
    },
    error::AppResult,
};

pub struct ImageFields;

impl ImageFields {
    /// The keys this group handles.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn keys() -> &'static [&'static str] {
        &["HALOGEN_VISION_MAX_PIXELS"]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_VISION_MAX_PIXELS" => set_number(
                &mut config.halogen_vision_max_pixels,
                path,
                value,
                "HALOGEN_VISION_MAX_PIXELS",
                "u64",
            ),
            _ => Ok(false),
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_VISION_MAX_PIXELS" => get_number(&config.halogen_vision_max_pixels),
            _ => None,
        }
    }
}
