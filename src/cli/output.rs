// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! CLI output — colors, message levels, and prompts.

mod checks;
mod colors;
mod numbers;
mod progress;
mod prompt;
mod tables;
mod text;

pub use checks::have;
pub use colors::{ColorScheme, LABEL_WIDTH, init_colors, scheme};
pub use numbers::{fmt_count, fmt_num};
pub use progress::Ticker;
pub use prompt::{ask, ask_number, ask_yes_no, mask_secret};
pub use tables::{header_cells, styled_table};
pub use text::{
    MARKER_ERR, MARKER_OK, MARKER_WARN, ago_text, bold_field, field, field_w, heading, hint, info,
    ok, warn
};
