// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The runtime section writers of config.env.

use super::core::{write_commented_bool, write_commented_if_some};
use crate::config::Config;

/// The context and the prompt cache.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_context_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_POOL_GROW",
        config.halogen_pool_grow.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_DN_STATE",
        config.halogen_dn_state.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_OOM_SCORE_ADJ",
        config
            .halogen_oom_score_adj
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_HOST_RESERVE_GIB",
        config
            .halogen_host_reserve_gib
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_ADMIT_CHUNK",
        config.halogen_admit_chunk.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_ADMIT_TICKS",
        config.halogen_admit_ticks.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_ADMIT_SPLICE_MS",
        config
            .halogen_admit_splice_ms
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_ADMIT_SPLICE_FOR",
        config.halogen_admit_splice_for.as_deref()
    );
    write_commented_bool(content, "HALOGEN_ADMIT_NEST", config.halogen_admit_nest);
    write_commented_if_some(
        content,
        "HALOGEN_ADMIT_NEST_MAX",
        config
            .halogen_admit_nest_max
            .map(|v| v.to_string())
            .as_deref()
    );
}

/// The prompt cache.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_cache_section(content: &mut String, config: &Config) {
    write_commented_bool(content, "HALOGEN_KV_POOL_FIT", config.halogen_kv_pool_fit);
    write_commented_if_some(
        content,
        "HALOGEN_CACHE_ENTRIES",
        config
            .halogen_cache_entries
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_CACHE_EVICT",
        config.halogen_cache_evict.map(|v| v.to_string()).as_deref()
    );
    write_commented_bool(content, "HALOGEN_CACHE_LEAD", config.halogen_cache_lead);
    write_commented_if_some(
        content,
        "HALOGEN_CACHE_BRANCHES",
        config
            .halogen_cache_branches
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_bool(content, "HALOGEN_CACHE_SNAP3", config.halogen_cache_snap3);
    write_commented_bool(content, "HALOGEN_CACHE_FULL", config.halogen_cache_full);
    write_commented_if_some(
        content,
        "HALOGEN_MAX_TOK",
        config.halogen_max_tok.map(|v| v.to_string()).as_deref()
    );
    write_commented_bool(
        content,
        "HALOGEN_CACHE_INPLACE",
        config.halogen_cache_inplace
    );
    write_commented_if_some(
        content,
        "HALOGEN_CACHE_FILE",
        config.halogen_cache_file.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_CACHE_STAGE",
        config.halogen_cache_stage.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_ROPE_YARN",
        config.halogen_rope_yarn.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_INDEXER_BUDGET",
        config
            .halogen_indexer_budget
            .map(|v| v.to_string())
            .as_deref()
    );
    content.push('\n');
}

/// The speed levers.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_speed_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_CONC_MODE",
        config.halogen_conc_mode.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_MATMUL_TUNING_FILE",
        config.halogen_matmul_tuning_file.as_deref()
    );
    write_commented_bool(
        content,
        "HALOGEN_COMPOSABLE_CONTEXT",
        config.halogen_composable_context
    );
    write_commented_if_some(
        content,
        "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
        config
            .halogen_composable_context_floor
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_COMPOSABLE_CONTEXT_BYTES",
        config
            .halogen_composable_context_bytes
            .map(|v| v.to_string())
            .as_deref()
    );
    content.push('\n');
}

/// The NPU sidecar.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_npu_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_NPU_DEC_RESUME",
        config
            .halogen_npu_dec_resume
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_NPU_DEC_ENTRIES",
        config
            .halogen_npu_dec_entries
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_bool(content, "HALOGEN_NPU_SPLICE", config.halogen_npu_splice);
    write_commented_if_some(
        content,
        "HALOGEN_GUARD_STREAMS",
        config
            .halogen_guard_streams
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_GUARD_LAG",
        config.halogen_guard_lag.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_GUARD_FINAL_S",
        config
            .halogen_guard_final_s
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_GUARD_FLAG",
        config.halogen_guard_flag.map(|v| v.to_string()).as_deref()
    );
    content.push('\n');
}

/// The prompt cache on disk and the request records.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_disk_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_CACHE_DIR",
        config.halogen_cache_dir.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_CACHE_DISK_GIB",
        config
            .halogen_cache_disk_gib
            .map(|v| v.to_string())
            .as_deref()
    );
    write_commented_bool(
        content,
        "HALOGEN_CACHE_PRUNE_OLD",
        config.halogen_cache_prune_old
    );
    content.push('\n');

    write_commented_if_some(
        content,
        "HALOGEN_RECORD_DIR",
        config.halogen_record_dir.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_RECORD_GIB",
        config.halogen_record_gib.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_RECORD_DAYS",
        config.halogen_record_days.map(|v| v.to_string()).as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_RECORD_TEXT",
        config.halogen_record_text.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_RECORD_APIS",
        config.halogen_record_apis.as_deref()
    );
}
