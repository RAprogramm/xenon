// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The engine environment: the configured `HALOGEN_` keys as container
//! environment pairs.

use crate::config::{
    Config,
    fields::{all_keys, try_get_all}
};

const XENON_ONLY_KEYS: [&str; 14] = [
    "HALOGEN_API_KEY",
    "HALOGEN_API_KEY_FILE",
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
