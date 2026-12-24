// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Context config fields — KV pool, DN state, OOM score, host reserve, admit.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    ContextFields {
        "HALOGEN_KV_POOL_FIT" : bool => halogen_kv_pool_fit,
        "HALOGEN_POOL_GROW" : u8 => halogen_pool_grow,
        "HALOGEN_DN_STATE" : string => halogen_dn_state,
        "HALOGEN_OOM_SCORE_ADJ" : i32 => halogen_oom_score_adj,
        "HALOGEN_HOST_RESERVE_GIB" : u64 => halogen_host_reserve_gib,
        "HALOGEN_ADMIT_CHUNK" : i64 => halogen_admit_chunk,
        "HALOGEN_ADMIT_TICKS" : u32 => halogen_admit_ticks,
        "HALOGEN_ADMIT_SPLICE_MS" : u64 => halogen_admit_splice_ms,
        "HALOGEN_ADMIT_SPLICE_FOR" : string => halogen_admit_splice_for,
        "HALOGEN_ADMIT_NEST" : bool => halogen_admit_nest,
        "HALOGEN_ADMIT_NEST_MAX" : u32 => halogen_admit_nest_max,
    }
}
