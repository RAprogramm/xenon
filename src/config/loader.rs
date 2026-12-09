// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Config.env loader — strict KEY=value parsing with validation.

use crate::config::{CONFIG_ALLOWED_KEYS, Config};
use crate::error::{AppError, AppResult};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Load config.env as pure data — never evaluated, never expanded.
/// Environment variables take precedence over file values.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config(path: &Path) -> AppResult<Config> {
    load_config_with_env(path, |key| std::env::var(key).ok())
}

/// Load config.env with an explicit environment lookup.
///
/// The lookup decides which environment value wins over the file. It exists
/// so tests can supply their own environment instead of mutating the one the
/// whole process shares.
///
/// The environment wins over the file, so
/// `HALOGEN_REASONING_EFFORT=low hfs use qwen` overrides the value the setup
/// wrote for this start.
///
/// # Arguments
///
/// * `path` — path of the config file.
/// * `lookup` — returns the environment value of a key, or `None` when the
///   environment does not carry it.
///
/// # Returns
///
/// The loaded configuration.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config_with_env<F>(path: &Path, lookup: F) -> AppResult<Config>
where
    F: Fn(&str) -> Option<String>,
{
    let content = fs::read_to_string(path).map_err(|_e| AppError::ConfigNotFound {
        path: path.display().to_string(),
    })?;

    let mut config = Config {
        source_path: Some(path.to_path_buf()),
        ..Config::default()
    };

    let allowed: HashSet<&str> = CONFIG_ALLOWED_KEYS.iter().copied().collect();

    for (line_num, line) in content.lines().enumerate() {
        let line_num = line_num + 1;
        let line = line.trim_end_matches('\r').trim();

        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            return Err(AppError::ConfigInvalid {
                path: path.display().to_string(),
                reason: format!("line {line_num}: expected KEY=value, got: {line}"),
            });
        };

        let key = key.trim();
        let value = value.trim();

        if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || key.starts_with(|c: char| c.is_ascii_digit())
        {
            return Err(AppError::ConfigInvalid {
                path: path.display().to_string(),
                reason: format!("line {line_num}: invalid variable name: {key}"),
            });
        }

        if !allowed.contains(key) {
            return Err(AppError::UnknownKey {
                key: key.to_string(),
            });
        }

        let effective = lookup(key).unwrap_or_else(|| value.to_string());

        set_config_field(&mut config, key, &effective)?;
    }

    Ok(config)
}

/// Load config.env, ignoring unknown keys instead of failing.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn load_config_ignoring_unknown_keys(path: &Path) -> AppResult<Config> {
    let allowed: std::collections::HashSet<&str> =
        crate::config::CONFIG_ALLOWED_KEYS.iter().copied().collect();

    let content = fs::read_to_string(path).map_err(|_e| AppError::ConfigNotFound {
        path: path.display().to_string(),
    })?;

    let mut config = Config {
        source_path: Some(path.to_path_buf()),
        ..Config::default()
    };

    for (line_num, line) in content.lines().enumerate() {
        let line_num = line_num + 1;
        let line = line.trim_end_matches('\r').trim();

        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            crate::cli::output::warn(&format!(
                "Line {line_num} of config.env is not KEY=value — it was left out."
            ));
            continue;
        };

        let key = key.trim();
        let value = value.trim();

        if !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || key.starts_with(|c: char| c.is_ascii_digit())
        {
            crate::cli::output::warn(&format!(
                "Line {line_num} of config.env names a setting that cannot exist: {key}"
            ));
            continue;
        }

        if !allowed.contains(key) {
            crate::cli::output::warn(&format!(
                "Line {line_num} of config.env names a setting this program does not know: {key}"
            ));
            continue;
        }

        let effective = value.to_string();
        let _ = set_config_field(&mut config, key, &effective);
    }

    Ok(config)
}

/// Read a boolean config value.
///
/// # Arguments
///
/// * `value` — the raw text from the file.
///
/// # Returns
///
/// `true` for the values that mean "on".
fn parse_bool(value: &str) -> bool {
    matches!(value, "1" | "true" | "yes" | "on")
}

