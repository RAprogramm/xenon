// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The repository root and the command runner the product needs.

use std::{env::current_exe, path::PathBuf, process::Command};

use crate::error::{AppError, AppResult};

/// The repository root.
///
/// The root comes from git, so it is right for an installed binary and for a
/// checkout as well. The path of the binary is the fallback for a tree
/// without git.
#[must_use]
pub fn repo_root() -> PathBuf {
    git_root().unwrap_or_else(binary_root)
}

/// The root git reports for the current directory.
fn git_root() -> Option<PathBuf> {
    let output = Command::new("git")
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

/// Run a command in the repository root and report whether it worked.
///
/// The command keeps the terminal, so the caller sees what it prints.
///
/// # Errors
///
/// Returns an error when the program cannot be run.
pub fn run_command(program: &str, arguments: &[&str]) -> AppResult<bool> {
    let status = Command::new(program)
        .args(arguments)
        .current_dir(repo_root())
        .status()
        .map_err(|error| AppError::Generic {
            message: format!("cannot run {program}: {error}")
        })?;
    Ok(status.success())
}
