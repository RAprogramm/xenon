// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Widget config fields — the refresh intervals of the status widget.

use crate::config::{
    Config,
    fields::{number_text, set_number}
};

config_group! {
    WidgetFields {
        "WIDGET_OPEN_SECS" : u64 => widget_open_secs,
        "WIDGET_CLOSED_SECS" : u64 => widget_closed_secs,
    }
}
