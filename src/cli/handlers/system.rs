// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The command that reads the machine and checks it against the engine.

use crate::{config::Config, error::AppResult};

/// Show what this machine is made of and whether it can run the engine.
///
/// # Errors
///
/// Returns an error when the machine cannot be read.
pub fn system(config: &Config) -> AppResult<()> {
    let colors = crate::cli::output::scheme();
    let (info, result) = crate::system::report::detect_and_check(config.models_dir.as_deref());

    crate::system::report::print_system(&info, &result, colors);

    crate::cli::output::hint(
        "Next: set the machine up — `xenon init --yes`, the server — `xenon status`",
    );
    Ok(())
}
