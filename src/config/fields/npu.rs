// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! NPU config fields — decoder resume, decoder entries, splice, guards.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, set_bool, set_number},
    },
    error::AppResult,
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
                "u8",
            ),
            "HALOGEN_NPU_DEC_ENTRIES" => set_number(
                &mut config.halogen_npu_dec_entries,
                path,
                value,
                "HALOGEN_NPU_DEC_ENTRIES",
                "u32",
            ),
            "HALOGEN_NPU_SPLICE" => set_bool(
                &mut config.halogen_npu_splice,
                path,
                value,
                "HALOGEN_NPU_SPLICE",
            ),
            "HALOGEN_GUARD_STREAMS" => set_number(
                &mut config.halogen_guard_streams,
                path,
                value,
                "HALOGEN_GUARD_STREAMS",
                "u32",
            ),
            "HALOGEN_GUARD_LAG" => set_number(
                &mut config.halogen_guard_lag,
                path,
                value,
                "HALOGEN_GUARD_LAG",
                "u64",
            ),
            "HALOGEN_GUARD_FINAL_S" => set_number(
                &mut config.halogen_guard_final_s,
                path,
                value,
                "HALOGEN_GUARD_FINAL_S",
                "u64",
            ),
            "HALOGEN_GUARD_FLAG" => set_number(
                &mut config.halogen_guard_flag,
                path,
                value,
                "HALOGEN_GUARD_FLAG",
                "number",
            ),
            _ => Ok(false),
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
            _ => None,
        }
    }
}
