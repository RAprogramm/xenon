// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Disk config fields — cache dir, cache disk GiB, cache prune, record dir,
//! record GiB, record days, record text, record APIs.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string},
    },
    error::AppResult,
};

pub struct DiskFields;

impl DiskFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_CACHE_DIR",
            "HALOGEN_CACHE_DISK_GIB",
            "HALOGEN_CACHE_PRUNE_OLD",
            "HALOGEN_RECORD_DIR",
            "HALOGEN_RECORD_GIB",
            "HALOGEN_RECORD_DAYS",
            "HALOGEN_RECORD_TEXT",
            "HALOGEN_RECORD_APIS",
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_CACHE_DIR" => Ok(set_string(&mut config.halogen_cache_dir, value)),
            "HALOGEN_CACHE_DISK_GIB" => set_number(
                &mut config.halogen_cache_disk_gib,
                path,
                value,
                "HALOGEN_CACHE_DISK_GIB",
                "u64",
            ),
            "HALOGEN_CACHE_PRUNE_OLD" => set_bool(
                &mut config.halogen_cache_prune_old,
                path,
                value,
                "HALOGEN_CACHE_PRUNE_OLD",
            ),
            "HALOGEN_RECORD_DIR" => Ok(set_string(&mut config.halogen_record_dir, value)),
            "HALOGEN_RECORD_GIB" => set_number(
                &mut config.halogen_record_gib,
                path,
                value,
                "HALOGEN_RECORD_GIB",
                "u64",
            ),
            "HALOGEN_RECORD_DAYS" => set_number(
                &mut config.halogen_record_days,
                path,
                value,
                "HALOGEN_RECORD_DAYS",
                "u64",
            ),
            "HALOGEN_RECORD_TEXT" => Ok(set_string(&mut config.halogen_record_text, value)),
            "HALOGEN_RECORD_APIS" => Ok(set_string(&mut config.halogen_record_apis, value)),
            _ => Ok(false),
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_CACHE_DIR" => get_string(&config.halogen_cache_dir),
            "HALOGEN_CACHE_DISK_GIB" => get_number(&config.halogen_cache_disk_gib),
            "HALOGEN_CACHE_PRUNE_OLD" => get_bool(&config.halogen_cache_prune_old),
            "HALOGEN_RECORD_DIR" => get_string(&config.halogen_record_dir),
            "HALOGEN_RECORD_GIB" => get_number(&config.halogen_record_gib),
            "HALOGEN_RECORD_DAYS" => get_number(&config.halogen_record_days),
            "HALOGEN_RECORD_TEXT" => get_string(&config.halogen_record_text),
            "HALOGEN_RECORD_APIS" => get_string(&config.halogen_record_apis),
            _ => None,
        }
    }
}
