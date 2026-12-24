// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The environment the container runs with: the settings that reach the
//! engine, kept apart from the specification that assembles them.

use crate::{
    config::{Config, fields::engine_env},
    registry::npu::npu_dir
};

/// The value as a trimmed string, when it carries anything.
pub fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Split a `KEY=value` list into pairs, quotes keeping spaces inside a value.
///
/// A pair without `=` is skipped: the setting would not reach the engine as
/// an environment entry anyway. Quotes around a key are read as part of the
/// key only when they wrap the whole name.
///
/// # Arguments
///
/// * `extra` — the raw `HALOGEN_EXTRA_ENV` setting.
///
/// # Returns
///
/// The pairs in the order the setting names them.
///
/// # Examples
///
/// ```
/// use xenon::registry::container::parse_extra_env;
///
/// let pairs = parse_extra_env("A=1 B=\"two words\" C='x=y'");
/// assert_eq!(pairs.len(), 3);
/// assert_eq!(pairs[1], ("B".to_string(), "two words".to_string()));
/// ```
#[must_use]
pub fn parse_extra_env(extra: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut rest = extra;
    let mut token = String::new();
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return pairs;
        }
        token.clear();
        let mut quote = None;
        let mut ended_on_space = false;
        for (index, character) in rest.char_indices() {
            if let Some(mark) = quote {
                if character == mark {
                    quote = None;
                    continue;
                }
                token.push(character);
            } else if character == '"' || character == '\'' {
                quote = Some(character);
            } else if character.is_whitespace() {
                rest = &rest[index..];
                ended_on_space = true;
                break;
            } else {
                token.push(character);
            }
        }
        if let Some((key, value)) = token.split_once('=') {
            pairs.push((key.to_string(), value.to_string()));
        }
        if !ended_on_space {
            return pairs;
        }
    }
}

/// The environment the main model runs with.
pub(super) fn main_model_env(config: &Config, kv8: bool) -> Vec<(String, String)> {
    let mut env = vec![
        (
            "HALOGEN_DOWNLOAD".to_string(),
            crate::weights::HF_REPO_ID.to_string()
        ),
        (
            "HALOGEN_KV_SLOTS".to_string(),
            config
                .resolved_value::<u32>("HALOGEN_KV_SLOTS", "HALOGEN_KV_SLOTS", 4)
                .to_string()
        ),
    ];
    if kv8 {
        env.push(("HALOGEN_KV8".to_string(), "1".to_string()));
    }
    if let Some(value) = config.halogen_kv_pool_positions {
        env.push(("HALOGEN_KV_POOL_POSITIONS".to_string(), value.to_string()));
    }
    if let Some(value) = config.halogen_ctx {
        env.push(("HALOGEN_CTX".to_string(), value.to_string()));
    }
    if let Some(value) = &config.halogen_model_id {
        env.push(("HALOGEN_MODEL_ID".to_string(), value.clone()));
    }
    if let Some(value) = &config.halogen_checkpoint {
        env.push(("HALOGEN_CHECKPOINT".to_string(), value.clone()));
    }
    if config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false) {
        env.push(("HALOGEN_VISION_TOWER".to_string(), "1".to_string()));
    }
    if let Some(value) = &config.halogen_reasoning_effort {
        env.push(("HALOGEN_REASONING_EFFORT".to_string(), value.clone()));
    }
    if config.halogen_composable_context == Some(true) {
        env.push(("HALOGEN_COMPOSABLE_CONTEXT".to_string(), "1".to_string()));
        if let Some(value) = config.halogen_composable_context_floor {
            env.push((
                "HALOGEN_COMPOSABLE_CONTEXT_FLOOR".to_string(),
                value.to_string()
            ));
        }
        if let Some(value) = config.halogen_composable_context_bytes {
            env.push((
                "HALOGEN_COMPOSABLE_CONTEXT_BYTES".to_string(),
                value.to_string()
            ));
        }
    }
    if let Some(value) = &config.hf_token {
        env.push(("HF_TOKEN".to_string(), value.clone()));
    }
    push_common_env(&mut env, config);
    env
}

/// Push every configured engine flag the environment does not hold yet.
pub(super) fn push_configured_env(env: &mut Vec<(String, String)>, config: &Config) {
    for (key, value) in engine_env(config) {
        if !env.iter().any(|(existing, _)| existing == &key) {
            env.push((key, value));
        }
    }
}

/// Push the extra env to the environment vector.
///
/// The API key never travels here: it reaches the container as a podman
/// secret or a bound key file, never as an environment value that `ps`
/// and `podman inspect` would show.
pub(super) fn push_common_env(env: &mut Vec<(String, String)>, config: &Config) {
    if let Some(extra) = &config.halogen_extra_env {
        for (key, value) in parse_extra_env(extra) {
            env.push((key, value));
        }
    }
}

/// Push NPU environment variables.
pub(super) fn push_npu_env(env: &mut Vec<(String, String)>, models: &str, config: &Config) {
    env.push(("HALOGEN_NPU_MODELS".to_string(), models.to_string()));
    env.push(("HSA_OVERRIDE_GFX_VERSION".to_string(), "11.5.1".to_string()));
    if let Some(floor) = config.halogen_npu_host_floor_gib {
        env.push(("HALOGEN_NPU_HOST_FLOOR_GIB".to_string(), floor.to_string()));
    }
}

/// Push the checkpoint and vision-tower environment of a model.
///
/// The checkpoint the server loads mounts under `/models`. The vision
/// tower turns on only when the model carries a `vision.hgn` file and
/// the configuration asks for it.
pub(super) fn push_model_checkpoint_env(
    env: &mut Vec<(String, String)>,
    checkpoint: &str,
    has_vision_file: bool,
    config: &Config
) {
    env.push((
        "HALOGEN_CHECKPOINT".to_string(),
        format!("/models/{checkpoint}")
    ));
    if config.resolved_bool("HALOGEN_VISION_TOWER", "HALOGEN_VISION_TOWER", false)
        && has_vision_file
    {
        env.push(("HALOGEN_VISION_TOWER".to_string(), "1".to_string()));
    }
}

/// The NPU side of a spec: the env the sidecars need, the device
/// nodes they run on, and the folder that holds their weights when
/// the machine has one.
pub(super) fn npu_side(
    env: &mut Vec<(String, String)>,
    npu_models: Option<&str>,
    npu_device: Option<&str>,
    config: &Config
) -> (Vec<String>, Option<std::path::PathBuf>) {
    let mut devices = Vec::new();
    let npu_dir = match (npu_models, npu_device) {
        (Some(models), Some(device)) => {
            push_npu_env(env, models, config);
            devices.push(device.to_string());
            Some(npu_dir()).filter(|dir| dir.is_dir())
        }
        _ => None
    };
    (devices, npu_dir)
}
