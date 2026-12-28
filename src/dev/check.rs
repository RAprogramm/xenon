// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The repository checks, run from one place.
//!
//! The pre-commit hook, a terminal, and CI all call this command, so a check
//! that passes here has passed everywhere, and a check added here is a check
//! the hook and CI run the same day. Nothing here starts or stops the server.

use std::path::Path;

use crate::{
    dev::{changelog::matches_history, readme::run as readme_run, run_command},
    error::AppResult
};

/// The options the check run takes.
#[derive(Debug, Clone, Copy, Default)]
pub struct CheckOptions {
    /// Also run the slow gates (audit, coverage, benchmarks, the tool gates)
    /// and the gates that compare generated files with the history.
    pub full: bool
}

/// The checks every run holds: the feedback a commit needs in seconds.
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
            "clippy::nursery"
        ]
    ),
    ("quality", &["qual", "check"]),
    ("tests", &["nextest", "run", "--all-features"]),
    ("documentation", &["doc", "--no-deps", "--all-features"]),
    (
        "command sync",
        &["run", "--quiet", "--", "dev", "sync", "--check"]
    ),
    ("release build", &["build", "--release", "--all-features"])
];

/// The slow checks the full run adds: the gates CI holds on every push.
///
/// The coverage step reports the numbers without a floor for now: the
/// hardware-bound voice and download paths pull the total down, and the tests
/// that close the gap are still to come.
const SLOW: &[(&str, &[&str])] = &[
    ("dependency policy", &["deny", "check"]),
    (
        "coverage",
        &["llvm-cov", "--all-features", "--summary-only"]
    ),
    ("benchmarks", &["bench", "--no-fail-fast"])
];

/// The non-cargo checks the full run adds: the name, the program, and its
/// arguments.
const TOOLS: &[(&str, &str, &[&str])] = &[
    ("licensing", "reuse", &["lint"]),
    ("workflow", "actionlint", &[]),
    ("yaml", "yamllint", &[".github"]),
    ("typos", "typos", &[])
];

/// One check result.
#[derive(Debug, Clone)]
pub struct CheckResult {
    /// The check name.
    pub name:   String,
    /// Whether the check passed.
    pub passed: bool,
    /// An optional detail line.
    pub detail: Option<String>
}

/// The full check report.
#[derive(Debug, Clone)]
pub struct CheckReport {
    /// Individual results in run order.
    pub results: Vec<CheckResult>
}

impl CheckReport {
    /// Whether every check passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.results.iter().all(|result| result.passed)
    }
}

/// Run every check this repository has.
///
/// # Arguments
///
/// * `options` — which optional checks to run.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run(options: CheckOptions) -> AppResult<CheckReport> {
    let mut results = Vec::new();
    for (name, arguments) in ALWAYS {
        results.push(CheckResult {
            name:   (*name).to_string(),
            passed: run_command("cargo", arguments)?,
            detail: None
        });
    }
    if options.full {
        for (name, arguments) in SLOW {
            results.push(CheckResult {
                name:   (*name).to_string(),
                passed: run_command("cargo", arguments)?,
                detail: None
            });
        }
        for (name, program, arguments) in TOOLS {
            results.push(CheckResult {
                name:   (*name).to_string(),
                passed: run_command(program, arguments)?,
                detail: None
            });
        }
        if Path::new("Dockerfile").exists() {
            results.push(CheckResult {
                name:   "containerfile".to_string(),
                passed: run_command("hadolint", &["Dockerfile"])?,
                detail: None
            });
        }
        let changelog_ok = matches_history()?;
        results.push(CheckResult {
            name:   "CHANGELOG.md".to_string(),
            passed: changelog_ok,
            detail: (!changelog_ok).then(|| {
                "CHANGELOG.md is stale — run `xenon dev changelog` and commit it".to_string()
            })
        });
        match readme_run(true) {
            Ok(true) => results.push(CheckResult {
                name:   "README.md".to_string(),
                passed: true,
                detail: None
            }),
            Ok(false) => results.push(CheckResult {
                name:   "README.md".to_string(),
                passed: false,
                detail: Some(
                    "README.md is stale — run `xenon dev readme` and commit it".to_string()
                )
            }),
            Err(error) => results.push(CheckResult {
                name:   "README.md".to_string(),
                passed: false,
                detail: Some(error.to_string())
            })
        }
    }
    Ok(CheckReport {
        results
    })
}
