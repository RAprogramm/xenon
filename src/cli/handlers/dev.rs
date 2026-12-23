// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The commands that work with the repository itself.

use crate::{
    cli::{
        args::DevCmd,
        output::{field, heading, ok, scheme}
    },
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
fn print_check_report(report: &crate::dev::check::CheckReport) -> AppResult<()> {
    let colors = scheme();
    println!("{}", colors.colorize("bold", "Checks"));
    println!();
    for result in &report.results {
        if result.passed {
            println!("  {} {}", colors.colorize("green", "●"), result.name);
        } else if let Some(detail) = &result.detail {
            println!("  {} {detail}", colors.colorize("red", "✖"));
        } else {
            println!("  {} {}", colors.colorize("red", "✖"), result.name);
        }
    }
    if !report.passed() {
        eprintln!();
        eprintln!("The checks failed, so nothing should be committed on top of this.");
        return Err(AppError::Generic {
            message: "the checks failed".to_string()
        });
    }
    println!();
    ok("Every check passed.");
    Ok(())
}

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
            let report = check_run(options)?;
            print_check_report(&report)?;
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
                let report = status()?;
                let colors = scheme();
                heading(
                    colors,
                    &format!("Git hooks — {}", report.directory.display())
                );
                println!();
                for hook in &report.hooks {
                    if hook.installed {
                        field(&hook.name, &colors.colorize("green", "installed"));
                    } else {
                        field(&hook.name, &colors.colorize("yellow", "missing"));
                    }
                }
                if !report.complete() {
                    return Err(AppError::Generic {
                        message: "hooks are incomplete".to_string()
                    });
                }
            }
        },
        DevCmd::Ci => {
            ci_run()?;
        }
        DevCmd::Prepush => {
            let report = crate::dev::prepush::Gate::enforce_stdin()?;
            for message in report.messages {
                eprintln!("{message}");
            }
            if report.decision == crate::dev::prepush::Decision::Stop {
                return Err(AppError::Generic {
                    message: "push stopped".to_string()
                });
            }
        }
    }
    Ok(())
}
