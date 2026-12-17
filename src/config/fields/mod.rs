// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Unified config field handling — each field group provides static methods.

pub mod alias;
pub mod behavior;
pub mod cache;
pub mod context;
pub mod core;
pub mod disk;
pub mod image;
pub mod model;
pub mod network;
pub mod npu;
pub mod policy;
pub mod speed;
pub mod thinking;

use std::path::PathBuf;

use crate::{
    config::Config,
    error::{AppError, AppResult}
};

/// Helper to parse a boolean value.
///
/// # Errors
///
/// Returns an error when the value is not one of the accepted words.
pub fn parse_bool(path: &str, raw: &str, field: &str) -> AppResult<bool> {
    match raw {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(AppError::ConfigInvalid {
            path:   path.to_string(),
            reason: format!("{field} must be 1, true, yes, on, 0, false, no, or off, got: {raw}")
        })
    }
}

/// Helper to parse a numeric value.
///
/// # Errors
///
/// Returns an error when the value cannot be parsed.
pub fn parse_number<T: std::str::FromStr>(
    path: &str,
    raw: &str,
    field: &str,
    expected: &str
) -> AppResult<T> {
    raw.parse::<T>().map_err(|_| AppError::ConfigInvalid {
        path:   path.to_string(),
        reason: format!("{field} must be a {expected}, got: {raw}")
    })
}

/// Helper to set a string field.
#[must_use]
pub fn set_string(field: &mut Option<String>, value: &str) -> bool {
    *field = Some(value.to_string());
    true
}

/// Helper to set a [`PathBuf`] field.
#[must_use]
pub fn set_pathbuf(field: &mut Option<PathBuf>, value: &str) -> bool {
    *field = Some(PathBuf::from(value));
    true
}

/// Helper to set a numeric field.
///
/// # Errors
///
/// Returns an error when the value cannot be parsed.
pub fn set_number<T: std::str::FromStr + 'static>(
    field: &mut Option<T>,
    path: &str,
    raw: &str,
    field_name: &str,
    expected: &str
) -> AppResult<bool> {
    *field = Some(parse_number(path, raw, field_name, expected)?);
    Ok(true)
}

/// Helper to set a boolean field.
///
/// # Errors
///
/// Returns an error when the value is not one of the accepted words.
pub fn set_bool(
    field: &mut Option<bool>,
    path: &str,
    raw: &str,
    field_name: &str
) -> AppResult<bool> {
    *field = Some(parse_bool(path, raw, field_name)?);
    Ok(true)
}

/// Helper to get a string field.
#[must_use]
pub fn get_string(field: &Option<String>) -> Option<String> {
    field.clone()
}

/// Helper to get a [`PathBuf`] field.
#[must_use]
pub fn get_pathbuf(field: &Option<PathBuf>) -> Option<String> {
    field.as_ref().map(|v| v.display().to_string())
}

/// Helper to get a numeric field.
#[must_use]
pub fn get_number<T: ToString>(field: &Option<T>) -> Option<String> {
    field.as_ref().map(ToString::to_string)
}

/// Helper to get a boolean field.
#[must_use]
pub fn get_bool(field: &Option<bool>) -> Option<String> {
    field.as_ref().map(ToString::to_string)
}

/// One group of settings: the keys it owns and how it reads and writes them.
struct Group {
    /// The keys the group owns.
    keys: fn() -> &'static [&'static str],
    /// Writes one key of the group.
    set:  fn(&mut Config, &str, &str, &str) -> AppResult<bool>,
    /// Reads one key of the group.
    get:  fn(&Config, &str) -> Option<String>
}

/// Every group of settings, in the order the settings are read.
///
/// A key belongs to exactly one group; the test over the groups keeps it so.
const GROUPS: [Group; 13] = [
    Group {
        keys: core::CoreFields::keys,
        set:  core::CoreFields::set,
        get:  core::CoreFields::get
    },
    Group {
        keys: behavior::BehaviorFields::keys,
        set:  behavior::BehaviorFields::set,
        get:  behavior::BehaviorFields::get
    },
    Group {
        keys: alias::AliasFields::keys,
        set:  alias::AliasFields::set,
        get:  alias::AliasFields::get
    },
    Group {
        keys: network::NetworkFields::keys,
        set:  network::NetworkFields::set,
        get:  network::NetworkFields::get
    },
    Group {
        keys: model::ModelFields::keys,
        set:  model::ModelFields::set,
        get:  model::ModelFields::get
    },
    Group {
        keys: policy::PolicyFields::keys,
        set:  policy::PolicyFields::set,
        get:  policy::PolicyFields::get
    },
    Group {
        keys: thinking::ThinkingFields::keys,
        set:  thinking::ThinkingFields::set,
        get:  thinking::ThinkingFields::get
    },
    Group {
        keys: image::ImageFields::keys,
        set:  image::ImageFields::set,
        get:  image::ImageFields::get
    },
    Group {
        keys: context::ContextFields::keys,
        set:  context::ContextFields::set,
        get:  context::ContextFields::get
    },
    Group {
        keys: cache::CacheFields::keys,
        set:  cache::CacheFields::set,
        get:  cache::CacheFields::get
    },
    Group {
        keys: speed::SpeedFields::keys,
        set:  speed::SpeedFields::set,
        get:  speed::SpeedFields::get
    },
    Group {
        keys: npu::NpuFields::keys,
        set:  npu::NpuFields::set,
        get:  npu::NpuFields::get
    },
    Group {
        keys: disk::DiskFields::keys,
        set:  disk::DiskFields::set,
        get:  disk::DiskFields::get
    }
];

/// Every setting key the field groups know.
#[must_use]
pub fn all_keys() -> Vec<&'static str> {
    GROUPS
        .iter()
        .flat_map(|group| (group.keys)())
        .copied()
        .collect()
}

/// Try to set a key in all field groups.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
pub fn try_set_all(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    for group in GROUPS {
        if (group.set)(config, key, value, path)? {
            return Ok(true);
        }
    }

    Ok(false)
}

/// Try to get a key from all field groups.
#[must_use]
pub fn try_get_all(config: &Config, key: &str) -> Option<String> {
    GROUPS.iter().find_map(|group| (group.get)(config, key))
}

#[cfg(test)]
mod tests {
    use super::GROUPS;

    #[test]
    fn every_key_has_one_owner() {
        let mut owned: Vec<&str> = Vec::new();
        let mut shared: Vec<&str> = Vec::new();

        for keys in GROUPS.iter().map(|group| (group.keys)()) {
            for key in keys {
                if owned.contains(key) && !shared.contains(key) {
                    shared.push(key);
                }
                owned.push(key);
            }
        }

        assert!(
            shared.is_empty(),
            "keys handled by two groups: {}",
            shared.join(", ")
        );
    }
}
