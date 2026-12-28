// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The steps that install the integrations for the tools this machine has,
//! after the configuration is written.

use crate::{cli::output::have, error::AppResult, integrations::install::install_all};

/// Install the integrations for the tools this machine has.
///
/// # Returns
///
/// `Ok(true)` when at least one integration was installed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn install_integrations() -> AppResult<bool> {
    let has_claude = have("claude");
    let has_opencode = have("opencode");
    if !has_claude && !has_opencode {
        return Ok(false);
    }
    install_all()?;
    Ok(true)
}
