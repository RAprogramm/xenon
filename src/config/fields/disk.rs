// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Disk config fields — cache dir, cache disk GiB, cache prune, record dir,
//! record GiB, record days, record text, record APIs.

use crate::config::{
    Config,
    fields::{bool_text, number_text, set_bool, set_number, set_string, string_text}
};

config_group! {
    DiskFields {
        "HALOGEN_CACHE_DIR" : string => halogen_cache_dir,
        "HALOGEN_CACHE_DISK_GIB" : u64 => halogen_cache_disk_gib,
        "HALOGEN_CACHE_PRUNE_OLD" : bool => halogen_cache_prune_old,
        "HALOGEN_RECORD_DIR" : string => halogen_record_dir,
        "HALOGEN_RECORD_GIB" : u64 => halogen_record_gib,
        "HALOGEN_RECORD_DAYS" : u64 => halogen_record_days,
        "HALOGEN_RECORD_TEXT" : string => halogen_record_text,
        "HALOGEN_RECORD_APIS" : string => halogen_record_apis,
    }
}
