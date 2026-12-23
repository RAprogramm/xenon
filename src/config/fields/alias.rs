// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Alias config fields — shorthand keys used in config.env.

use crate::config::{
    Config,
    fields::{get_number, get_pathbuf, get_string, set_number, set_pathbuf, set_string}
};

config_group! {
    AliasFields {
        "BIND_HOST" : string => bind_host,
        "PORT" : u16 => port,
        "MODELS_DIR" : path => models_dir,
    }
}
