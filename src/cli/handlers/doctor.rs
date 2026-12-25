// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The doctor command: the host checks a start depends on.

use std::io::{BufWriter, Write, stdout};

use crate::{
    cli::output::{doctor_document, ok, print_json_result, scheme, warn},
    config::load_machine_settings,
    error::{AppError, AppResult},
    system::doctor::{self, Level}
};

/// Run the host checks and print them.
///
/// The command is read-only: it touches no container, image, or file. A
/// failed check is reported as a failure of the command itself, so the process
/// exits with the code of the class it belongs to and scripts can gate on it.
///
/// # Errors
///
/// Returns an error when a check failed, and when the report cannot be
/// printed.
pub fn run(json: bool) -> AppResult<()> {
    let config = load_machine_settings();
    let checks = doctor::run(config.as_ref());
    let colors = scheme();
    let failed = checks
        .iter()
        .filter(|check| check.level == Level::Fail)
        .count();
    let warned = checks
        .iter()
        .filter(|check| check.level == Level::Warn)
        .count();
    tracing::info!(total = checks.len(), failed, warned, "the doctor pass ends");
    if json {
        print_json_result(Ok(doctor_document(&checks)))?;
        return verdict(failed, warned);
    }
    let mut out = BufWriter::new(stdout().lock());
    for check in &checks {
        let mark = match check.level {
            Level::Ok => colors.colorize("green", "✓"),
            Level::Warn => colors.colorize("yellow", "▲"),
            Level::Fail => colors.colorize("red", "✗")
        };
        let _ = writeln!(out, "{mark} {:<14} {}", check.name, check.detail);
    }
    let _ = out.write_all(b"\n");
    let _ = out.flush();
    if failed > 0 {
        warn(&format!(
            "{failed} failed, {warned} warned — fix what is marked ✗ before starting."
        ));
        return Err(AppError::HostChecksFailed {
            failed,
            warned
        });
    }
    clean(warned);
    Ok(())
}

/// The verdict of the JSON report: the document went out, the exit code has
/// to carry the failures.
///
/// # Errors
///
/// Returns a failure when a check failed.
const fn verdict(failed: usize, warned: usize) -> AppResult<()> {
    if failed == 0 {
        return Ok(());
    }
    Err(AppError::HostChecksFailed {
        failed,
        warned
    })
}

/// The closing line of a report with no failed check.
fn clean(warned: usize) {
    if warned > 0 {
        warn(&format!(
            "No failures; {warned} warned — read the caveats above."
        ));
    } else {
        ok("All clear — the host is as a start expects it.");
    }
}

#[cfg(test)]
mod tests {
    use super::verdict;
    use crate::{error::AppError, exit::Failure};

    #[test]
    fn a_failed_check_fails_the_command_with_the_code_of_its_class() {
        let error = verdict(2, 1).expect_err("a check failed");
        assert!(matches!(
            error,
            AppError::HostChecksFailed {
                failed: 2,
                warned: 1
            }
        ));
        assert_eq!(Failure::of(&error).code(), 6);
    }

    #[test]
    fn a_host_with_only_warnings_leaves_the_command_alone() {
        assert!(verdict(0, 3).is_ok());
    }
}
