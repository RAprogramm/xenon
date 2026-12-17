// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! CLI output — colors, message levels, and prompts.

mod checks;
mod colors;
mod numbers;
mod prompt;
mod text;

pub use checks::{have, require_not_root, require_podman};
pub use colors::{ColorScheme, LABEL_WIDTH, init_colors, scheme};
pub use numbers::{fmt_count, fmt_num};
pub use prompt::{ask, ask_number, ask_yes_no, mask_secret};
pub use text::{bold_field, err, field, field_w, heading, hint, info, ok, print_table_row, warn};
