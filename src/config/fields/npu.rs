// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! NPU config fields — decoder resume, decoder entries, splice, guards,
//! queues, agent guard.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    NpuFields {
        "HALOGEN_NPU_DEC_RESUME" : u8 => halogen_npu_dec_resume,
        "HALOGEN_NPU_DEC_ENTRIES" : u32 => halogen_npu_dec_entries,
        "HALOGEN_NPU_SPLICE" : bool => halogen_npu_splice,
        "HALOGEN_GUARD_STREAMS" : u32 => halogen_guard_streams,
        "HALOGEN_GUARD_LAG" : u64 => halogen_guard_lag,
        "HALOGEN_GUARD_FINAL_S" : u64 => halogen_guard_final_s,
        "HALOGEN_GUARD_FLAG" : number => halogen_guard_flag,
        "HALOGEN_NPU_WITH_GPU" : bool => halogen_npu_with_gpu,
        "HALOGEN_NPU_VERIFY" : bool => halogen_npu_verify,
        "HALOGEN_NPU_EMB_BATCH" : bool => halogen_npu_emb_batch,
        "HALOGEN_AGENT_GUARD" : string => halogen_agent_guard,
        "HALOGEN_NPU_QUEUE" : u32 => halogen_npu_queue,
        "HALOGEN_NPU_RESTARTS" : u32 => halogen_npu_restarts,
        "HALOGEN_NPU_KILL_S" : u64 => halogen_npu_kill_s,
        "HALOGEN_NPU_STALL_S" : u64 => halogen_npu_stall_s,
    }
}
