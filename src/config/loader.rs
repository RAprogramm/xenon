// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! Config.env loader — strict KEY=value parsing with validation.

use std::{fs, path::Path};

use crate::error::{AppError, AppResult};

mod edit;
mod parse;
mod read;

pub use edit::{generate_api_key, remove_config_key, rewrite_config_key, set_config_field};
pub use parse::{LineProblem, parse_line};
pub use read::{load_config, load_config_ignoring_unknown_keys, load_config_with_env};

/// Read the settings file as raw text, the one way the loader does it.
///
/// # Errors
///
/// Returns an error when the file is missing or cannot be read.
pub(crate) fn read_env_file(path: &Path) -> AppResult<String> {
    fs::read_to_string(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            AppError::ConfigNotFound {
                path: path.display().to_string()
            }
        } else {
            AppError::from(error)
        }
    })
}
