// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The changelog, rebuilt from the committed history with git-cliff.
//!
//! The file carries the section of the release the manifests name, rebuilt
//! from the commits since the last tag. It stays the size of one release and
//! nothing is maintained by hand.

use std::fs::read_to_string;

use crate::{
    cli::output::ok,
    dev::{git, git_cliff::program, git_output, release::current_version, repo_root},
    error::AppResult
};

/// Rebuild CHANGELOG.md for the release the manifests name.
///
/// # Returns
///
/// `Ok(true)` when the changelog was rebuilt.
///
/// # Errors
///
/// Returns an error when the version cannot be read or git-cliff fails.
pub fn run() -> AppResult<bool> {
    let current = current_version()?;
    run_tagged(Some(&format!("v{current}")))
}

/// Rebuild CHANGELOG.md and mark the unreleased section with `tag`.
///
/// # Arguments
///
/// * `tag` — the version the next release carries, like `v1.5.0`.
///
/// # Returns
///
/// `Ok(true)` when the changelog was rebuilt.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run_tagged(tag: Option<&str>) -> AppResult<bool> {
    let git_cliff = program()?;
    let mut arguments = vec!["--exclude-path", "CHANGELOG.md"];
    if let Some(tag) = tag {
        arguments.extend(["--unreleased", "--tag", tag]);
    }
    arguments.extend(["-o", "CHANGELOG.md"]);
    let status = std::process::Command::new(&git_cliff)
        .args(&arguments)
        .current_dir(repo_root())
        .status()
        .map_err(|error| crate::error::AppError::Generic {
            message: format!("cannot run git-cliff: {error}")
        })?;
    if !status.success() {
        return Err(crate::error::AppError::Generic {
            message: "git-cliff did not finish".to_string()
        });
    }
    let path = repo_root().join("CHANGELOG.md");
    let content = read_to_string(&path)?;
    let entries = content
        .lines()
        .filter(|line| line.starts_with("- "))
        .count();
    ok(&format!(
        "CHANGELOG.md was rebuilt from the history: {entries} entries."
    ));
    Ok(true)
}

/// Report whether the changelog matches the committed history.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn matches_history() -> AppResult<bool> {
    run()?;
    let (tracked, _) = git_output(&["ls-files", "--error-unmatch", "CHANGELOG.md"])?;
    if !tracked {
        return Err(crate::error::AppError::Generic {
            message: "CHANGELOG.md is not in the repository — add it to git.".to_string()
        });
    }
    git(&["diff", "--exit-code", "CHANGELOG.md"])
}
