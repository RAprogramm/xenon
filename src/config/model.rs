// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The configuration type and the accessors over its fields.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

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

    /// Engine configuration — core flags
    pub halogen_image:              Option<String>,
    pub halogen_model_id:           Option<String>,
    pub halogen_checkpoint:         Option<String>,
    pub halogen_api_key:            Option<String>,
    /// `HALOGEN_CTX` — the context length one request may run at. Unset, the
    /// engine picks the model's native context. On a Loom program package
    /// the setting rides into the container only when the user shaped it:
    /// unset, the package's preset sets the length, and the image's
    /// native-engine default never rides into a Loom program.
    pub halogen_ctx:                Option<u64>,
    /// `HALOGEN_KV_SLOTS` — the most requests the server serves at once,
    /// the rows conversations occupy; it is not the context length. On a
    /// Loom program package the setting rides only when shaped: unset, the
    /// package's preset sets the rows.
    pub halogen_kv_slots:           Option<u32>,
    /// `HALOGEN_KV_POOL_POSITIONS` — how many attention positions stay
    /// resident across all conversations; the memory knob. Distinct from
    /// `HALOGEN_KV_SLOTS` (the requests served at once) and `HALOGEN_CTX`
    /// (the length one request runs at).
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

    /// Loom program knobs — how a compiled Loom program package serves.
    ///
    /// `HALOGEN_LOOM_PRESET` names one of the package's presets; unset
    /// takes the card's default.
    pub halogen_loom_preset:  Option<String>,
    /// `HALOGEN_LOOM_MODE` picks how the conversation is handled: `native`
    /// sends it through the package's own chat path, `token` keeps
    /// halogen's template and tokenizer; unset picks per the package.
    pub halogen_loom_mode:    Option<String>,
    /// `HALOGEN_LOOM_SAMPLER` is the sampler overlay for penalties,
    /// `logit_bias`, `min_p`, and JSON-schema output; on by default, `0`
    /// serves the package as shipped and refuses those controls by name.
    pub halogen_loom_sampler: Option<bool>,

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

    /// The cache folder on disk — where the server writes the cache it saves,
    /// so a conversation picks up where it was after a restart.
    ///
    /// `HALOGEN_CACHE_DIR` names a mounted folder; the folder mounts writable
    /// at `/cache`. Unset, the cache lives in memory only. A Loom program
    /// saves its prefix cache into the same folder.
    pub halogen_cache_dir:       Option<String>,
    /// `HALOGEN_CACHE_DISK_GIB` — the size bound of the folder
    /// `HALOGEN_CACHE_DIR` names, in GiB: 64 by default, `0` unbounded. The
    /// server removes saves to stay under it. It bounds that folder, nothing
    /// else on the machine.
    pub halogen_cache_disk_gib:  Option<u64>,
    /// `HALOGEN_CACHE_PRUNE_OLD` — whether the server removes the folders of
    /// the older versions and settings at startup: off by default, so an
    /// update leaves the previous folder behind and a rollback finds its
    /// cache warm. Set it only when no other server shares the folder.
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

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::*;
    use crate::error::AppError;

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

// === cargo-quality: generated submodules ===
mod access;