/// Parse a numeric config value into the requested type.
///
/// # Arguments
///
/// * `path` — the config file the value came from, used in the error message.
/// * `raw` — the raw text to parse.
/// * `field` — the config key name, used in the error message.
/// * `expected` — the expected value kind, used in the error message.
///
/// # Returns
///
/// The parsed value, or an error that names the key and the expected kind.
fn parse_number<T: std::str::FromStr>(
    path: &str,
    raw: &str,
    field: &str,
    expected: &str,
) -> AppResult<T> {
    raw.parse::<T>().map_err(|_| AppError::ConfigInvalid {
        path: path.to_string(),
        reason: format!("{field} must be a {expected}, got: {raw}"),
    })
}

/// Put one value of the file into the configuration.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
///
/// # Returns
///
/// `Ok(())` when the key belongs to the configuration.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
pub(crate) fn set_config_field(config: &mut Config, key: &str, value: &str) -> AppResult<()> {
    let path = config
        .source_path
        .as_ref()
        .map_or_default(|source| source.display().to_string());

    if set_core_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_alias_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_network_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_model_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_policy_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_thinking_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_image_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_context_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_cache_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_speed_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_npu_field(config, key, value, &path)? {
        return Ok(());
    }
    if set_disk_field(config, key, value, &path)? {
        return Ok(());
    }

    Err(AppError::UnknownKey {
        key: key.to_string(),
    })
}

