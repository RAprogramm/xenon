// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Session config fields — kept conversation states, fork limits and mapping.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    SessionFields {
        "HALOGEN_FORK" : bool => halogen_fork,
        "HALOGEN_FORK_HANDLES" : u32 => halogen_fork_handles,
        "HALOGEN_FORK_TTL_S" : u64 => halogen_fork_ttl_s,
        "HALOGEN_FORK_GIB" : u64 => halogen_fork_gib,
        "HALOGEN_FORK_MAP" : string => halogen_fork_map,
    }
}
