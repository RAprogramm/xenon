// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The commands that work with the repository itself.

use crate::{
    cli::args::DevCmd,
    dev::{
        changelog::run as changelog_run,
        check::run as check_run,
        ci::run as ci_run,
        hooks::{install, status, uninstall},
        install::run as install_run,
        readme::run as readme_run,
        release::run as release_run,
        sync::run as sync_run
    },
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
            full
        } => {
            let options = crate::dev::check::CheckOptions {
                full
            };
            if !check_run(options)? {
                return Err(AppError::Generic {
                    message: "the checks failed".to_string()
                });
            }
        }
        DevCmd::Readme {
            check
        } => {
            readme_run(check)?;
        }
        DevCmd::Sync {
            check
        } => {
            if !sync_run(check)? {
                return Err(AppError::Generic {
                    message: "the plugin command descriptions are stale — run `xenon dev sync` and commit it"
                        .to_string()
                });
            }
        }
        DevCmd::Changelog => {
            changelog_run()?;
        }
        DevCmd::Install => {
            install_run()?;
        }
        DevCmd::Release {
            bump,
            skip_checks
        } => {
            let bump = crate::dev::release::Bump::parse(&bump)?;
            release_run(&bump, skip_checks)?;
        }
        DevCmd::Hooks {
            action
        } => match action {
            crate::cli::args::HooksAction::Install => {
                install()?;
            }
            crate::cli::args::HooksAction::Uninstall => {
                uninstall()?;
            }
            crate::cli::args::HooksAction::Status => {
                status()?;
            }
        },
        DevCmd::Ci => {
            ci_run()?;
        }
        DevCmd::Prepush => crate::dev::prepush::Gate::enforce_stdin()?
    }
    Ok(())
}
