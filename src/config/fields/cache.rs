// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Cache config fields — cache entries, eviction, lead, branches, snap3, full,
//! max tok, inplace, file, stage, rope, indexer.

use crate::{
    config::{
        Config,
        fields::{get_bool, get_number, get_string, set_bool, set_number, set_string},
    },
    error::AppResult,
};

pub struct CacheFields;

impl CacheFields {
    /// The keys this group handles.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &[
            "HALOGEN_CACHE_ENTRIES",
            "HALOGEN_CACHE_EVICT",
            "HALOGEN_CACHE_LEAD",
            "HALOGEN_CACHE_BRANCHES",
            "HALOGEN_CACHE_SNAP3",
            "HALOGEN_CACHE_FULL",
            "HALOGEN_MAX_TOK",
            "HALOGEN_CACHE_INPLACE",
            "HALOGEN_CACHE_FILE",
            "HALOGEN_CACHE_STAGE",
            "HALOGEN_ROPE_YARN",
            "HALOGEN_INDEXER_BUDGET",
        ]
    }

    /// Set a field in this group.
    ///
    /// # Errors
    ///
    /// Returns an error when the value does not fit the key.
    pub fn set(config: &mut Config, key: &str, value: &str, path: &str) -> AppResult<bool> {
        match key {
            "HALOGEN_CACHE_ENTRIES" => set_number(
                &mut config.halogen_cache_entries,
                path,
                value,
                "HALOGEN_CACHE_ENTRIES",
                "u32",
            ),
            "HALOGEN_CACHE_EVICT" => set_number(
                &mut config.halogen_cache_evict,
                path,
                value,
                "HALOGEN_CACHE_EVICT",
                "u8",
            ),
            "HALOGEN_CACHE_LEAD" => set_bool(
                &mut config.halogen_cache_lead,
                path,
                value,
                "HALOGEN_CACHE_LEAD",
            ),
            "HALOGEN_CACHE_BRANCHES" => set_number(
                &mut config.halogen_cache_branches,
                path,
                value,
                "HALOGEN_CACHE_BRANCHES",
                "u32",
            ),
            "HALOGEN_CACHE_SNAP3" => set_bool(
                &mut config.halogen_cache_snap3,
                path,
                value,
                "HALOGEN_CACHE_SNAP3",
            ),
            "HALOGEN_CACHE_FULL" => set_bool(
                &mut config.halogen_cache_full,
                path,
                value,
                "HALOGEN_CACHE_FULL",
            ),
            "HALOGEN_MAX_TOK" => set_number(
                &mut config.halogen_max_tok,
                path,
                value,
                "HALOGEN_MAX_TOK",
                "u32",
            ),
            "HALOGEN_CACHE_INPLACE" => set_bool(
                &mut config.halogen_cache_inplace,
                path,
                value,
                "HALOGEN_CACHE_INPLACE",
            ),
            "HALOGEN_CACHE_FILE" => Ok(set_string(&mut config.halogen_cache_file, value)),
            "HALOGEN_CACHE_STAGE" => set_number(
                &mut config.halogen_cache_stage,
                path,
                value,
                "HALOGEN_CACHE_STAGE",
                "u8",
            ),
            "HALOGEN_ROPE_YARN" => set_number(
                &mut config.halogen_rope_yarn,
                path,
                value,
                "HALOGEN_ROPE_YARN",
                "u32",
            ),
            "HALOGEN_INDEXER_BUDGET" => set_number(
                &mut config.halogen_indexer_budget,
                path,
                value,
                "HALOGEN_INDEXER_BUDGET",
                "u32",
            ),
            _ => Ok(false),
        }
    }

    /// Get a field from this group.
    #[must_use]
    pub fn get(config: &Config, key: &str) -> Option<String> {
        match key {
            "HALOGEN_CACHE_ENTRIES" => get_number(&config.halogen_cache_entries),
            "HALOGEN_CACHE_EVICT" => get_number(&config.halogen_cache_evict),
            "HALOGEN_CACHE_LEAD" => get_bool(&config.halogen_cache_lead),
            "HALOGEN_CACHE_BRANCHES" => get_number(&config.halogen_cache_branches),
            "HALOGEN_CACHE_SNAP3" => get_bool(&config.halogen_cache_snap3),
            "HALOGEN_CACHE_FULL" => get_bool(&config.halogen_cache_full),
            "HALOGEN_MAX_TOK" => get_number(&config.halogen_max_tok),
            "HALOGEN_CACHE_INPLACE" => get_bool(&config.halogen_cache_inplace),
            "HALOGEN_CACHE_FILE" => get_string(&config.halogen_cache_file),
            "HALOGEN_CACHE_STAGE" => get_number(&config.halogen_cache_stage),
            "HALOGEN_ROPE_YARN" => get_number(&config.halogen_rope_yarn),
            "HALOGEN_INDEXER_BUDGET" => get_number(&config.halogen_indexer_budget),
            _ => None,
        }
    }
}
