// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Configuration management for Halogen Flash.
//!
//! Handles `config.env` parsing, validation, environment variable precedence,
//! and machine-level fallback.
//! All flags match halogen-flash-server's FLAGS.md exactly.

pub mod fields;
pub mod images;
pub mod loader;
pub mod search;
pub mod state;

use std::{
    collections::HashSet,
    path::{Path, PathBuf}
};

use serde::{Deserialize, Serialize};

use crate::{
    config::fields::try_get_all,
    error::{AppError, AppResult}
};

/// All allowed keys in config.env — strict whitelist matching server's
/// FLAGS.md. Unknown keys are rejected at load time.
pub const CONFIG_ALLOWED_KEYS: &[&str] = &[
    "HALOGEN_API_PORT",
    "HALOGEN_API_KEY",
    "HALOGEN_WEB_SEARCH_URL",
    "HALOGEN_API_KEY_FILE",
    "HALOGEN_PORT",
    "HALOGEN_BIND",
    "HALOGEN_ENGINE",
    "HALOGEN_ACCESS_LOG",
    "HALOGEN_CHECKPOINT",
    "HALOGEN_DOWNLOAD",
    "HALOGEN_MTP_DEPTH",
    "HALOGEN_MTP_GATE_P",
    "HALOGEN_SAMPLED_DEPTH",
    "HALOGEN_SAMPLED_GATE",
    "HALOGEN_MTP_HEAD",
    "HALOGEN_GGUF_CACHE",
    "HALOGEN_GGUF_THREADS",
    "HALOGEN_CK_OVERLAY",
    "HALOGEN_TOKENIZER",
    "HALOGEN_MODEL_ID",
    "HALOGEN_QWEN_HF_URL",
    "HALOGEN_EOS_GUARD",
    "HALOGEN_ANSWER_GUARD",
    "HALOGEN_TEMPLATE_UNCHECKED",
    "HALOGEN_MAX_TOKENS_CAP",
    "HALOGEN_KEEPALIVE_TIMEOUT",
    "HALOGEN_SSE_KEEPALIVE_S",
    "HALOGEN_RETRY_GRACE_S",
    "HALOGEN_QUEUE_TIMEOUT",
    "HALOGEN_MAX_TOKENS_DEFAULT",
    "HALOGEN_TEMPERATURE",
    "HALOGEN_TOP_P",
    "HALOGEN_TOP_K",
    "HALOGEN_MIN_P",
    "HALOGEN_PRESENCE_PENALTY",
    "HALOGEN_FREQUENCY_PENALTY",
    "HALOGEN_REPETITION_PENALTY",
    "HALOGEN_REASONING_EFFORT",
    "HALOGEN_ENABLE_THINKING",
    "HALOGEN_MAX_THINKING_TOKENS",
    "HALOGEN_THINKING_BUDGET_MESSAGE",
    "HALOGEN_THINKING_ANSWER_ROOM",
    "HALOGEN_DRAFTER_DEFAULT",
    "HALOGEN_SPEC_GROUP",
    "HALOGEN_PLD",
    "HALOGEN_SPEC_ADAPT",
    "HALOGEN_GRAMMAR",
    "HALOGEN_STRICT_TOOLS",
    "HALOGEN_TOKENIZER_NATIVE",
    "HALOGEN_CHAT_TEMPLATE",
    "HALOGEN_TEMPLATE_CHECK",
    "HALOGEN_CLIENT_MARKERS",
    "HALOGEN_VISION_TOWER",
    "HALOGEN_VISION_MAX_PIXELS",
    "HALOGEN_KV_SLOTS",
    "HALOGEN_KV_POOL_POSITIONS",
    "HALOGEN_KV_POOL_FIT",
    "HALOGEN_POOL_GROW",
    "HALOGEN_KV8",
    "HALOGEN_DN_STATE",
    "HALOGEN_OOM_SCORE_ADJ",
    "HALOGEN_HOST_RESERVE_GIB",
    "HALOGEN_CTX",
    "HALOGEN_ADMIT_CHUNK",
    "HALOGEN_ADMIT_TICKS",
    "HALOGEN_ADMIT_SPLICE_MS",
    "HALOGEN_ADMIT_SPLICE_FOR",
    "HALOGEN_ADMIT_NEST",
    "HALOGEN_ADMIT_NEST_MAX",
    "HALOGEN_CACHE_ENTRIES",
    "HALOGEN_CACHE_EVICT",
    "HALOGEN_CACHE_LEAD",
    "HALOGEN_CACHE_BRANCHES",
    "HALOGEN_CACHE_SNAP3",
    "HALOGEN_CACHE_FULL",
    "HALOGEN_MAX_TOK",
    "HALOGEN_CACHE_INPLACE",
    "HALOGEN_CACHE_FILE",
    "HALOGEN_CACHE_STAGE",
    "HALOGEN_ROPE_YARN",
    "HALOGEN_INDEXER_BUDGET",
    "HALOGEN_CONC_MODE",
    "HALOGEN_MATMUL_TUNING_FILE",
    "HALOGEN_COMPOSABLE_CONTEXT",
    "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
    "HALOGEN_COMPOSABLE_CONTEXT_BYTES",
    "HALOGEN_NPU_MODELS",
    "HALOGEN_NPU_DEVICE",
    "HALOGEN_NPU_HOST_FLOOR_GIB",
    "HALOGEN_NPU_DEC_RESUME",
    "HALOGEN_NPU_DEC_ENTRIES",
    "HALOGEN_NPU_SPLICE",
    "HALOGEN_GUARD_STREAMS",
    "HALOGEN_GUARD_LAG",
    "HALOGEN_GUARD_FINAL_S",
    "HALOGEN_GUARD_FLAG",
    "HALOGEN_CACHE_DIR",
    "HALOGEN_CACHE_DISK_GIB",
    "HALOGEN_CACHE_PRUNE_OLD",
    "HALOGEN_RECORD_DIR",
    "HALOGEN_RECORD_GIB",
    "HALOGEN_RECORD_DAYS",
    "HALOGEN_RECORD_TEXT",
    "HALOGEN_RECORD_APIS",
    "BIND_HOST",
    "PORT",
    "MODELS_DIR",
    "CHECKPOINT_SHA256",
    "VISION_SHA256",
    "HALOGEN_IMAGE",
    "HALOGEN_EXTRA_ENV",
    "HALOGEN_INKLING_IMAGE",
    "HALOGEN_FLINT_IMAGE",
    "HF_TOKEN"
];

