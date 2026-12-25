// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The doctor command: the host checks a start depends on.

use std::{
    io::{BufWriter, Write, stdout},
    process::exit
};

use crate::{
    cli::output::{doctor_document, ok, print_json_result, scheme, warn},
    config::load_machine_settings,
    error::AppResult,
    system::doctor::{self, Level}
};

/// Run the host checks and print them.
///
/// The command is read-only: it touches no container, image, or file. The
/// process exits non-zero when a check failed, so scripts can gate on it.
///
/// # Errors
///
/// Returns an error only when the report cannot be printed.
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
    if json {
        print_json_result(Ok(doctor_document(&checks)))?;
        if failed > 0 {
            exit(1);
        }
        return Ok(());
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
        exit(1);
    }
    if warned > 0 {
        warn(&format!(
            "No failures; {warned} warned — read the caveats above."
        ));
    } else {
        ok("All clear — the host is as a start expects it.");
    }
    Ok(())
}
