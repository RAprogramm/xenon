// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the repository itself.

use crate::{
    cli::args::DevCmd,
    error::{AppError, AppResult}
};

/// Run the development command the caller chose.
///
/// # Errors
///
/// Returns an error when the requested check fails or the development action
/// cannot complete.
pub fn run(cmd: DevCmd) -> AppResult<()> {
    match cmd {
        DevCmd::Check {
            online,
            full
        } => {
            let options = crate::dev::check::CheckOptions {
                online,
                full
            };
            if !crate::dev::check::run(options)? {
                return Err(AppError::Generic {
                    message: "the checks failed".to_string()
                });
            }
        }
        DevCmd::Readme {
            check
        } => {
            crate::dev::readme::run(check)?;
        }
        DevCmd::Sync {
            check
        } => {
            if !crate::dev::sync::run(check)? {
                return Err(AppError::Generic {
                    message: "the plugin command descriptions are stale — run `xenon dev sync` and commit it"
                        .to_string()
                });
            }
        }
        DevCmd::Changelog => {
            crate::dev::changelog::run()?;
        }
        DevCmd::Install => {
            crate::dev::install::run()?;
        }
        DevCmd::Release {
            bump,
            skip_checks
        } => {
            let bump = crate::dev::release::Bump::parse(&bump)?;
            crate::dev::release::run(&bump, skip_checks)?;
        }
        DevCmd::Hooks {
            action
        } => match action {
            crate::cli::args::HooksAction::Install => {
                crate::dev::hooks::install()?;
            }
            crate::cli::args::HooksAction::Uninstall => {
                crate::dev::hooks::uninstall()?;
            }
            crate::cli::args::HooksAction::Status => {
                crate::dev::hooks::status()?;
            }
        },
        DevCmd::Ci => {
            crate::dev::ci::run()?;
        }
        DevCmd::Prepush => {
            let decision = crate::dev::prepush::Gate::run_from_stdin()?;
            if decision == crate::dev::prepush::Decision::Stop {
                return Err(AppError::Generic {
                    message: "the pre-push gate stopped this push".to_string()
                });
            }
        }
    }
    Ok(())
}
