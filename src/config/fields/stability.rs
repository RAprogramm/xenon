// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Stability config fields — GPU choice, startup narration, engine watchdogs,
//! memory diagnostics.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string}
    },
    error::AppResult
};

pub struct StabilityFields;

impl StabilityFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_GPU_DEVICE",
            "HALOGEN_VERBOSE",
            "HALOGEN_STARTUP_PROGRESS",
            "HALOGEN_ENGINE_WAIT_S",
            "HALOGEN_ENGINE_WATCHDOG_S",
            "HALOGEN_ENGINE_WATCHDOG_DEFER_S",
            "HALOGEN_NEXT_TOKEN_S",
            "HALOGEN_WEIGHTS_LOCK",
            "HALOGEN_FLASH_PIN_TRUNK",
            "HALOGEN_FRAG_WARN_BLOCKS",
            "HALOGEN_FRAG_WARN_STALLS",
            "HALOGEN_DMALLOC_LOG",
            "HALOGEN_PREFILL_CANCEL",
            "HALOGEN_QSA_FORCE_SEL"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_GPU_DEVICE" => Ok(set_string(&mut config.halogen_gpu_device, value)),
            "HALOGEN_VERBOSE" => set_number(
                &mut config.halogen_verbose,
                path,
                value,
                "HALOGEN_VERBOSE",
                "u32"
            ),
            "HALOGEN_STARTUP_PROGRESS" => set_bool(
                &mut config.halogen_startup_progress,
                path,
                value,
                "HALOGEN_STARTUP_PROGRESS"
            ),
            "HALOGEN_ENGINE_WAIT_S" => set_number(
                &mut config.halogen_engine_wait_s,
                path,
                value,
                "HALOGEN_ENGINE_WAIT_S",
                "u64"
            ),
            "HALOGEN_ENGINE_WATCHDOG_S" => set_number(
                &mut config.halogen_engine_watchdog_s,
                path,
                value,
                "HALOGEN_ENGINE_WATCHDOG_S",
                "u64"
            ),
            "HALOGEN_ENGINE_WATCHDOG_DEFER_S" => set_number(
                &mut config.halogen_engine_watchdog_defer_s,
                path,
                value,
                "HALOGEN_ENGINE_WATCHDOG_DEFER_S",
                "u64"
            ),
            "HALOGEN_NEXT_TOKEN_S" => set_number(
                &mut config.halogen_next_token_s,
                path,
                value,
                "HALOGEN_NEXT_TOKEN_S",
                "u64"
            ),
            "HALOGEN_WEIGHTS_LOCK" => set_bool(
                &mut config.halogen_weights_lock,
                path,
                value,
                "HALOGEN_WEIGHTS_LOCK"
            ),
            "HALOGEN_FLASH_PIN_TRUNK" => set_bool(
                &mut config.halogen_flash_pin_trunk,
                path,
                value,
                "HALOGEN_FLASH_PIN_TRUNK"
            ),
            "HALOGEN_FRAG_WARN_BLOCKS" => set_number(
                &mut config.halogen_frag_warn_blocks,
                path,
                value,
                "HALOGEN_FRAG_WARN_BLOCKS",
                "u32"
            ),
            "HALOGEN_FRAG_WARN_STALLS" => set_number(
                &mut config.halogen_frag_warn_stalls,
                path,
                value,
                "HALOGEN_FRAG_WARN_STALLS",
                "i64"
            ),
            "HALOGEN_DMALLOC_LOG" => set_number(
                &mut config.halogen_dmalloc_log,
                path,
                value,
                "HALOGEN_DMALLOC_LOG",
                "u32"
            ),
            "HALOGEN_PREFILL_CANCEL" => set_bool(
                &mut config.halogen_prefill_cancel,
                path,
                value,
                "HALOGEN_PREFILL_CANCEL"
            ),
            "HALOGEN_QSA_FORCE_SEL" => set_bool(
                &mut config.halogen_qsa_force_sel,
                path,
                value,
                "HALOGEN_QSA_FORCE_SEL"
            ),
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_GPU_DEVICE" => get_string(&config.halogen_gpu_device),
            "HALOGEN_VERBOSE" => get_number(&config.halogen_verbose),
            "HALOGEN_STARTUP_PROGRESS" => get_bool(&config.halogen_startup_progress),
            "HALOGEN_ENGINE_WAIT_S" => get_number(&config.halogen_engine_wait_s),
            "HALOGEN_ENGINE_WATCHDOG_S" => get_number(&config.halogen_engine_watchdog_s),
            "HALOGEN_ENGINE_WATCHDOG_DEFER_S" => {
                get_number(&config.halogen_engine_watchdog_defer_s)
            }
            "HALOGEN_NEXT_TOKEN_S" => get_number(&config.halogen_next_token_s),
            "HALOGEN_WEIGHTS_LOCK" => get_bool(&config.halogen_weights_lock),
            "HALOGEN_FLASH_PIN_TRUNK" => get_bool(&config.halogen_flash_pin_trunk),
            "HALOGEN_FRAG_WARN_BLOCKS" => get_number(&config.halogen_frag_warn_blocks),
            "HALOGEN_FRAG_WARN_STALLS" => get_number(&config.halogen_frag_warn_stalls),
            "HALOGEN_DMALLOC_LOG" => get_number(&config.halogen_dmalloc_log),
            "HALOGEN_PREFILL_CANCEL" => get_bool(&config.halogen_prefill_cancel),
            "HALOGEN_QSA_FORCE_SEL" => get_bool(&config.halogen_qsa_force_sel),
            _ => None
        }
    }
}
