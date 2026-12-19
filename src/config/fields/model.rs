// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Model config fields — download, MTP, sampling, tokenizer, checkpoint
//! overlay, GGUF, EOS/answer guards.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string}
    },
    error::AppResult
};

pub struct ModelFields;

impl ModelFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_DOWNLOAD",
            "HALOGEN_MTP_DEPTH",
            "HALOGEN_MTP_GATE_P",
            "HALOGEN_SAMPLED_DEPTH",
            "HALOGEN_SAMPLED_GATE",
            "HALOGEN_MTP_HEAD",
            "HALOGEN_DF2_FILE",
            "HALOGEN_GGUF_CACHE",
            "HALOGEN_GGUF_THREADS",
            "HALOGEN_CK_OVERLAY",
            "HALOGEN_TOKENIZER",
            "HALOGEN_QWEN_HF_URL",
            "HALOGEN_EOS_GUARD",
            "HALOGEN_ANSWER_GUARD",
            "HALOGEN_TEMPLATE_UNCHECKED"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_DOWNLOAD" => Ok(set_string(&mut config.halogen_download, value)),
            "HALOGEN_MTP_DEPTH" => set_number(
                &mut config.halogen_mtp_depth,
                path,
                value,
                "HALOGEN_MTP_DEPTH",
                "u32"
            ),
            "HALOGEN_MTP_GATE_P" => set_number(
                &mut config.halogen_mtp_gate_p,
                path,
                value,
                "HALOGEN_MTP_GATE_P",
                "number"
            ),
            "HALOGEN_SAMPLED_DEPTH" => set_number(
                &mut config.halogen_sampled_depth,
                path,
                value,
                "HALOGEN_SAMPLED_DEPTH",
                "u32"
            ),
            "HALOGEN_SAMPLED_GATE" => Ok(set_string(&mut config.halogen_sampled_gate, value)),
            "HALOGEN_MTP_HEAD" => Ok(set_string(&mut config.halogen_mtp_head, value)),
            "HALOGEN_DF2_FILE" => Ok(set_string(&mut config.halogen_df2_file, value)),
            "HALOGEN_GGUF_CACHE" => Ok(set_string(&mut config.halogen_gguf_cache, value)),
            "HALOGEN_GGUF_THREADS" => set_number(
                &mut config.halogen_gguf_threads,
                path,
                value,
                "HALOGEN_GGUF_THREADS",
                "u32"
            ),
            "HALOGEN_CK_OVERLAY" => Ok(set_string(&mut config.halogen_ck_overlay, value)),
            "HALOGEN_TOKENIZER" => Ok(set_string(&mut config.halogen_tokenizer, value)),
            "HALOGEN_QWEN_HF_URL" => Ok(set_string(&mut config.halogen_qwen_hf_url, value)),
            "HALOGEN_EOS_GUARD" => set_bool(
                &mut config.halogen_eos_guard,
                path,
                value,
                "HALOGEN_EOS_GUARD"
            ),
            "HALOGEN_ANSWER_GUARD" => set_bool(
                &mut config.halogen_answer_guard,
                path,
                value,
                "HALOGEN_ANSWER_GUARD"
            ),
            "HALOGEN_TEMPLATE_UNCHECKED" => set_bool(
                &mut config.halogen_template_unchecked,
                path,
                value,
                "HALOGEN_TEMPLATE_UNCHECKED"
            ),
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_DOWNLOAD" => get_string(&config.halogen_download),
            "HALOGEN_MTP_DEPTH" => get_number(&config.halogen_mtp_depth),
            "HALOGEN_MTP_GATE_P" => get_number(&config.halogen_mtp_gate_p),
            "HALOGEN_SAMPLED_DEPTH" => get_number(&config.halogen_sampled_depth),
            "HALOGEN_SAMPLED_GATE" => get_string(&config.halogen_sampled_gate),
            "HALOGEN_MTP_HEAD" => get_string(&config.halogen_mtp_head),
            "HALOGEN_DF2_FILE" => get_string(&config.halogen_df2_file),
            "HALOGEN_GGUF_CACHE" => get_string(&config.halogen_gguf_cache),
            "HALOGEN_GGUF_THREADS" => get_number(&config.halogen_gguf_threads),
            "HALOGEN_CK_OVERLAY" => get_string(&config.halogen_ck_overlay),
            "HALOGEN_TOKENIZER" => get_string(&config.halogen_tokenizer),
            "HALOGEN_QWEN_HF_URL" => get_string(&config.halogen_qwen_hf_url),
            "HALOGEN_EOS_GUARD" => get_bool(&config.halogen_eos_guard),
            "HALOGEN_ANSWER_GUARD" => get_bool(&config.halogen_answer_guard),
            "HALOGEN_TEMPLATE_UNCHECKED" => get_bool(&config.halogen_template_unchecked),
            _ => None
        }
    }
}
