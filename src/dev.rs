// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Development tools — repository checks, generated files, and releases.
//!
//! The tools live in the binary so the repository keeps one implementation of
//! every task: the pre-commit hook, a terminal, and CI all call the same
//! command.

use std::env::current_exe;
pub mod changelog;
pub mod check;
pub mod ci;
pub mod git_cliff;
pub mod hooks;
pub mod install;
pub mod prepush;
pub mod readme;
pub mod release;
pub mod sync;

use std::path::PathBuf;

use crate::error::{AppError, AppResult};

/// The repository root.
///
/// The root comes from git, so it is right for an installed binary and for a
/// hook as well. The path of the binary is the fallback for a checkout without
/// git.
#[must_use]
pub fn repo_root() -> PathBuf {
    git_root().unwrap_or_else(binary_root)
}

/// The root git reports for the current directory.
fn git_root() -> Option<PathBuf> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if root.is_empty() {
        None
    } else {
        Some(PathBuf::from(root))
    }
}

/// The root the path of the binary points at.
fn binary_root() -> PathBuf {
    current_exe()
        .ok()
        .and_then(|path| {
            path.parent()
                .and_then(std::path::Path::parent)
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_path_buf)
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Run a git command in the repository root and report whether it worked.
///
/// The command keeps the terminal, so the caller sees what git prints.
///
/// # Errors
///
/// Returns an error when git cannot be run.
pub fn git(arguments: &[&str]) -> AppResult<bool> {
    let status = std::process::Command::new("git")
        .args(arguments)
        .current_dir(repo_root())
        .status()
        .map_err(|error| AppError::Generic {
            message: format!("cannot run git {}: {error}", arguments.join(" "))
        })?;
    Ok(status.success())
}

/// The output of a git command run in the repository root.
///
/// The output is captured: the flag says whether the command worked, and the
/// text carries what it printed on standard output.
///
/// # Errors
///
/// Returns an error when git cannot be run.
pub fn git_output(arguments: &[&str]) -> AppResult<(bool, String)> {
    let output = std::process::Command::new("git")
        .args(arguments)
        .current_dir(repo_root())
        .output()
        .map_err(|error| AppError::Generic {
            message: format!("cannot run git {}: {error}", arguments.join(" "))
        })?;
    Ok((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string()
    ))
}

/// Run a command in the repository root and report its output.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run_command(program: &str, arguments: &[&str]) -> AppResult<bool> {
    println!("$ {program} {}", arguments.join(" "));
    let status = std::process::Command::new(program)
        .args(arguments)
        .current_dir(repo_root())
        .status()
        .map_err(|error| AppError::Generic {
            message: format!("cannot run {program}: {error}")
        })?;
    Ok(status.success())
}
