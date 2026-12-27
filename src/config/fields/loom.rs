// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Loom program config fields — the knobs a compiled Loom program package
//! serves with.

use crate::config::{
    Config,
    fields::{bool_text, set_bool, set_string, string_text}
};

config_group! {
    LoomFields {
        "HALOGEN_LOOM_PRESET" : string => halogen_loom_preset,
        "HALOGEN_LOOM_MODE" : string => halogen_loom_mode,
        "HALOGEN_LOOM_SAMPLER" : bool => halogen_loom_sampler,
    }
}
