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

/// Keys that belong to xenon itself and never reach the container.
const XENON_ONLY_KEYS: [&str; 12] = [
    "HALOGEN_AUTOLOAD_MODEL",
    "HALOGEN_EXTRA_ENV",
    "HALOGEN_FLINT_IMAGE",
    "HALOGEN_IMAGE",
    "HALOGEN_INKLING_IMAGE",
    "HALOGEN_NOTIFY",
    "HALOGEN_NPU_DEC_ENTRIES",
    "HALOGEN_NPU_DEC_RESUME",
    "HALOGEN_NPU_DEVICE",
    "HALOGEN_QWEN_HF_URL",
    "HALOGEN_RECORD_APIS",
    "HALOGEN_START_AT_BOOT"
];

/// Keys whose value names a host path the container cannot see without a
/// volume mount; they stay out of the container env until xenon mounts them.
const HOST_PATH_KEYS: [&str; 3] = [
    "HALOGEN_CACHE_DIR",
    "HALOGEN_RECORD_DIR",
    "HALOGEN_CHAT_TEMPLATE"
];

/// Keys the engine reads as a path or `1`, where `0` is not a value it
/// defines; a false boolean stays unset instead of becoming one.
const SKIP_FALSE_KEYS: [&str; 1] = ["HALOGEN_VISION_TOWER"];

/// Every configured engine flag as a container environment pair.
///
/// Xenon-only keys, host-path keys, and empty values stay out. Boolean
/// values normalize to `1` and `0`, the way the engine reads them.
#[must_use]
pub fn engine_env(config: &Config) -> Vec<(String, String)> {
    all_keys()
        .into_iter()
        .filter(|key| key.starts_with("HALOGEN_"))
        .filter(|key| !XENON_ONLY_KEYS.contains(key))
        .filter(|key| !HOST_PATH_KEYS.contains(key))
        .filter_map(|key| try_get_all(config, key).map(|value| (key, value)))
        .filter(|(_, value)| !value.is_empty())
        .filter(|(key, value)| !(value == "false" && SKIP_FALSE_KEYS.contains(key)))
        .map(|(key, value)| {
            let value = match value.as_str() {
                "true" => "1".to_string(),
                "false" => "0".to_string(),
                other => other.to_string()
            };
            (key.to_string(), value)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Config, GROUPS, engine_env};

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

    fn has(env: &[(String, String)], key: &str) -> bool {
        env.iter().any(|(k, _)| k == key)
    }

    #[test]
    fn a_configured_flag_reaches_the_container_env() {
        let config = Config {
            halogen_max_tok: Some(16384),
            ..Config::default()
        };
        assert!(
            engine_env(&config).contains(&("HALOGEN_MAX_TOK".to_string(), "16384".to_string()))
        );
    }

    #[test]
    fn booleans_normalize_to_engine_digits() {
        let config = Config {
            halogen_cache_lead: Some(true),
            halogen_cache_snap3: Some(false),
            halogen_enable_thinking: Some(false),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(env.contains(&("HALOGEN_CACHE_LEAD".to_string(), "1".to_string())));
        assert!(env.contains(&("HALOGEN_CACHE_SNAP3".to_string(), "0".to_string())));
        assert!(env.contains(&("HALOGEN_ENABLE_THINKING".to_string(), "0".to_string())));
    }

    #[test]
    fn xenon_only_keys_stay_out() {
        let config = Config {
            halogen_image: Some("ghcr.io/example:1".to_string()),
            halogen_notify: Some(false),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "HALOGEN_IMAGE"));
        assert!(!has(&env, "HALOGEN_NOTIFY"));
    }

    #[test]
    fn host_path_keys_wait_for_mount_support() {
        let config = Config {
            halogen_cache_dir: Some("/cache".to_string()),
            halogen_record_dir: Some("/records".to_string()),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "HALOGEN_CACHE_DIR"));
        assert!(!has(&env, "HALOGEN_RECORD_DIR"));
    }

    #[test]
    fn empty_and_unset_values_stay_out() {
        let config = Config {
            halogen_api_key: Some(String::new()),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "HALOGEN_API_KEY"));
        assert!(!has(&env, "HALOGEN_MAX_TOK"));
    }

    #[test]
    fn a_false_vision_tower_stays_unset() {
        let config = Config {
            halogen_vision_tower: Some(false),
            ..Config::default()
        };
        assert!(!has(&engine_env(&config), "HALOGEN_VISION_TOWER"));
    }

    #[test]
    fn non_engine_keys_stay_out() {
        let config = Config {
            port: Some(9000),
            bind_host: Some("0.0.0.0".to_string()),
            ..Config::default()
        };
        let env = engine_env(&config);
        assert!(!has(&env, "PORT"));
        assert!(!has(&env, "BIND_HOST"));
    }
}
