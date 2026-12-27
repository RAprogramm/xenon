// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The server section writers of config.env.

use super::core::{write_bool, write_commented_bool, write_commented_if_some, write_if_some};
use crate::config::Config;

/// The server address and port.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_server_section(content: &mut String, config: &Config) {
    content.push_str("# Server\n");
    write_if_some(content, "BIND_HOST", config.bind_host.as_deref());
    write_if_some(content, "PORT", config.port);
    content.push('\n');
}

/// The weights the models read from disk.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_weights_section(content: &mut String, config: &Config) {
    content.push_str("# Weights\n");
    write_if_some(
        content,
        "MODELS_DIR",
        config
            .models_dir
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
    );
    write_if_some(content, "HF_TOKEN", config.hf_token.as_deref());
    content.push('\n');
}

/// The machine behaviour the boot path and the notices read.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_behavior_section(content: &mut String, config: &Config) {
    content.push_str("# Behavior\n");
    write_bool(
        content,
        "HALOGEN_AUTOLOAD_MODEL",
        config.halogen_autoload_model
    );
    write_bool(
        content,
        "HALOGEN_START_AT_BOOT",
        config.halogen_start_at_boot
    );
    write_bool(content, "HALOGEN_NOTIFY", config.halogen_notify);
    content.push('\n');
}

/// The engine image and the model it serves.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_engine_section(content: &mut String, config: &Config) {
    content.push_str("# Engine\n");
    write_if_some(content, "HALOGEN_IMAGE", config.halogen_image.as_deref());
    write_if_some(
        content,
        "HALOGEN_MODEL_ID",
        config.halogen_model_id.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_CHECKPOINT",
        config.halogen_checkpoint.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_API_KEY",
        config.halogen_api_key.as_deref()
    );
    write_if_some(content, "HALOGEN_CTX", config.halogen_ctx);
    write_if_some(content, "HALOGEN_KV_SLOTS", config.halogen_kv_slots);
    write_if_some(
        content,
        "HALOGEN_KV_POOL_POSITIONS",
        config.halogen_kv_pool_positions
    );
    write_bool(content, "HALOGEN_KV8", config.halogen_kv8);
    write_bool(content, "HALOGEN_VISION_TOWER", config.halogen_vision_tower);
    write_if_some(
        content,
        "HALOGEN_REASONING_EFFORT",
        config.halogen_reasoning_effort.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_LOOM_PRESET",
        config.halogen_loom_preset.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_LOOM_MODE",
        config.halogen_loom_mode.as_deref()
    );
    write_bool(content, "HALOGEN_LOOM_SAMPLER", config.halogen_loom_sampler);
    write_if_some(
        content,
        "HALOGEN_NPU_MODELS",
        config.halogen_npu_models.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_NPU_DEVICE",
        config.halogen_npu_device.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_NPU_HOST_FLOOR_GIB",
        config.halogen_npu_host_floor_gib
    );
    write_if_some(
        content,
        "HALOGEN_EXTRA_ENV",
        config.halogen_extra_env.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_INKLING_IMAGE",
        config.halogen_inkling_image.as_deref()
    );
    write_if_some(
        content,
        "HALOGEN_FLINT_IMAGE",
        config.halogen_flint_image.as_deref()
    );
    content.push('\n');
}

/// The model and the tokenizer it reads.
///
/// # Arguments
///
/// * `content` — the file content to fill.
/// * `config` — the configuration to write.
pub fn write_model_section(content: &mut String, config: &Config) {
    write_commented_if_some(
        content,
        "HALOGEN_DOWNLOAD",
        config.halogen_download.as_deref()
    );
    write_commented_if_some(content, "HALOGEN_MTP_DEPTH", config.halogen_mtp_depth);
    write_commented_if_some(content, "HALOGEN_MTP_GATE_P", config.halogen_mtp_gate_p);
    write_commented_if_some(
        content,
        "HALOGEN_SAMPLED_DEPTH",
        config.halogen_sampled_depth
    );
    write_commented_if_some(
        content,
        "HALOGEN_SAMPLED_GATE",
        config.halogen_sampled_gate.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_MTP_HEAD",
        config.halogen_mtp_head.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_DF2_FILE",
        config.halogen_df2_file.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_GGUF_CACHE",
        config.halogen_gguf_cache.as_deref()
    );
    write_commented_if_some(content, "HALOGEN_GGUF_THREADS", config.halogen_gguf_threads);
    write_commented_if_some(
        content,
        "HALOGEN_CK_OVERLAY",
        config.halogen_ck_overlay.as_deref()
    );
    write_commented_if_some(
        content,
        "HALOGEN_TOKENIZER",
        config.halogen_tokenizer.as_deref()
    );
    write_commented_bool(content, "HALOGEN_EOS_GUARD", config.halogen_eos_guard);
    write_commented_bool(content, "HALOGEN_ANSWER_GUARD", config.halogen_answer_guard);
    write_commented_bool(
        content,
        "HALOGEN_TEMPLATE_UNCHECKED",
        config.halogen_template_unchecked
    );
    content.push('\n');
}
