// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Config.env loader — strict KEY=value parsing with validation.

mod edit;
mod parse;
mod read;

pub use edit::{generate_api_key, remove_config_key, rewrite_config_key, set_config_field};
pub use parse::{LineProblem, parse_line};
pub use read::{load_config, load_config_ignoring_unknown_keys, load_config_with_env};