/// Configuration loaded from config.env with environment variable overrides.
///
/// The fields follow FLAGS.md. The groups are networking, model and tokenizer,
/// request policy, images, context and concurrency, speed levers, the NPU
/// sidecar, the prompt cache on disk, the request records, and the shorthand
/// aliases `config.env` uses.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    /// Server binding (shorthand for `HALOGEN_API_PORT` / `HALOGEN_BIND`)
    pub bind_host: Option<String>,
    pub port:      Option<u16>,

    /// Weights directory
    pub models_dir: Option<PathBuf>,

    /// Checkpoint integrity
    pub checkpoint_sha256: Option<String>,
    pub vision_sha256:     Option<String>,

    /// Engine configuration — core flags
    pub halogen_image:              Option<String>,
    pub halogen_model_id:           Option<String>,
    pub halogen_checkpoint:         Option<String>,
    pub halogen_api_key:            Option<String>,
    pub halogen_ctx:                Option<u64>,
    pub halogen_kv_slots:           Option<u32>,
    pub halogen_kv_pool_positions:  Option<u64>,
    pub halogen_kv8:                Option<bool>,
    pub halogen_vision_tower:       Option<bool>,
    pub halogen_reasoning_effort:   Option<String>,
    pub halogen_npu_models:         Option<String>,
    pub halogen_npu_device:         Option<String>,
    pub halogen_npu_host_floor_gib: Option<u64>,
    pub halogen_extra_env:          Option<String>,
    pub halogen_inkling_image:      Option<String>,
    pub halogen_flint_image:        Option<String>,
    pub halogen_qwen_hf_url:        Option<String>,

    /// Hugging Face token
    pub hf_token: Option<String>,

    pub halogen_api_port:       Option<u16>,
    pub halogen_web_search_url: Option<String>,
    pub halogen_api_key_file:   Option<String>,
    pub halogen_port:           Option<u16>,
    pub halogen_bind:           Option<String>,
    pub halogen_engine:         Option<String>,
    pub halogen_access_log:     Option<String>,

    pub halogen_download:           Option<String>,
    pub halogen_mtp_depth:          Option<u32>,
    pub halogen_mtp_gate_p:         Option<f64>,
    pub halogen_sampled_depth:      Option<u32>,
    pub halogen_sampled_gate:       Option<String>,
    pub halogen_mtp_head:           Option<String>,
    pub halogen_gguf_cache:         Option<String>,
    pub halogen_gguf_threads:       Option<u32>,
    pub halogen_ck_overlay:         Option<String>,
    pub halogen_tokenizer:          Option<String>,
    pub halogen_eos_guard:          Option<bool>,
    pub halogen_answer_guard:       Option<bool>,
    pub halogen_template_unchecked: Option<bool>,

    pub halogen_max_tokens_cap:          Option<u32>,
    pub halogen_keepalive_timeout:       Option<u64>,
    pub halogen_sse_keepalive_s:         Option<u64>,
    pub halogen_retry_grace_s:           Option<u64>,
    pub halogen_queue_timeout:           Option<u64>,
    pub halogen_max_tokens_default:      Option<u32>,
    pub halogen_temperature:             Option<f64>,
    pub halogen_top_p:                   Option<f64>,
    pub halogen_top_k:                   Option<u32>,
    pub halogen_min_p:                   Option<f64>,
    pub halogen_presence_penalty:        Option<f64>,
    pub halogen_frequency_penalty:       Option<f64>,
    pub halogen_repetition_penalty:      Option<f64>,
    pub halogen_enable_thinking:         Option<bool>,
    pub halogen_max_thinking_tokens:     Option<u64>,
    pub halogen_thinking_budget_message: Option<String>,
    pub halogen_thinking_answer_room:    Option<u64>,
    pub halogen_drafter_default:         Option<u8>,
    pub halogen_spec_group:              Option<u32>,
    pub halogen_pld:                     Option<String>,
    pub halogen_spec_adapt:              Option<String>,
    pub halogen_grammar:                 Option<bool>,
    pub halogen_strict_tools:            Option<bool>,
    pub halogen_tokenizer_native:        Option<bool>,
    pub halogen_chat_template:           Option<String>,
    pub halogen_template_check:          Option<String>,
    pub halogen_client_markers:          Option<String>,

    pub halogen_vision_max_pixels: Option<u64>,

    pub halogen_kv_pool_fit:      Option<bool>,
    pub halogen_pool_grow:        Option<u8>,
    pub halogen_dn_state:         Option<String>,
    pub halogen_oom_score_adj:    Option<u32>,
    pub halogen_host_reserve_gib: Option<u64>,
    pub halogen_admit_chunk:      Option<i64>,
    pub halogen_admit_ticks:      Option<u32>,
    pub halogen_admit_splice_ms:  Option<u64>,
    pub halogen_admit_splice_for: Option<String>,
    pub halogen_admit_nest:       Option<bool>,
    pub halogen_admit_nest_max:   Option<u32>,
    pub halogen_cache_entries:    Option<u32>,
    pub halogen_cache_evict:      Option<u8>,
    pub halogen_cache_lead:       Option<bool>,
    pub halogen_cache_branches:   Option<u32>,
    pub halogen_cache_snap3:      Option<bool>,
    pub halogen_cache_full:       Option<bool>,
    pub halogen_max_tok:          Option<u32>,
    pub halogen_cache_inplace:    Option<bool>,
    pub halogen_cache_file:       Option<String>,
    pub halogen_cache_stage:      Option<u8>,
    pub halogen_rope_yarn:        Option<u32>,
    pub halogen_indexer_budget:   Option<u32>,

    pub halogen_conc_mode:                Option<String>,
    pub halogen_matmul_tuning_file:       Option<String>,
    pub halogen_composable_context:       Option<bool>,
    pub halogen_composable_context_floor: Option<u64>,
    pub halogen_composable_context_bytes: Option<u64>,

    pub halogen_npu_dec_resume:  Option<u8>,
    pub halogen_npu_dec_entries: Option<u32>,
    pub halogen_npu_splice:      Option<bool>,
    pub halogen_guard_streams:   Option<u32>,
    pub halogen_guard_lag:       Option<u64>,
    pub halogen_guard_final_s:   Option<u64>,
    pub halogen_guard_flag:      Option<f64>,

    pub halogen_cache_dir:       Option<String>,
    pub halogen_cache_disk_gib:  Option<u64>,
    pub halogen_cache_prune_old: Option<bool>,

    pub halogen_record_dir:  Option<String>,
    pub halogen_record_gib:  Option<u64>,
    pub halogen_record_days: Option<u64>,
    pub halogen_record_text: Option<String>,
    pub halogen_record_apis: Option<String>,

    /// Source file path (for debugging)
    #[serde(skip)]
    pub source_path: Option<PathBuf>
}

