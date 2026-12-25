// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The command that reads the machine and checks it against the engine.

use crate::{
    cli::{
        handlers::machine::print_system,
        output::{hint, hint_stderr, print_json_result, scheme, system_document}
    },
    config::Config,
    error::AppResult,
    system::report::detect_and_check
};

/// Show what this machine is made of and whether it can run the engine.
///
/// # Errors
///
/// Returns an error when the machine cannot be read.
pub fn system(config: &Config, json: bool) -> AppResult<()> {
    let (info, result) = detect_and_check(config.models_dir.as_deref());
    if json {
        print_json_result(Ok(system_document(&info, &result)))?;
        hint_stderr("Next: set the machine up — `xenon init --yes`, the server — `xenon status`");
        return Ok(());
    }
    let colors = scheme();
    print_system(&info, &result, colors);
    hint("Next: set the machine up — `xenon init --yes`, the server — `xenon status`");
    Ok(())
}
