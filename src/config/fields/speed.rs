// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Speed config fields — concurrency mode, matmul tuning, composable context,
//! prompt cache, prefill, ngram lookup.

use crate::{
    config::{
        Config,
        fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
    },
    error::AppResult
};

pub struct SpeedFields;

impl SpeedFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_CONC_MODE",
            "HALOGEN_MATMUL_TUNING_FILE",
            "HALOGEN_COMPOSABLE_CONTEXT",
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES",
            "HALOGEN_PROMPT_CACHE",
            "HALOGEN_PREFILL_CHUNK",
            "HALOGEN_PREFILL_KEEP_TRUNK",
            "HALOGEN_NGRAM_PREWARM",
            "HALOGEN_NGRAM_GATHER_THREADS"
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_CONC_MODE" => Ok(set_string(&mut config.halogen_conc_mode, value)),
            "HALOGEN_MATMUL_TUNING_FILE" => {
                Ok(set_string(&mut config.halogen_matmul_tuning_file, value))
            }
            "HALOGEN_COMPOSABLE_CONTEXT" => set_bool(
                &mut config.halogen_composable_context,
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT"
            ),
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" => set_number(
                &mut config.halogen_composable_context_floor,
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT_FLOOR",
                "u64"
            ),
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES" => set_number(
                &mut config.halogen_composable_context_bytes,
                path,
                value,
                "HALOGEN_COMPOSABLE_CONTEXT_BYTES",
                "u64"
            ),
            "HALOGEN_PROMPT_CACHE" => set_number(
                &mut config.halogen_prompt_cache,
                path,
                value,
                "HALOGEN_PROMPT_CACHE",
                "u32"
            ),
            "HALOGEN_PREFILL_CHUNK" => set_number(
                &mut config.halogen_prefill_chunk,
                path,
                value,
                "HALOGEN_PREFILL_CHUNK",
                "u32"
            ),
            "HALOGEN_PREFILL_KEEP_TRUNK" => set_bool(
                &mut config.halogen_prefill_keep_trunk,
                path,
                value,
                "HALOGEN_PREFILL_KEEP_TRUNK"
            ),
            "HALOGEN_NGRAM_PREWARM" => set_bool(
                &mut config.halogen_ngram_prewarm,
                path,
                value,
                "HALOGEN_NGRAM_PREWARM"
            ),
            "HALOGEN_NGRAM_GATHER_THREADS" => set_number(
                &mut config.halogen_ngram_gather_threads,
                path,
                value,
                "HALOGEN_NGRAM_GATHER_THREADS",
                "u32"
            ),
            _ => Ok(false)
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_CONC_MODE" => string_text(&config.halogen_conc_mode),
            "HALOGEN_MATMUL_TUNING_FILE" => string_text(&config.halogen_matmul_tuning_file),
            "HALOGEN_COMPOSABLE_CONTEXT" => bool_text(&config.halogen_composable_context),
            "HALOGEN_COMPOSABLE_CONTEXT_FLOOR" => {
                number_text(&config.halogen_composable_context_floor)
            }
            "HALOGEN_COMPOSABLE_CONTEXT_BYTES" => {
                number_text(&config.halogen_composable_context_bytes)
            }
            "HALOGEN_PROMPT_CACHE" => number_text(&config.halogen_prompt_cache),
            "HALOGEN_PREFILL_CHUNK" => number_text(&config.halogen_prefill_chunk),
            "HALOGEN_PREFILL_KEEP_TRUNK" => bool_text(&config.halogen_prefill_keep_trunk),
            "HALOGEN_NGRAM_PREWARM" => bool_text(&config.halogen_ngram_prewarm),
            "HALOGEN_NGRAM_GATHER_THREADS" => number_text(&config.halogen_ngram_gather_threads),
            _ => None
        }
    }
}
