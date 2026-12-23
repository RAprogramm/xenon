// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The configuration type and the accessors over its fields.

use std::{
    env::var,
    path::{Path, PathBuf}
};

use serde::{Deserialize, Serialize};

use crate::{
    config::{fields, loader},
    error::{AppError, AppResult}
};

/// Configuration loaded from config.env with environment variable overrides.
///
/// The fields follow FLAGS.md. The groups are networking, model and tokenizer,
/// request policy, images, context and concurrency, speed levers, the NPU
/// sidecar, the prompt cache on disk, the request records, and the shorthand
/// aliases `config.env` uses.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    /// The host address and port the published server binds (`BIND_HOST` and
    /// `PORT`, distinct from the engine's own `HALOGEN_BIND` and ports).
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

    /// Machine behaviour — autoload the model at start (on by default),
    /// start at boot, desktop notices
    pub halogen_autoload_model: Option<bool>,
    pub halogen_start_at_boot:  Option<bool>,
    pub halogen_notify:         Option<bool>,

    /// Hugging Face token
    pub hf_token: Option<String>,

    pub halogen_api_port:           Option<u16>,
    pub halogen_web_search_url:     Option<String>,
    pub halogen_api_key_file:       Option<String>,
    pub halogen_port:               Option<u16>,
    pub halogen_bind:               Option<String>,
    pub halogen_engine:             Option<String>,
    pub halogen_access_log:         Option<String>,
    pub halogen_cors_allow_origins: Option<String>,
    pub halogen_cors_allow_headers: Option<String>,

    pub halogen_download:           Option<String>,
    pub halogen_mtp_depth:          Option<u32>,
    pub halogen_mtp_gate_p:         Option<f64>,
    pub halogen_sampled_depth:      Option<u32>,
    pub halogen_sampled_gate:       Option<String>,
    pub halogen_mtp_head:           Option<String>,
    pub halogen_df2_file:           Option<String>,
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
    pub halogen_schema_lenient:          Option<bool>,
    pub halogen_schema_int_bounds:       Option<bool>,
    pub halogen_tool_defer:              Option<bool>,
    pub halogen_enable_thinking:         Option<bool>,
    pub halogen_max_thinking_tokens:     Option<u64>,
    pub halogen_thinking_budget_message: Option<String>,
    pub halogen_thinking_answer_room:    Option<u64>,
    pub halogen_think_presence_penalty:  Option<f64>,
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
    pub halogen_oom_score_adj:    Option<i32>,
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
    pub halogen_prompt_cache:             Option<u32>,
    pub halogen_prefill_chunk:            Option<u32>,
    pub halogen_prefill_keep_trunk:       Option<bool>,
    pub halogen_ngram_prewarm:            Option<bool>,
    pub halogen_ngram_gather_threads:     Option<u32>,

    pub halogen_npu_dec_resume:  Option<u8>,
    pub halogen_npu_dec_entries: Option<u32>,
    pub halogen_npu_splice:      Option<bool>,
    pub halogen_guard_streams:   Option<u32>,
    pub halogen_guard_lag:       Option<u64>,
    pub halogen_guard_final_s:   Option<u64>,
    pub halogen_guard_flag:      Option<f64>,
    pub halogen_npu_with_gpu:    Option<bool>,
    pub halogen_npu_verify:      Option<bool>,
    pub halogen_npu_emb_batch:   Option<bool>,
    pub halogen_agent_guard:     Option<String>,
    pub halogen_npu_queue:       Option<u32>,
    pub halogen_npu_restarts:    Option<u32>,
    pub halogen_npu_kill_s:      Option<u64>,
    pub halogen_npu_stall_s:     Option<u64>,

    pub halogen_gpu_device:              Option<String>,
    pub halogen_verbose:                 Option<u32>,
    pub halogen_startup_progress:        Option<bool>,
    pub halogen_engine_wait_s:           Option<u64>,
    pub halogen_engine_watchdog_s:       Option<u64>,
    pub halogen_engine_watchdog_defer_s: Option<u64>,
    pub halogen_next_token_s:            Option<u64>,
    pub halogen_weights_lock:            Option<bool>,
    pub halogen_flash_pin_trunk:         Option<bool>,
    pub halogen_frag_warn_blocks:        Option<u32>,
    pub halogen_frag_warn_stalls:        Option<i64>,
    pub halogen_dmalloc_log:             Option<u32>,
    pub halogen_prefill_cancel:          Option<bool>,
    pub halogen_qsa_force_sel:           Option<bool>,

    pub halogen_fork:         Option<bool>,
    pub halogen_fork_handles: Option<u32>,
    pub halogen_fork_ttl_s:   Option<u64>,
    pub halogen_fork_gib:     Option<u64>,
    pub halogen_fork_map:     Option<String>,

    pub halogen_cache_dir:       Option<String>,
    pub halogen_cache_disk_gib:  Option<u64>,
    pub halogen_cache_prune_old: Option<bool>,

    pub halogen_record_dir:  Option<String>,
    pub halogen_record_gib:  Option<u64>,
    pub halogen_record_days: Option<u64>,
    pub halogen_record_text: Option<String>,
    pub halogen_record_apis: Option<String>,

    /// The widget refresh intervals in seconds
    pub widget_open_secs:   Option<u64>,
    pub widget_closed_secs: Option<u64>,

    /// The voice and research settings: the wake word the daemon answers
    /// to, the speaking voice, whether learn researches the upstream, and
    /// the analyst model
    pub wake_word: Option<String>,
    pub voice:     Option<String>,

    /// The audio devices the voice loop pins by name, and the language
    /// the transcription is asked for
    pub voice_input_device:  Option<String>,
    pub voice_output_device: Option<String>,
    pub asr_language:        Option<String>,

    /// The seconds the assistant stays open for a follow-up after a
    /// reply; zero keeps the dialogue open until the stop word
    pub follow_up_secs:   Option<u64>,
    /// The silence that puts the daemon to sleep; the wake word wakes it.
    pub voice_sleep_secs: Option<u64>,

    /// The patience after the last word before the turn ends, and whether
    /// a person talking over the reply cuts it off
    pub voice_silence_ms:    Option<u64>,
    pub voice_min_record_ms: Option<u64>,
    pub barge_in:            Option<bool>,
    pub barge_delay_ms:      Option<u64>,
    pub learn_upstream:      Option<bool>,
    pub learn_analyst:       Option<String>,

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
        for key in fields::all_keys() {
            let Ok(value) = var(key) else {
                continue;
            };
            loader::set_config_field(&mut config, key, &value, "environment")?;
        }
        Ok(config)
    }

    /// Load config from file with environment variable precedence.
    ///
    /// The strict entry: an unknown key fails the load. The machine-level
    /// file loads through [`Config::load_ignoring_unknown_keys`] instead —
    /// a key this build cannot use warns and is skipped.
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

    /// Get a setting with precedence: env var > config file > default.
    pub fn get<T: std::str::FromStr>(&self, key: &str, env_key: &str, default: T) -> T {
        if let Ok(val) = var(env_key)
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
        if let Ok(val) = var(env_key)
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

    /// The port the engine answers on when the configuration names none.
    pub const DEFAULT_PORT: u16 = 8731;

    /// The port the server listens on.
    #[must_use]
    pub fn server_port(&self) -> u16 {
        self.get::<u16>("PORT", "PORT", Self::DEFAULT_PORT)
    }

    /// The key clients present, empty when the server answers without one.
    #[must_use]
    pub fn api_key_or_empty(&self) -> String {
        self.halogen_api_key.clone().unwrap_or_default()
    }

    /// Get a bool setting with precedence.
    #[must_use]
    pub fn get_bool(&self, key: &str, env_key: &str, default: bool) -> bool {
        if let Ok(val) = var(env_key) {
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
        fields::try_get_all(self, key)
    }

    fn config_invalid(&self, reason: &str) -> AppError {
        AppError::ConfigInvalid {
            path:   self
                .source_path
                .as_ref()
                .map_or_default(|p| p.display().to_string()),
            reason: reason.to_string()
        }
    }

    /// The engine image the configuration names.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration holds no image.
    pub fn configured_image(&self) -> AppResult<String> {
        self.halogen_image
            .clone()
            .ok_or_else(|| self.config_invalid("HALOGEN_IMAGE not set"))
    }

    /// The weights folder the configuration names.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration holds no folder.
    pub fn configured_models_dir(&self) -> AppResult<PathBuf> {
        self.models_dir
            .clone()
            .ok_or_else(|| self.config_invalid("MODELS_DIR not set"))
    }

    /// The file the configuration was read from.
    ///
    /// # Errors
    ///
    /// Returns an error when the configuration names no file.
    pub fn configured_source_path(&self) -> AppResult<&Path> {
        self.source_path
            .as_deref()
            .ok_or_else(|| AppError::ConfigInvalid {
                path:   "unknown".to_string(),
                reason: "the configuration has no source path".to_string()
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
            return Err(self.config_invalid("PORT not set"));
        }
        if self.bind_host.is_none() {
            return Err(self.config_invalid("BIND_HOST not set"));
        }
        Ok(())
    }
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
    fn a_key_the_configuration_omits_reads_as_empty() {
        let mut config = Config::default();
        assert_eq!(config.api_key_or_empty(), "");
        config.halogen_api_key = Some("secret".to_string());
        assert_eq!(config.api_key_or_empty(), "secret");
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
