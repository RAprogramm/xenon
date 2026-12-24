// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Image config fields — vision max pixels.

use crate::config::{
    Config,
    fields::{number_text, set_number}
};

config_group! {
    ImageFields {
        "HALOGEN_VISION_MAX_PIXELS" : u64 => halogen_vision_max_pixels,
    }
}
