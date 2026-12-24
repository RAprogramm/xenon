// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Cache config fields — cache entries, eviction, lead, branches, snap3, full,
//! max tok, inplace, file, stage, rope, indexer.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    CacheFields {
        "HALOGEN_CACHE_ENTRIES" : u32 => halogen_cache_entries,
        "HALOGEN_CACHE_EVICT" : u8 => halogen_cache_evict,
        "HALOGEN_CACHE_LEAD" : bool => halogen_cache_lead,
        "HALOGEN_CACHE_BRANCHES" : u32 => halogen_cache_branches,
        "HALOGEN_CACHE_SNAP3" : bool => halogen_cache_snap3,
        "HALOGEN_CACHE_FULL" : bool => halogen_cache_full,
        "HALOGEN_MAX_TOK" : u32 => halogen_max_tok,
        "HALOGEN_CACHE_INPLACE" : bool => halogen_cache_inplace,
        "HALOGEN_CACHE_FILE" : string => halogen_cache_file,
        "HALOGEN_CACHE_STAGE" : u8 => halogen_cache_stage,
        "HALOGEN_ROPE_YARN" : u32 => halogen_rope_yarn,
        "HALOGEN_INDEXER_BUDGET" : u32 => halogen_indexer_budget,
    }
}
