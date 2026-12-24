// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Machine behaviour fields — autoload the model, start the server at boot,
//! and the desktop notices.

use crate::config::{
    Config,
    fields::{bool_text, set_bool}
};

config_group! {
    BehaviorFields {
        "HALOGEN_AUTOLOAD_MODEL" : bool => halogen_autoload_model,
        "HALOGEN_START_AT_BOOT" : bool => halogen_start_at_boot,
        "HALOGEN_NOTIFY" : bool => halogen_notify,
    }
}
