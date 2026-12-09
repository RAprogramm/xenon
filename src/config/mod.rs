// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Configuration management for Halogen Flash.
//!
//! Handles `config.env` parsing, validation, environment variable precedence,
//! and machine-level fallback.
//! All flags match halogen-flash-server's FLAGS.md exactly.

pub mod images;
pub mod loader;
pub mod search;
pub mod state;

use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// All allowed keys in config.env — strict whitelist matching server's FLAGS.md.
/// Unknown keys are rejected at load time.
///
/// The keys come in groups: networking, model and tokenizer, request policy,
/// images, context and concurrency, speed levers, the NPU sidecar, the prompt
/// cache on disk, the request records, and the shorthand aliases of
/// `config.env`.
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
    "HALOGEN_MODEL_ID",
    "HALOGEN_CHECKPOINT",
    "HALOGEN_API_KEY",
    "HALOGEN_CTX",
    "HALOGEN_KV_SLOTS",
    "HALOGEN_KV_POOL_POSITIONS",
    "HALOGEN_KV8",
    "HALOGEN_VISION_TOWER",
    "HALOGEN_REASONING_EFFORT",
    "HALOGEN_NPU_MODELS",
    "HALOGEN_NPU_DEVICE",
    "HALOGEN_NPU_HOST_FLOOR_GIB",
    "HALOGEN_EXTRA_ENV",
    "HALOGEN_INKLING_IMAGE",
    "HALOGEN_FLINT_IMAGE",
    "HF_TOKEN",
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
    pub port: Option<u16>,

    /// Weights directory
    pub models_dir: Option<PathBuf>,

    /// Checkpoint integrity
    pub checkpoint_sha256: Option<String>,
    pub vision_sha256: Option<String>,

    /// Engine configuration — core flags
    pub halogen_image: Option<String>,
    pub halogen_model_id: Option<String>,
    pub halogen_checkpoint: Option<String>,
    pub halogen_api_key: Option<String>,
    pub halogen_ctx: Option<u64>,
    pub halogen_kv_slots: Option<u32>,
    pub halogen_kv_pool_positions: Option<u64>,
    pub halogen_kv8: Option<bool>,
    pub halogen_vision_tower: Option<bool>,
    pub halogen_reasoning_effort: Option<String>,
    pub halogen_npu_models: Option<String>,
    pub halogen_npu_device: Option<String>,
    pub halogen_npu_host_floor_gib: Option<u64>,
    pub halogen_extra_env: Option<String>,
    pub halogen_inkling_image: Option<String>,
    pub halogen_flint_image: Option<String>,
    pub halogen_qwen_hf_url: Option<String>,

    /// Hugging Face token
    pub hf_token: Option<String>,

    pub halogen_api_port: Option<u16>,
    pub halogen_web_search_url: Option<String>,
    pub halogen_api_key_file: Option<String>,
    pub halogen_port: Option<u16>,
    pub halogen_bind: Option<String>,
    pub halogen_engine: Option<String>,
    pub halogen_access_log: Option<String>,

    pub halogen_download: Option<String>,
    pub halogen_mtp_depth: Option<u32>,
    pub halogen_mtp_gate_p: Option<f64>,
    pub halogen_sampled_depth: Option<u32>,
    pub halogen_sampled_gate: Option<String>,
    pub halogen_mtp_head: Option<String>,
    pub halogen_gguf_cache: Option<String>,
    pub halogen_gguf_threads: Option<u32>,
    pub halogen_ck_overlay: Option<String>,
    pub halogen_tokenizer: Option<String>,
    pub halogen_eos_guard: Option<bool>,
    pub halogen_answer_guard: Option<bool>,
    pub halogen_template_unchecked: Option<bool>,

    pub halogen_max_tokens_cap: Option<u32>,
    pub halogen_keepalive_timeout: Option<u64>,
    pub halogen_sse_keepalive_s: Option<u64>,
    pub halogen_retry_grace_s: Option<u64>,
    pub halogen_queue_timeout: Option<u64>,
    pub halogen_max_tokens_default: Option<u32>,
    pub halogen_temperature: Option<f64>,
    pub halogen_top_p: Option<f64>,
    pub halogen_top_k: Option<u32>,
    pub halogen_min_p: Option<f64>,
    pub halogen_presence_penalty: Option<f64>,
    pub halogen_frequency_penalty: Option<f64>,
    pub halogen_repetition_penalty: Option<f64>,
    pub halogen_enable_thinking: Option<bool>,
    pub halogen_max_thinking_tokens: Option<u64>,
    pub halogen_thinking_budget_message: Option<String>,
    pub halogen_thinking_answer_room: Option<u64>,
    pub halogen_drafter_default: Option<u8>,
    pub halogen_spec_group: Option<u32>,
    pub halogen_pld: Option<String>,
    pub halogen_spec_adapt: Option<String>,
    pub halogen_grammar: Option<bool>,
    pub halogen_strict_tools: Option<bool>,
    pub halogen_tokenizer_native: Option<bool>,
    pub halogen_chat_template: Option<String>,
    pub halogen_template_check: Option<String>,
    pub halogen_client_markers: Option<String>,

    pub halogen_vision_max_pixels: Option<u64>,

    pub halogen_kv_pool_fit: Option<bool>,
    pub halogen_pool_grow: Option<u8>,
    pub halogen_dn_state: Option<String>,
    pub halogen_oom_score_adj: Option<u32>,
    pub halogen_host_reserve_gib: Option<u64>,
    pub halogen_admit_chunk: Option<i64>,
    pub halogen_admit_ticks: Option<u32>,
    pub halogen_admit_splice_ms: Option<u64>,
    pub halogen_admit_splice_for: Option<String>,
    pub halogen_admit_nest: Option<bool>,
    pub halogen_admit_nest_max: Option<u32>,
    pub halogen_cache_entries: Option<u32>,
    pub halogen_cache_evict: Option<u8>,
    pub halogen_cache_lead: Option<bool>,
    pub halogen_cache_branches: Option<u32>,
    pub halogen_cache_snap3: Option<bool>,
    pub halogen_cache_full: Option<bool>,
    pub halogen_max_tok: Option<u32>,
    pub halogen_cache_inplace: Option<bool>,
    pub halogen_cache_file: Option<String>,
    pub halogen_cache_stage: Option<u8>,
    pub halogen_rope_yarn: Option<u32>,
    pub halogen_indexer_budget: Option<u32>,

    pub halogen_conc_mode: Option<String>,
    pub halogen_matmul_tuning_file: Option<String>,
    pub halogen_composable_context: Option<bool>,
    pub halogen_composable_context_floor: Option<u64>,
    pub halogen_composable_context_bytes: Option<u64>,

    pub halogen_npu_dec_resume: Option<u8>,
    pub halogen_npu_dec_entries: Option<u32>,
    pub halogen_npu_splice: Option<bool>,
    pub halogen_guard_streams: Option<u32>,
    pub halogen_guard_lag: Option<u64>,
    pub halogen_guard_final_s: Option<u64>,
    pub halogen_guard_flag: Option<f64>,

    pub halogen_cache_dir: Option<String>,
    pub halogen_cache_disk_gib: Option<u64>,
    pub halogen_cache_prune_old: Option<bool>,

    pub halogen_record_dir: Option<String>,
    pub halogen_record_gib: Option<u64>,
    pub halogen_record_days: Option<u64>,
    pub halogen_record_text: Option<String>,
    pub halogen_record_apis: Option<String>,

    /// Source file path (for debugging)
    #[serde(skip)]
    pub source_path: Option<PathBuf>,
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
    #[must_use]
    pub fn from_environment() -> Self {
        let mut config = Self::default();
        for key in CONFIG_ALLOWED_KEYS {
            let Ok(value) = std::env::var(key) else {
                continue;
            };
            let _ = loader::set_config_field(&mut config, key, &value);
        }
        config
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
                path: local_path.display().to_string(),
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

    /// Get a bool setting with precedence.
    #[must_use]
    pub fn get_bool(&self, key: &str, env_key: &str, default: bool) -> bool {
        if let Ok(val) = std::env::var(env_key) {
            return matches!(val.as_str(), "1" | "true" | "yes" | "on");
        }
        self.get_field(key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    fn get_field(&self, key: &str) -> Option<String> {
        self.field_alias(key)
            .or_else(|| self.field_core(key))
            .or_else(|| self.field_model(key))
            .or_else(|| self.field_policy(key))
            .or_else(|| self.field_image(key))
            .or_else(|| self.field_context(key))
            .or_else(|| self.field_cache(key))
            .or_else(|| self.field_speed(key))
            .or_else(|| self.field_npu(key))
            .or_else(|| self.field_disk(key))
    }

    /// The keys the short configuration file uses.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_alias(&self, key: &str) -> Option<String> {
        match key {
            "BIND_HOST" => self.bind_host.clone(),
            "PORT" => self.port.map(|v| v.to_string()),
            "MODELS_DIR" => self.models_dir.as_ref().map(|v| v.display().to_string()),
            "CHECKPOINT_SHA256" => self.checkpoint_sha256.clone(),
            "VISION_SHA256" => self.vision_sha256.clone(),
            "HALOGEN_IMAGE" => self.halogen_image.clone(),
            "HALOGEN_MODEL_ID" => self.halogen_model_id.clone(),
            "HALOGEN_CHECKPOINT" => self.halogen_checkpoint.clone(),
            "HALOGEN_API_KEY" => self.halogen_api_key.clone(),
            "HALOGEN_CTX" => self.halogen_ctx.map(|v| v.to_string()),
            "HALOGEN_KV_SLOTS" => self.halogen_kv_slots.map(|v| v.to_string()),
            "HALOGEN_KV_POOL_POSITIONS" => self.halogen_kv_pool_positions.map(|v| v.to_string()),
            "HALOGEN_KV8" => self.halogen_kv8.map(|v| v.to_string()),
            "HALOGEN_VISION_TOWER" => self.halogen_vision_tower.map(|v| v.to_string()),
            "HALOGEN_REASONING_EFFORT" => self.halogen_reasoning_effort.clone(),
            "HALOGEN_NPU_MODELS" => self.halogen_npu_models.clone(),
            "HALOGEN_NPU_HOST_FLOOR_GIB" => self
                .halogen_npu_host_floor_gib
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_EXTRA_ENV" => self.halogen_extra_env.clone(),
            "HALOGEN_INKLING_IMAGE" => self.halogen_inkling_image.clone(),
            "HALOGEN_FLINT_IMAGE" => self.halogen_flint_image.clone(),
            "HF_TOKEN" => self.hf_token.clone(),
            _ => None,
        }
    }

    /// The keys that name the model and the checkpoint.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_core(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_API_PORT" => self.halogen_api_port.map(|v| v.to_string()),
            "HALOGEN_WEB_SEARCH_URL" => self.halogen_web_search_url.clone(),
            "HALOGEN_API_KEY_FILE" => self.halogen_api_key_file.clone(),
            "HALOGEN_PORT" => self.halogen_port.map(|v| v.to_string()),
            "HALOGEN_BIND" => self.halogen_bind.clone(),
            "HALOGEN_ENGINE" => self.halogen_engine.clone(),
            "HALOGEN_ACCESS_LOG" => self.halogen_access_log.clone(),
            _ => None,
        }
    }

    /// The keys that describe the model and its tokenizer.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_model(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_DOWNLOAD" => self.halogen_download.clone(),
            "HALOGEN_MTP_DEPTH" => self.halogen_mtp_depth.map(|v| v.to_string()),
            "HALOGEN_MTP_GATE_P" => self
                .halogen_mtp_gate_p
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_SAMPLED_DEPTH" => self.halogen_sampled_depth.map(|v| v.to_string()),
            "HALOGEN_SAMPLED_GATE" => self.halogen_sampled_gate.clone(),
            "HALOGEN_MTP_HEAD" => self.halogen_mtp_head.clone(),
            "HALOGEN_GGUF_CACHE" => self.halogen_gguf_cache.clone(),
            "HALOGEN_GGUF_THREADS" => self.halogen_gguf_threads.map(|v| v.to_string()),
            "HALOGEN_CK_OVERLAY" => self.halogen_ck_overlay.clone(),
            "HALOGEN_TOKENIZER" => self.halogen_tokenizer.clone(),
            "HALOGEN_QWEN_HF_URL" => self.halogen_qwen_hf_url.clone(),
            "HALOGEN_EOS_GUARD" => self.halogen_eos_guard.map(|v| v.to_string()),
            "HALOGEN_ANSWER_GUARD" => self.halogen_answer_guard.map(|v| v.to_string()),
            "HALOGEN_TEMPLATE_UNCHECKED" => self.halogen_template_unchecked.map(|v| v.to_string()),
            _ => None,
        }
    }

    /// The keys that describe how the server answers a request.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_policy(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_MAX_TOKENS_CAP" => self.halogen_max_tokens_cap.map(|v| v.to_string()),
            "HALOGEN_KEEPALIVE_TIMEOUT" => self.halogen_keepalive_timeout.map(|v| v.to_string()),
            "HALOGEN_SSE_KEEPALIVE_S" => self.halogen_sse_keepalive_s.map(|v| v.to_string()),
            "HALOGEN_RETRY_GRACE_S" => self.halogen_retry_grace_s.map(|v| v.to_string()),
            "HALOGEN_QUEUE_TIMEOUT" => self.halogen_queue_timeout.map(|v| v.to_string()),
            "HALOGEN_MAX_TOKENS_DEFAULT" => self.halogen_max_tokens_default.map(|v| v.to_string()),
            "HALOGEN_TEMPERATURE" => self.halogen_temperature.map(|v| v.to_string()),
            "HALOGEN_TOP_P" => self.halogen_top_p.map(|v| v.to_string()),
            "HALOGEN_TOP_K" => self.halogen_top_k.map(|v| v.to_string()),
            "HALOGEN_MIN_P" => self.halogen_min_p.map(|v| v.to_string()),
            "HALOGEN_PRESENCE_PENALTY" => self.halogen_presence_penalty.map(|v| v.to_string()),
            "HALOGEN_FREQUENCY_PENALTY" => self.halogen_frequency_penalty.map(|v| v.to_string()),
            "HALOGEN_REPETITION_PENALTY" => self.halogen_repetition_penalty.map(|v| v.to_string()),
            "HALOGEN_ENABLE_THINKING" => self.halogen_enable_thinking.map(|v| v.to_string()),
            "HALOGEN_MAX_THINKING_TOKENS" => {
                self.halogen_max_thinking_tokens.map(|v| v.to_string())
            }
            "HALOGEN_THINKING_BUDGET_MESSAGE" => self.halogen_thinking_budget_message.clone(),
            "HALOGEN_THINKING_ANSWER_ROOM" => {
                self.halogen_thinking_answer_room.map(|v| v.to_string())
            }
            "HALOGEN_DRAFTER_DEFAULT" => self.halogen_drafter_default.map(|v| v.to_string()),
            "HALOGEN_SPEC_GROUP" => self.halogen_spec_group.map(|v| v.to_string()),
            "HALOGEN_PLD" => self.halogen_pld.clone(),
            "HALOGEN_SPEC_ADAPT" => self.halogen_spec_adapt.clone(),
            "HALOGEN_GRAMMAR" => self.halogen_grammar.map(|v| v.to_string()),
            "HALOGEN_STRICT_TOOLS" => self.halogen_strict_tools.map(|v| v.to_string()),
            "HALOGEN_TOKENIZER_NATIVE" => self.halogen_tokenizer_native.map(|v| v.to_string()),
            "HALOGEN_CHAT_TEMPLATE" => self.halogen_chat_template.clone(),
            "HALOGEN_TEMPLATE_CHECK" => self.halogen_template_check.clone(),
            "HALOGEN_CLIENT_MARKERS" => self.halogen_client_markers.clone(),
            _ => None,
        }
    }

    /// The keys that describe the vision tower.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_image(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_VISION_MAX_PIXELS" => self
                .halogen_vision_max_pixels
                .as_ref()
                .map(std::string::ToString::to_string),
            _ => None,
        }
    }

    /// The keys that describe the context and the concurrency.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_context(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_KV_POOL_FIT" => self
                .halogen_kv_pool_fit
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_POOL_GROW" => self
                .halogen_pool_grow
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_DN_STATE" => self.halogen_dn_state.clone(),
            "HALOGEN_OOM_SCORE_ADJ" => self
                .halogen_oom_score_adj
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_HOST_RESERVE_GIB" => self
                .halogen_host_reserve_gib
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_ADMIT_CHUNK" => self
                .halogen_admit_chunk
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_ADMIT_TICKS" => self
                .halogen_admit_ticks
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_ADMIT_SPLICE_MS" => self
                .halogen_admit_splice_ms
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_ADMIT_SPLICE_FOR" => self.halogen_admit_splice_for.clone(),
            "HALOGEN_ADMIT_NEST" => self
                .halogen_admit_nest
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_ADMIT_NEST_MAX" => self
                .halogen_admit_nest_max
                .as_ref()
                .map(std::string::ToString::to_string),
            _ => None,
        }
    }

    /// The keys that describe the prompt cache.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_cache(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_CACHE_ENTRIES" => self
                .halogen_cache_entries
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_EVICT" => self
                .halogen_cache_evict
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_LEAD" => self
                .halogen_cache_lead
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_BRANCHES" => self
                .halogen_cache_branches
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_SNAP3" => self
                .halogen_cache_snap3
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_FULL" => self
                .halogen_cache_full
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_MAX_TOK" => self
                .halogen_max_tok
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_INPLACE" => self
                .halogen_cache_inplace
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_FILE" => self.halogen_cache_file.clone(),
            "HALOGEN_CACHE_STAGE" => self
                .halogen_cache_stage
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_ROPE_YARN" => self
                .halogen_rope_yarn
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_INDEXER_BUDGET" => self
                .halogen_indexer_budget
                .as_ref()
                .map(std::string::ToString::to_string),
            _ => None,
        }
    }

    /// The keys that describe the speed levers.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_speed(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_CONC_MODE" => self.halogen_conc_mode.clone(),
            "HALOGEN_MATMUL_TUNING_FILE" => self.halogen_matmul_tuning_file.clone(),
            "HALOGEN_COMPOSABLE_CONTEXT" => self
                .halogen_composable_context
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" => self
                .halogen_composable_context_floor
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES" => self
                .halogen_composable_context_bytes
                .as_ref()
                .map(std::string::ToString::to_string),
            _ => None,
        }
    }

    /// The keys that describe the NPU sidecar.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_npu(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_NPU_DEC_RESUME" => self
                .halogen_npu_dec_resume
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_NPU_DEC_ENTRIES" => self
                .halogen_npu_dec_entries
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_NPU_SPLICE" => self
                .halogen_npu_splice
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_GUARD_STREAMS" => self
                .halogen_guard_streams
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_GUARD_LAG" => self
                .halogen_guard_lag
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_GUARD_FINAL_S" => self
                .halogen_guard_final_s
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_GUARD_FLAG" => self
                .halogen_guard_flag
                .as_ref()
                .map(std::string::ToString::to_string),
            _ => None,
        }
    }

    /// The keys that describe the prompt cache and the request records.
    ///
    /// # Arguments
    ///
    /// * `key` — the configuration key.
    ///
    /// # Returns
    ///
    /// The value the key holds, when the key belongs to this group.
    fn field_disk(&self, key: &str) -> Option<String> {
        match key {
            "HALOGEN_CACHE_DIR" => self.halogen_cache_dir.clone(),
            "HALOGEN_CACHE_DISK_GIB" => self
                .halogen_cache_disk_gib
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_CACHE_PRUNE_OLD" => self
                .halogen_cache_prune_old
                .as_ref()
                .map(std::string::ToString::to_string),

            "HALOGEN_RECORD_DIR" => self.halogen_record_dir.clone(),
            "HALOGEN_RECORD_GIB" => self
                .halogen_record_gib
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_RECORD_DAYS" => self
                .halogen_record_days
                .as_ref()
                .map(std::string::ToString::to_string),
            "HALOGEN_RECORD_TEXT" => self.halogen_record_text.clone(),
            "HALOGEN_RECORD_APIS" => self.halogen_record_apis.clone(),
            _ => None,
        }
    }

    /// Validate required fields for server start.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn validate_for_start(&self) -> AppResult<()> {
        if self.halogen_image.is_none() {
            return Err(AppError::ConfigInvalid {
                path: self
                    .source_path
                    .as_ref()
                    .map_or_default(|p| p.display().to_string()),
                reason: "HALOGEN_IMAGE not set".to_string(),
            });
        }
        if self.port.is_none() {
            return Err(AppError::ConfigInvalid {
                path: self
                    .source_path
                    .as_ref()
                    .map_or_default(|p| p.display().to_string()),
                reason: "PORT not set".to_string(),
            });
        }
        if self.bind_host.is_none() {
            return Err(AppError::ConfigInvalid {
                path: self
                    .source_path
                    .as_ref()
                    .map_or_default(|p| p.display().to_string()),
                reason: "BIND_HOST not set".to_string(),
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
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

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