/// The keys the short configuration file uses.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_core_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "CHECKPOINT_SHA256" => {
            config.checkpoint_sha256 = Some(value.to_string());
            Ok(true)
        }
        "VISION_SHA256" => {
            config.vision_sha256 = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_IMAGE" => {
            config.halogen_image = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_MODEL_ID" => {
            config.halogen_model_id = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_CHECKPOINT" => {
            config.halogen_checkpoint = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_API_KEY" => {
            config.halogen_api_key = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_CTX" => {
            config.halogen_ctx = Some(parse_number(path, value, "HALOGEN_CTX", "u64")?);
            Ok(true)
        }
        "HALOGEN_KV_SLOTS" => {
            config.halogen_kv_slots = Some(parse_number(path, value, "HALOGEN_KV_SLOTS", "u32")?);
            Ok(true)
        }
        "HALOGEN_KV_POOL_POSITIONS" => {
            config.halogen_kv_pool_positions = Some(parse_number(
                path,
                value,
                "HALOGEN_KV_POOL_POSITIONS",
                "u64",
            )?);
            Ok(true)
        }
        "HALOGEN_KV8" => {
            config.halogen_kv8 = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_VISION_TOWER" => {
            config.halogen_vision_tower = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_REASONING_EFFORT" => {
            config.halogen_reasoning_effort = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_NPU_MODELS" => {
            config.halogen_npu_models = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_NPU_DEVICE" => {
            config.halogen_npu_device = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_NPU_HOST_FLOOR_GIB" => {
            config.halogen_npu_host_floor_gib = Some(parse_number(
                path,
                value,
                "HALOGEN_NPU_HOST_FLOOR_GIB",
                "u64",
            )?);
            Ok(true)
        }
        "HALOGEN_EXTRA_ENV" => {
            config.halogen_extra_env = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_INKLING_IMAGE" => {
            config.halogen_inkling_image = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_FLINT_IMAGE" => {
            config.halogen_flint_image = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_QWEN_HF_URL" => {
            config.halogen_qwen_hf_url = Some(value.to_string());
            Ok(true)
        }
        "HF_TOKEN" => {
            config.hf_token = Some(value.to_string());
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn set_alias_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "BIND_HOST" => {
            config.bind_host = Some(value.to_string());
            Ok(true)
        }
        "PORT" => {
            config.port = Some(parse_number(path, value, "PORT", "u16")?);
            Ok(true)
        }
        "MODELS_DIR" => {
            config.models_dir = Some(PathBuf::from(value));
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the server and its address.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_network_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_API_PORT" => {
            config.halogen_api_port = Some(parse_number(path, value, "HALOGEN_API_PORT", "u16")?);
            Ok(true)
        }
        "HALOGEN_WEB_SEARCH_URL" => {
            config.halogen_web_search_url = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_API_KEY_FILE" => {
            config.halogen_api_key_file = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_PORT" => {
            config.halogen_port = Some(parse_number(path, value, "HALOGEN_PORT", "u16")?);
            Ok(true)
        }
        "HALOGEN_BIND" => {
            config.halogen_bind = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_ENGINE" => {
            config.halogen_engine = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_ACCESS_LOG" => {
            config.halogen_access_log = Some(value.to_string());
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the model and its tokenizer.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_model_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_MTP_DEPTH" => {
            config.halogen_mtp_depth = Some(parse_number(path, value, "HALOGEN_MTP_DEPTH", "u32")?);
            Ok(true)
        }
        "HALOGEN_MTP_GATE_P" => {
            config.halogen_mtp_gate_p =
                Some(parse_number(path, value, "HALOGEN_MTP_GATE_P", "number")?);
            Ok(true)
        }
        "HALOGEN_SAMPLED_DEPTH" => {
            config.halogen_sampled_depth =
                Some(parse_number(path, value, "HALOGEN_SAMPLED_DEPTH", "u32")?);
            Ok(true)
        }
        "HALOGEN_SAMPLED_GATE" => {
            config.halogen_sampled_gate = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_MTP_HEAD" => {
            config.halogen_mtp_head = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_GGUF_CACHE" => {
            config.halogen_gguf_cache = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_GGUF_THREADS" => {
            config.halogen_gguf_threads =
                Some(parse_number(path, value, "HALOGEN_GGUF_THREADS", "u32")?);
            Ok(true)
        }
        "HALOGEN_CK_OVERLAY" => {
            config.halogen_ck_overlay = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_TOKENIZER" => {
            config.halogen_tokenizer = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_DOWNLOAD" => {
            config.halogen_download = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_EOS_GUARD" => {
            config.halogen_eos_guard = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_ANSWER_GUARD" => {
            config.halogen_answer_guard = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_TEMPLATE_UNCHECKED" => {
            config.halogen_template_unchecked = Some(parse_bool(value));
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe how the server answers a request.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_policy_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_MAX_TOKENS_CAP" => {
            config.halogen_max_tokens_cap =
                Some(parse_number(path, value, "HALOGEN_MAX_TOKENS_CAP", "u32")?);
            Ok(true)
        }
        "HALOGEN_KEEPALIVE_TIMEOUT" => {
            config.halogen_keepalive_timeout = Some(parse_number(
                path,
                value,
                "HALOGEN_KEEPALIVE_TIMEOUT",
                "u64",
            )?);
            Ok(true)
        }
        "HALOGEN_SSE_KEEPALIVE_S" => {
            config.halogen_sse_keepalive_s =
                Some(parse_number(path, value, "HALOGEN_SSE_KEEPALIVE_S", "u64")?);
            Ok(true)
        }
        "HALOGEN_RETRY_GRACE_S" => {
            config.halogen_retry_grace_s =
                Some(parse_number(path, value, "HALOGEN_RETRY_GRACE_S", "u64")?);
            Ok(true)
        }
        "HALOGEN_QUEUE_TIMEOUT" => {
            config.halogen_queue_timeout =
                Some(parse_number(path, value, "HALOGEN_QUEUE_TIMEOUT", "u64")?);
            Ok(true)
        }
        "HALOGEN_MAX_TOKENS_DEFAULT" => {
            config.halogen_max_tokens_default = Some(parse_number(
                path,
                value,
                "HALOGEN_MAX_TOKENS_DEFAULT",
                "u32",
            )?);
            Ok(true)
        }
        "HALOGEN_TEMPERATURE" => {
            config.halogen_temperature =
                Some(parse_number(path, value, "HALOGEN_TEMPERATURE", "number")?);
            Ok(true)
        }
        "HALOGEN_TOP_P" => {
            config.halogen_top_p = Some(parse_number(path, value, "HALOGEN_TOP_P", "number")?);
            Ok(true)
        }
        "HALOGEN_TOP_K" => {
            config.halogen_top_k = Some(parse_number(path, value, "HALOGEN_TOP_K", "u32")?);
            Ok(true)
        }
        "HALOGEN_MIN_P" => {
            config.halogen_min_p = Some(parse_number(path, value, "HALOGEN_MIN_P", "number")?);
            Ok(true)
        }
        "HALOGEN_PRESENCE_PENALTY" => {
            config.halogen_presence_penalty = Some(parse_number(
                path,
                value,
                "HALOGEN_PRESENCE_PENALTY",
                "number",
            )?);
            Ok(true)
        }
        "HALOGEN_FREQUENCY_PENALTY" => {
            config.halogen_frequency_penalty = Some(parse_number(
                path,
                value,
                "HALOGEN_FREQUENCY_PENALTY",
                "number",
            )?);
            Ok(true)
        }
        "HALOGEN_REPETITION_PENALTY" => {
            config.halogen_repetition_penalty = Some(parse_number(
                path,
                value,
                "HALOGEN_REPETITION_PENALTY",
                "number",
            )?);
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the thinking mode.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_thinking_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_ENABLE_THINKING" => {
            config.halogen_enable_thinking = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_MAX_THINKING_TOKENS" => {
            config.halogen_max_thinking_tokens = Some(parse_number(
                path,
                value,
                "HALOGEN_MAX_THINKING_TOKENS",
                "u64",
            )?);
            Ok(true)
        }
        "HALOGEN_THINKING_BUDGET_MESSAGE" => {
            config.halogen_thinking_budget_message = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_THINKING_ANSWER_ROOM" => {
            config.halogen_thinking_answer_room = Some(parse_number(
                path,
                value,
                "HALOGEN_THINKING_ANSWER_ROOM",
                "u64",
            )?);
            Ok(true)
        }
        "HALOGEN_DRAFTER_DEFAULT" => {
            config.halogen_drafter_default =
                Some(parse_number(path, value, "HALOGEN_DRAFTER_DEFAULT", "u8")?);
            Ok(true)
        }
        "HALOGEN_SPEC_GROUP" => {
            config.halogen_spec_group =
                Some(parse_number(path, value, "HALOGEN_SPEC_GROUP", "u32")?);
            Ok(true)
        }
        "HALOGEN_PLD" => {
            config.halogen_pld = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_SPEC_ADAPT" => {
            config.halogen_spec_adapt = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_GRAMMAR" => {
            config.halogen_grammar = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_STRICT_TOOLS" => {
            config.halogen_strict_tools = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_TOKENIZER_NATIVE" => {
            config.halogen_tokenizer_native = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_CHAT_TEMPLATE" => {
            config.halogen_chat_template = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_TEMPLATE_CHECK" => {
            config.halogen_template_check = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_CLIENT_MARKERS" => {
            config.halogen_client_markers = Some(value.to_string());
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the vision tower.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_image_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_VISION_MAX_PIXELS" => {
            config.halogen_vision_max_pixels = Some(parse_number(
                path,
                value,
                "HALOGEN_VISION_MAX_PIXELS",
                "u64",
            )?);
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the context and the prompt cache.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_context_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_CACHE_ENTRIES" => {
            config.halogen_cache_entries =
                Some(parse_number(path, value, "HALOGEN_CACHE_ENTRIES", "u32")?);
            Ok(true)
        }
        "HALOGEN_CACHE_EVICT" => {
            config.halogen_cache_evict =
                Some(parse_number(path, value, "HALOGEN_CACHE_EVICT", "u8")?);
            Ok(true)
        }
        "HALOGEN_CACHE_LEAD" => {
            config.halogen_cache_lead = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_CACHE_BRANCHES" => {
            config.halogen_cache_branches =
                Some(parse_number(path, value, "HALOGEN_CACHE_BRANCHES", "u32")?);
            Ok(true)
        }
        "HALOGEN_CACHE_SNAP3" => {
            config.halogen_cache_snap3 = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_CACHE_FULL" => {
            config.halogen_cache_full = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_MAX_TOK" => {
            config.halogen_max_tok = Some(parse_number(path, value, "HALOGEN_MAX_TOK", "u32")?);
            Ok(true)
        }
        "HALOGEN_CACHE_INPLACE" => {
            config.halogen_cache_inplace = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_CACHE_FILE" => {
            config.halogen_cache_file = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_CACHE_STAGE" => {
            config.halogen_cache_stage =
                Some(parse_number(path, value, "HALOGEN_CACHE_STAGE", "u8")?);
            Ok(true)
        }
        "HALOGEN_ROPE_YARN" => {
            config.halogen_rope_yarn = Some(parse_number(path, value, "HALOGEN_ROPE_YARN", "u32")?);
            Ok(true)
        }
        "HALOGEN_INDEXER_BUDGET" => {
            config.halogen_indexer_budget =
                Some(parse_number(path, value, "HALOGEN_INDEXER_BUDGET", "u32")?);
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn set_cache_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_KV_POOL_FIT" => {
            config.halogen_kv_pool_fit = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_POOL_GROW" => {
            config.halogen_pool_grow = Some(parse_number(path, value, "HALOGEN_POOL_GROW", "u8")?);
            Ok(true)
        }
        "HALOGEN_DN_STATE" => {
            config.halogen_dn_state = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_OOM_SCORE_ADJ" => {
            config.halogen_oom_score_adj =
                Some(parse_number(path, value, "HALOGEN_OOM_SCORE_ADJ", "u32")?);
            Ok(true)
        }
        "HALOGEN_HOST_RESERVE_GIB" => {
            config.halogen_host_reserve_gib = Some(parse_number(
                path,
                value,
                "HALOGEN_HOST_RESERVE_GIB",
                "u64",
            )?);
            Ok(true)
        }
        "HALOGEN_ADMIT_CHUNK" => {
            config.halogen_admit_chunk =
                Some(parse_number(path, value, "HALOGEN_ADMIT_CHUNK", "i64")?);
            Ok(true)
        }
        "HALOGEN_ADMIT_TICKS" => {
            config.halogen_admit_ticks =
                Some(parse_number(path, value, "HALOGEN_ADMIT_TICKS", "u32")?);
            Ok(true)
        }
        "HALOGEN_ADMIT_SPLICE_MS" => {
            config.halogen_admit_splice_ms =
                Some(parse_number(path, value, "HALOGEN_ADMIT_SPLICE_MS", "u64")?);
            Ok(true)
        }
        "HALOGEN_ADMIT_SPLICE_FOR" => {
            config.halogen_admit_splice_for = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_ADMIT_NEST" => {
            config.halogen_admit_nest = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_ADMIT_NEST_MAX" => {
            config.halogen_admit_nest_max =
                Some(parse_number(path, value, "HALOGEN_ADMIT_NEST_MAX", "u32")?);
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the speed levers.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_speed_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_CONC_MODE" => {
            config.halogen_conc_mode = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_MATMUL_TUNING_FILE" => {
            config.halogen_matmul_tuning_file = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_COMPOSABLE_CONTEXT" => {
            config.halogen_composable_context = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" => {
            config.halogen_composable_context_floor = Some(parse_number(
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
                "u64",
            )?);
            Ok(true)
        }
        "HALOGEN_COMPOSABLE_CONTEXT_BYTES" => {
            config.halogen_composable_context_bytes = Some(parse_number(
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT_BYTES",
                "u64",
            )?);
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the NPU sidecar.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_npu_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_NPU_DEC_RESUME" => {
            config.halogen_npu_dec_resume =
                Some(parse_number(path, value, "HALOGEN_NPU_DEC_RESUME", "u8")?);
            Ok(true)
        }
        "HALOGEN_NPU_DEC_ENTRIES" => {
            config.halogen_npu_dec_entries =
                Some(parse_number(path, value, "HALOGEN_NPU_DEC_ENTRIES", "u32")?);
            Ok(true)
        }
        "HALOGEN_NPU_SPLICE" => {
            config.halogen_npu_splice = Some(parse_bool(value));
            Ok(true)
        }
        "HALOGEN_GUARD_STREAMS" => {
            config.halogen_guard_streams =
                Some(parse_number(path, value, "HALOGEN_GUARD_STREAMS", "u32")?);
            Ok(true)
        }
        "HALOGEN_GUARD_LAG" => {
            config.halogen_guard_lag = Some(parse_number(path, value, "HALOGEN_GUARD_LAG", "u64")?);
            Ok(true)
        }
        "HALOGEN_GUARD_FLAG" => {
            config.halogen_guard_flag =
                Some(parse_number(path, value, "HALOGEN_GUARD_FLAG", "number")?);
            Ok(true)
        }
        "HALOGEN_GUARD_FINAL_S" => {
            config.halogen_guard_final_s =
                Some(parse_number(path, value, "HALOGEN_GUARD_FINAL_S", "u64")?);
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The keys that describe the prompt cache and the request records.
///
/// # Arguments
///
/// * `config` — the configuration to fill.
/// * `key` — the configuration key.
/// * `value` — the raw value from the file.
/// * `path` — the config file the value came from, used in errors.
///
/// # Returns
///
/// `Ok(true)` when the key belongs to this group.
///
/// # Errors
///
/// Returns an error when the value does not fit the key.
fn set_disk_field(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
    match key {
        "HALOGEN_CACHE_DIR" => {
            config.halogen_cache_dir = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_CACHE_DISK_GIB" => {
            config.halogen_cache_disk_gib =
                Some(parse_number(path, value, "HALOGEN_CACHE_DISK_GIB", "u64")?);
            Ok(true)
        }
        "HALOGEN_CACHE_PRUNE_OLD" => {
            config.halogen_cache_prune_old = Some(parse_bool(value));
            Ok(true)
        }

        "HALOGEN_RECORD_DIR" => {
            config.halogen_record_dir = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_RECORD_GIB" => {
            config.halogen_record_gib =
                Some(parse_number(path, value, "HALOGEN_RECORD_GIB", "u64")?);
            Ok(true)
        }
        "HALOGEN_RECORD_DAYS" => {
            config.halogen_record_days =
                Some(parse_number(path, value, "HALOGEN_RECORD_DAYS", "u64")?);
            Ok(true)
        }
        "HALOGEN_RECORD_TEXT" => {
            config.halogen_record_text = Some(value.to_string());
            Ok(true)
        }
        "HALOGEN_RECORD_APIS" => {
            config.halogen_record_apis = Some(value.to_string());
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Rewrite a single key in config.env, preserving all other content.
/// Creates a backup before writing. Writes atomically with 0600 permissions.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn rewrite_config_key(
    path: &Path,
    key: &str,
    value: &str,
    insert_after: Option<&str>,
) -> AppResult<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let content = fs::read_to_string(path).map_err(|_e| AppError::ConfigNotFound {
        path: path.display().to_string(),
    })?;

    let backup_dir = path
        .parent()
        .ok_or_else(|| AppError::ConfigInvalid {
            path: path.display().to_string(),
            reason: "no parent directory".to_string(),
        })?
        .join("backups");
    fs::create_dir_all(&backup_dir)?;
    let backup_path = backup_dir.join(format!(
        "config.env-{}-{}.bak",
        chrono::Local::now().format("%Y-%m-%d-%H-%M-%S"),
        uuid::Uuid::new_v4().simple()
    ));
    fs::copy(path, &backup_path)?;

    let mut new_content = String::with_capacity(content.len() + key.len() + value.len() + 10);
    let mut seen = false;
    let mut inserted_after = false;
    let entry = format!("{key}={value}\n");

    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with(&format!("{key}=")) {
            seen = true;
            new_content.push_str(&entry);
        } else {
            new_content.push_str(line);
            new_content.push('\n');
            if !inserted_after
                && let Some(after) = insert_after
                && trimmed.starts_with(&format!("{after}="))
            {
                new_content.push_str(&entry);
                inserted_after = true;
            }
        }
    }

    if !seen && !inserted_after {
        new_content.push_str(&entry);
    }

    let tmp_path = path.with_extension("tmp");
    fs::write(&tmp_path, new_content)?;
    let mut perms = fs::metadata(&tmp_path)?.permissions();
    perms.set_mode(0o600);
    fs::set_permissions(&tmp_path, perms)?;
    fs::rename(tmp_path, path)?;
    Ok(backup_path)
}

/// Generate a new API key: hl-gn- + 24 hex chars.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn generate_api_key() -> AppResult<String> {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).map_err(|e| AppError::Generic {
        message: format!("failed to generate API key: {e}"),
    })?;
    Ok(format!("hl-gn-{}", hex::encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_load_basic() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config(file.path()).unwrap();
        assert_eq!(config.bind_host, Some("127.0.0.1".to_string()));
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_comment_and_empty_lines() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "# This is a comment").unwrap();
        writeln!(file).unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config(file.path()).unwrap();
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_env_override_wins_over_file() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config_with_env(file.path(), |key| {
            if key == "PORT" {
                Some("9999".to_string())
            } else {
                None
            }
        })
        .unwrap();
        assert_eq!(config.port, Some(9999));
    }

    #[test]
    fn test_env_override_absent_keeps_file_value() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = load_config_with_env(file.path(), |_| None).unwrap();
        assert_eq!(config.port, Some(8731));
    }

    #[test]
    fn test_reject_unknown_key() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "INVALID_KEY=value").unwrap();
        file.flush().unwrap();

        let result = load_config(file.path());
        assert!(matches!(result, Err(AppError::UnknownKey { .. })));
    }

    #[test]
    fn test_rewrite_config_key() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let backup = rewrite_config_key(file.path(), "PORT", "9999", None).unwrap();
        assert!(backup.exists());

        let config = load_config(file.path()).unwrap();
        assert_eq!(config.port, Some(9999));
    }

    #[test]
    fn test_generate_api_key_format() {
        let key = generate_api_key().expect("key generation");
        assert!(key.starts_with("hl-gn-"));
        assert_eq!(key.len(), 6 + 24);
        assert!(key[6..].chars().all(|c| c.is_ascii_hexdigit()));
    }
}
