// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Context config fields — KV pool, DN state, OOM score, host reserve, admit.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string},
    },
    error::AppResult,
};

pub struct ContextFields;

impl ContextFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_KV_POOL_FIT",
            "HALOGEN_POOL_GROW",
            "HALOGEN_DN_STATE",
            "HALOGEN_OOM_SCORE_ADJ",
            "HALOGEN_HOST_RESERVE_GIB",
            "HALOGEN_ADMIT_CHUNK",
            "HALOGEN_ADMIT_TICKS",
            "HALOGEN_ADMIT_SPLICE_MS",
            "HALOGEN_ADMIT_SPLICE_FOR",
            "HALOGEN_ADMIT_NEST",
            "HALOGEN_ADMIT_NEST_MAX",
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_KV_POOL_FIT" => set_bool(
                &mut config.halogen_kv_pool_fit,
                path,
                value,
                "HALOGEN_KV_POOL_FIT",
            ),
            "HALOGEN_POOL_GROW" => set_number(
                &mut config.halogen_pool_grow,
                path,
                value,
                "HALOGEN_POOL_GROW",
                "u8",
            ),
            "HALOGEN_DN_STATE" => Ok(set_string(&mut config.halogen_dn_state, value)),
            "HALOGEN_OOM_SCORE_ADJ" => set_number(
                &mut config.halogen_oom_score_adj,
                path,
                value,
                "HALOGEN_OOM_SCORE_ADJ",
                "i32",
            ),
            "HALOGEN_HOST_RESERVE_GIB" => set_number(
                &mut config.halogen_host_reserve_gib,
                path,
                value,
                "HALOGEN_HOST_RESERVE_GIB",
                "u64",
            ),
            "HALOGEN_ADMIT_CHUNK" => set_number(
                &mut config.halogen_admit_chunk,
                path,
                value,
                "HALOGEN_ADMIT_CHUNK",
                "i64",
            ),
            "HALOGEN_ADMIT_TICKS" => set_number(
                &mut config.halogen_admit_ticks,
                path,
                value,
                "HALOGEN_ADMIT_TICKS",
                "u32",
            ),
            "HALOGEN_ADMIT_SPLICE_MS" => set_number(
                &mut config.halogen_admit_splice_ms,
                path,
                value,
                "HALOGEN_ADMIT_SPLICE_MS",
                "u64",
            ),
            "HALOGEN_ADMIT_SPLICE_FOR" => {
                Ok(set_string(&mut config.halogen_admit_splice_for, value))
            }
            "HALOGEN_ADMIT_NEST" => set_bool(
                &mut config.halogen_admit_nest,
                path,
                value,
                "HALOGEN_ADMIT_NEST",
            ),
            "HALOGEN_ADMIT_NEST_MAX" => set_number(
                &mut config.halogen_admit_nest_max,
                path,
                value,
                "HALOGEN_ADMIT_NEST_MAX",
                "u32",
            ),
            _ => Ok(false),
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_KV_POOL_FIT" => get_bool(&config.halogen_kv_pool_fit),
            "HALOGEN_POOL_GROW" => get_number(&config.halogen_pool_grow),
            "HALOGEN_DN_STATE" => get_string(&config.halogen_dn_state),
            "HALOGEN_OOM_SCORE_ADJ" => get_number(&config.halogen_oom_score_adj),
            "HALOGEN_HOST_RESERVE_GIB" => get_number(&config.halogen_host_reserve_gib),
            "HALOGEN_ADMIT_CHUNK" => get_number(&config.halogen_admit_chunk),
            "HALOGEN_ADMIT_TICKS" => get_number(&config.halogen_admit_ticks),
            "HALOGEN_ADMIT_SPLICE_MS" => get_number(&config.halogen_admit_splice_ms),
            "HALOGEN_ADMIT_SPLICE_FOR" => get_string(&config.halogen_admit_splice_for),
            "HALOGEN_ADMIT_NEST" => get_bool(&config.halogen_admit_nest),
            "HALOGEN_ADMIT_NEST_MAX" => get_number(&config.halogen_admit_nest_max),
            _ => None,
        }
    }
}