impl Config {
    /// Build the configuration from the environment alone.
    ///
    /// A machine may run the engine with environment variables and no file.
    /// Every key the file can hold has an environment twin, so the values are
    /// read from the environment and the defaults fill the rest. The
    /// environment of the session that runs the command is the one that
    /// counts.
    ///
    /// # Returns
    ///
    /// The configuration the environment describes.
    /// Load config from environment variables, returning the first parse error.
    ///
    /// # Errors
    ///
    /// Returns the first error from setting a field.
    pub fn from_environment() -> AppResult<Self> {
        let mut config = Self::default();
        for key in CONFIG_ALLOWED_KEYS {
            let Ok(value) = std::env::var(key) else {
                continue;
            };
            loader::set_config_field(&mut config, key, &value, "environment")?;
        }
        Ok(config)
    }

    /// Load config from file with environment variable precedence.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn load(path: &Path) -> AppResult<Self> {
        loader::load_config(path)
    }

    /// Load config, warning on unknown keys instead of failing.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn load_ignoring_unknown_keys(path: &Path) -> AppResult<Self> {
        loader::load_config_ignoring_unknown_keys(path)
    }

    /// Load config with fallback to machine-level config.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn load_with_fallback(local_path: &Path, fallback_path: &Path) -> AppResult<Self> {
        if local_path.exists() {
            Self::load(local_path)
        } else if fallback_path.exists() {
            Self::load(fallback_path)
        } else {
            Err(AppError::ConfigNotFound {
                path: local_path.display().to_string()
            })
        }
    }

    /// Get a setting with precedence: env var > config file > default.
    pub fn get<T: std::str::FromStr>(&self, key: &str, env_key: &str, default: T) -> T {
        if let Ok(val) = std::env::var(env_key)
            && let Ok(parsed) = val.parse()
        {
            return parsed;
        }
        self.get_field(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /// Get a string setting with precedence.
    #[must_use]
    pub fn get_string(&self, key: &str, env_key: &str, default: &str) -> String {
        if let Ok(val) = std::env::var(env_key)
            && !val.is_empty()
        {
            return val;
        }
        self.get_field(key).unwrap_or_else(|| default.to_string())
    }

    /// The host local clients use to reach the server.
    ///
    /// A wildcard bind address is mapped to loopback; a configured address is
    /// kept as it is.
    #[must_use]
    pub fn client_host(&self) -> String {
        match self.bind_host.as_deref() {
            None | Some("" | "0.0.0.0" | "::") => "127.0.0.1".to_string(),
            Some(host) => host.to_string()
        }
    }

    /// Get a bool setting with precedence.
    #[must_use]
    pub fn get_bool(&self, key: &str, env_key: &str, default: bool) -> bool {
        if let Ok(val) = std::env::var(env_key) {
            let parsed = match val.as_str() {
                "1" | "true" | "yes" | "on" => Some(true),
                "0" | "false" | "no" | "off" => Some(false),
                _ => None
            };
            if let Some(parsed) = parsed {
                return parsed;
            }
        }
        self.get_field(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    fn get_field(&self, key: &str) -> Option<String> {
        try_get_all(self, key)
    }

    /// The engine image the configuration names.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration holds no image.
    pub fn configured_image(&self) -> AppResult<String> {
        self.halogen_image.clone().ok_or_else(|| AppError::ConfigInvalid {
            path:   self
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: "HALOGEN_IMAGE not set".to_string()
        })
    }

    /// Validate required fields for server start.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn validate_for_start(&self) -> AppResult<()> {
        self.configured_image()?;
        if self.port.is_none() {
            return Err(AppError::ConfigInvalid {
                path:   self
                    .source_path
                    .as_ref()
                    .map_or_default(|p| p.display().to_string()),
                reason: "PORT not set".to_string()
            });
        }
        if self.bind_host.is_none() {
            return Err(AppError::ConfigInvalid {
                path:   self
                    .source_path
                    .as_ref()
                    .map_or_default(|p| p.display().to_string()),
                reason: "BIND_HOST not set".to_string()
            });
        }
        Ok(())
    }

    /// Get the allowed keys as a `HashSet` for validation.
    #[must_use]
    pub fn allowed_keys() -> HashSet<&'static str> {
        CONFIG_ALLOWED_KEYS.iter().copied().collect()
    }
}

/// Machine-level config fallback path.
#[must_use]
pub fn config_fallback_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("halogen-flash")
        .join("config.env")
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn test_client_host_maps_wildcards_to_loopback() {
        let mut config = Config::default();
        assert_eq!(config.client_host(), "127.0.0.1");
        config.bind_host = Some("0.0.0.0".to_string());
        assert_eq!(config.client_host(), "127.0.0.1");
        config.bind_host = Some("192.168.1.5".to_string());
        assert_eq!(config.client_host(), "192.168.1.5");
    }

    #[test]
    fn test_allowed_keys_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for key in CONFIG_ALLOWED_KEYS {
            assert!(seen.insert(*key), "duplicate key: {key}");
        }
    }

    #[test]
    fn test_load_valid_config() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "BIND_HOST=127.0.0.1").unwrap();
        writeln!(file, "PORT=8731").unwrap();
        writeln!(
            file,
            "HALOGEN_IMAGE=ghcr.io/peonist-ai/halogen-flash-server:0.20.7"
        )
        .unwrap();
        writeln!(file, "MODELS_DIR=/home/user/models/halogen/qwen").unwrap();
        file.flush().unwrap();

        let config = Config::load(file.path()).unwrap();
        assert_eq!(config.bind_host, Some("127.0.0.1".to_string()));
        assert_eq!(config.port, Some(8731));
        assert_eq!(
            config.halogen_image,
            Some("ghcr.io/peonist-ai/halogen-flash-server:0.20.7".to_string())
        );
    }

    #[test]
    fn test_env_override() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "PORT=8731").unwrap();
        file.flush().unwrap();

        let config = loader::load_config_with_env(file.path(), |key| {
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
    fn test_reject_unknown_key() {
        let mut file = NamedTempFile::new().unwrap();
        writeln!(file, "UNKNOWN_KEY=value").unwrap();
        file.flush().unwrap();

        let result = Config::load(file.path());
        assert!(matches!(result, Err(AppError::UnknownKey { .. })));
    }

    #[test]
    fn test_validate_for_start() {
        let mut config = Config::default();
        assert!(config.validate_for_start().is_err());

        config.halogen_image = Some("test:image".to_string());
        config.port = Some(8731);
        config.bind_host = Some("127.0.0.1".to_string());
        assert!(config.validate_for_start().is_ok());
    }
}
