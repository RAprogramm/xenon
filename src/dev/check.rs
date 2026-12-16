// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The repository checks, run from one place.
//!
//! The pre-commit hook, a terminal, and CI all call this command, so a check
//! that passes here has passed everywhere, and a check added here is a check
//! the hook and CI run the same day. Nothing here starts or stops the server.

use crate::{cli::output::scheme, dev::run_command, error::AppResult};

/// The options the check run takes.
#[derive(Debug, Clone, Copy, Default)]
pub struct CheckOptions {
    /// Also run the checks that need the network.
    pub online: bool,
    /// Also run the gates that compare generated files with the history.
    pub full: bool,
}

/// The checks that always run.
const ALWAYS: &[(&str, &[&str])] = &[
    ("formatting", &["+nightly", "fmt", "--check"]),
    (
        "clippy",
        &[
            "clippy",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
            "-W",
            "clippy::pedantic",
            "-W",
            "clippy::nursery",
        ],
    ),
    ("tests", &["test", "--all-features"]),
    ("documentation", &["doc", "--no-deps", "--all-features"]),
    (
        "command sync",
        &["run", "--quiet", "--", "dev", "sync", "--check"],
    ),
    ("release build", &["build", "--release", "--all-features"]),
];

/// Run every check this repository has.
///
/// # Arguments
///
/// * `options` — which optional checks to run.
///
/// # Returns
///
/// `Ok(true)` when every check passed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(options: CheckOptions) -> AppResult<bool> {
    use crate::cli::output::ok;
    let colors = scheme();

    let mut failed = false;

    println!("{}", colors.colorize("bold", "Checks"));
    println!();

    for (name, arguments) in ALWAYS {
        if run_command("cargo", arguments)? {
            println!("  {} {name}", colors.colorize("green", "●"));
        } else {
            println!("  {} {name}", colors.colorize("red", "✖"));
            failed = true;
        }
    }

    if options.full {
        if crate::dev::changelog::matches_history()? {
            println!("  {} CHANGELOG.md", colors.colorize("green", "●"));
        } else {
            println!(
                "  {} CHANGELOG.md is stale — run `xenon dev changelog` and commit it",
                colors.colorize("red", "✖")
            );
            failed = true;
        }

        if let Err(error) = crate::dev::readme::run(true) {
            println!("  {} {error}", colors.colorize("red", "✖"));
            failed = true;
        } else {
            println!("  {} README.md", colors.colorize("green", "●"));
        }
    }

    if failed {
        eprintln!();
        eprintln!("The checks failed, so nothing should be committed on top of this.");
        return Ok(false);
    }

    println!();
    ok("Every check passed.");
    Ok(true)
}
