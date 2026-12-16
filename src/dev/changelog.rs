// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The changelog, rebuilt from the committed history with git-cliff.
//!
//! The file is built whole from the conventional-commit history, so it never
//! drifts and nothing is maintained by hand.

use crate::{dev::repo_root, error::AppResult};

/// Rebuild CHANGELOG.md from the committed history.
///
/// # Returns
///
/// `Ok(true)` when the changelog was rebuilt.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run() -> AppResult<bool> {
    let program = crate::dev::git_cliff::program()?;

    let status = std::process::Command::new(&program)
        .args(["--exclude-path", "CHANGELOG.md", "-o", "CHANGELOG.md"])
        .current_dir(repo_root())
        .status()
        .map_err(|error| crate::error::AppError::Generic {
            message: format!("cannot run git-cliff: {error}"),
        })?;

    if !status.success() {
        return Err(crate::error::AppError::Generic {
            message: "git-cliff did not finish".to_string(),
        });
    }

    let path = repo_root().join("CHANGELOG.md");
    let content = std::fs::read_to_string(&path)?;
    let entries = content
        .lines()
        .filter(|line| line.starts_with("- "))
        .count();
    crate::cli::output::ok(&format!(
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

    let (tracked, _) = crate::dev::git_output(&["ls-files", "--error-unmatch", "CHANGELOG.md"])?;
    if !tracked {
        return Err(crate::error::AppError::Generic {
            message: "CHANGELOG.md is not in the repository — add it to git.".to_string(),
        });
    }

    crate::dev::git(&["diff", "--exit-code", "CHANGELOG.md"])
}
