// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The release flow — bump the plugin version, regenerate the generated files,
//! and run the checks.

use self::manifests::write_version;
use crate::{
    cli::output::{hint, ok},
    dev::{changelog::run_tagged, check::run as check_run, readme::run as readme_run},
    error::{AppError, AppResult}
};

mod manifests;
mod version;

pub use manifests::{current_version, write_cargo_versions};
pub use version::{Bump, auto_version, classify_bump, next_version, tagged_version};

/// Bump the plugin version and regenerate the generated files.
///
/// # Arguments
///
/// * `bump` — the requested version change.
/// * `skip_checks` — skip the check run at the end.
///
/// # Returns
///
/// `Ok(true)` when the release step finished.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(bump: &Bump, skip_checks: bool) -> AppResult<bool> {
    let next = match bump {
        Bump::Auto => auto_version()?,
        change => {
            let current = current_version()?;
            next_version(&current, change)?
        }
    };
    write_version(&next)?;
    let manifests = write_cargo_versions(&next)?;
    readme_run(false)?;
    run_tagged(Some(&format!("v{next}")))?;
    if !skip_checks {
        let report = check_run(crate::dev::check::CheckOptions {
            full: false
        })?;
        if !report.passed() {
            return Err(AppError::Generic {
                message: "the checks failed — the version was written, fix the failures first"
                    .to_string()
            });
        }
    }
    ok(&format!(
        "The version went to {next}: the plugin manifest and {manifests} crate manifests were          written."
    ));
    hint(&format!(
        "Next: commit the release, then `git tag v{next}` pins the changelog section"
    ));
    Ok(true)
}
