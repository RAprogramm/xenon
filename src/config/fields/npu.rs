// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU config fields — decoder resume, decoder entries, splice, guards,
//! queues, agent guard.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string}
    },
    error::AppResult
};

pub struct NpuFields;

impl NpuFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_NPU_DEC_RESUME",
            "HALOGEN_NPU_DEC_ENTRIES",
            "HALOGEN_NPU_SPLICE",
            "HALOGEN_GUARD_STREAMS",
            "HALOGEN_GUARD_LAG",
            "HALOGEN_GUARD_FINAL_S",
            "HALOGEN_GUARD_FLAG",
            "HALOGEN_NPU_WITH_GPU",
            "HALOGEN_NPU_VERIFY",
            "HALOGEN_NPU_EMB_BATCH",
            "HALOGEN_AGENT_GUARD",
            "HALOGEN_NPU_QUEUE",
            "HALOGEN_NPU_RESTARTS",
            "HALOGEN_NPU_KILL_S",
            "HALOGEN_NPU_STALL_S"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_NPU_DEC_RESUME" => set_number(
                &mut config.halogen_npu_dec_resume,
                path,
                value,
                "HALOGEN_NPU_DEC_RESUME",
                "u8"
            ),
            "HALOGEN_NPU_DEC_ENTRIES" => set_number(
                &mut config.halogen_npu_dec_entries,
                path,
                value,
                "HALOGEN_NPU_DEC_ENTRIES",
                "u32"
            ),
            "HALOGEN_NPU_SPLICE" => set_bool(
                &mut config.halogen_npu_splice,
                path,
                value,
                "HALOGEN_NPU_SPLICE"
            ),
            "HALOGEN_GUARD_STREAMS" => set_number(
                &mut config.halogen_guard_streams,
                path,
                value,
                "HALOGEN_GUARD_STREAMS",
                "u32"
            ),
            "HALOGEN_GUARD_LAG" => set_number(
                &mut config.halogen_guard_lag,
                path,
                value,
                "HALOGEN_GUARD_LAG",
                "u64"
            ),
            "HALOGEN_GUARD_FINAL_S" => set_number(
                &mut config.halogen_guard_final_s,
                path,
                value,
                "HALOGEN_GUARD_FINAL_S",
                "u64"
            ),
            "HALOGEN_GUARD_FLAG" => set_number(
                &mut config.halogen_guard_flag,
                path,
                value,
                "HALOGEN_GUARD_FLAG",
                "number"
            ),
            "HALOGEN_NPU_WITH_GPU" => set_bool(
                &mut config.halogen_npu_with_gpu,
                path,
                value,
                "HALOGEN_NPU_WITH_GPU"
            ),
            "HALOGEN_NPU_VERIFY" => set_bool(
                &mut config.halogen_npu_verify,
                path,
                value,
                "HALOGEN_NPU_VERIFY"
            ),
            "HALOGEN_NPU_EMB_BATCH" => set_bool(
                &mut config.halogen_npu_emb_batch,
                path,
                value,
                "HALOGEN_NPU_EMB_BATCH"
            ),
            "HALOGEN_AGENT_GUARD" => Ok(set_string(&mut config.halogen_agent_guard, value)),
            "HALOGEN_NPU_QUEUE" => set_number(
                &mut config.halogen_npu_queue,
                path,
                value,
                "HALOGEN_NPU_QUEUE",
                "u32"
            ),
            "HALOGEN_NPU_RESTARTS" => set_number(
                &mut config.halogen_npu_restarts,
                path,
                value,
                "HALOGEN_NPU_RESTARTS",
                "u32"
            ),
            "HALOGEN_NPU_KILL_S" => set_number(
                &mut config.halogen_npu_kill_s,
                path,
                value,
                "HALOGEN_NPU_KILL_S",
                "u64"
            ),
            "HALOGEN_NPU_STALL_S" => set_number(
                &mut config.halogen_npu_stall_s,
                path,
                value,
                "HALOGEN_NPU_STALL_S",
                "u64"
            ),
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_NPU_DEC_RESUME" => get_number(&config.halogen_npu_dec_resume),
            "HALOGEN_NPU_DEC_ENTRIES" => get_number(&config.halogen_npu_dec_entries),
            "HALOGEN_NPU_SPLICE" => get_bool(&config.halogen_npu_splice),
            "HALOGEN_GUARD_STREAMS" => get_number(&config.halogen_guard_streams),
            "HALOGEN_GUARD_LAG" => get_number(&config.halogen_guard_lag),
            "HALOGEN_GUARD_FINAL_S" => get_number(&config.halogen_guard_final_s),
            "HALOGEN_GUARD_FLAG" => get_number(&config.halogen_guard_flag),
            "HALOGEN_NPU_WITH_GPU" => get_bool(&config.halogen_npu_with_gpu),
            "HALOGEN_NPU_VERIFY" => get_bool(&config.halogen_npu_verify),
            "HALOGEN_NPU_EMB_BATCH" => get_bool(&config.halogen_npu_emb_batch),
            "HALOGEN_AGENT_GUARD" => get_string(&config.halogen_agent_guard),
            "HALOGEN_NPU_QUEUE" => get_number(&config.halogen_npu_queue),
            "HALOGEN_NPU_RESTARTS" => get_number(&config.halogen_npu_restarts),
            "HALOGEN_NPU_KILL_S" => get_number(&config.halogen_npu_kill_s),
            "HALOGEN_NPU_STALL_S" => get_number(&config.halogen_npu_stall_s),
            _ => None
        }
    }
}
