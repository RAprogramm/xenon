// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Model config fields — download, MTP, sampling, tokenizer, checkpoint
//! overlay, GGUF, EOS/answer guards.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    ModelFields {
        "HALOGEN_DOWNLOAD" : string => halogen_download,
        "HALOGEN_MTP_DEPTH" : u32 => halogen_mtp_depth,
        "HALOGEN_MTP_GATE_P" : number => halogen_mtp_gate_p,
        "HALOGEN_SAMPLED_DEPTH" : u32 => halogen_sampled_depth,
        "HALOGEN_SAMPLED_GATE" : string => halogen_sampled_gate,
        "HALOGEN_MTP_HEAD" : string => halogen_mtp_head,
        "HALOGEN_DF2_FILE" : string => halogen_df2_file,
        "HALOGEN_GGUF_CACHE" : string => halogen_gguf_cache,
        "HALOGEN_GGUF_THREADS" : u32 => halogen_gguf_threads,
        "HALOGEN_CK_OVERLAY" : string => halogen_ck_overlay,
        "HALOGEN_TOKENIZER" : string => halogen_tokenizer,
        "HALOGEN_QWEN_HF_URL" : string => halogen_qwen_hf_url,
        "HALOGEN_EOS_GUARD" : bool => halogen_eos_guard,
        "HALOGEN_ANSWER_GUARD" : bool => halogen_answer_guard,
        "HALOGEN_TEMPLATE_UNCHECKED" : bool => halogen_template_unchecked,
    }
}
