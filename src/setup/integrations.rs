// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The steps that wire the machine to the repository after the configuration
//! is written.

use crate::error::AppResult;

/// Point git at the hooks this binary serves.
///
/// The hooks run the same checks CI runs, so a commit that passes locally
/// passes there. The links live in the hooks directory git reads, so there is
/// nothing in the repository to install and nothing to keep in sync.
///
/// # Returns
///
/// `Ok(true)` when the hooks were installed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn install_git_hooks() -> AppResult<bool> {
    crate::dev::hooks::install()
}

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
    let has_claude = crate::cli::output::have("claude");
    let has_opencode = crate::cli::output::have("opencode");

    if !has_claude && !has_opencode {
        return Ok(false);
    }

    crate::integrations::install::install_all()?;
    Ok(true)
}
