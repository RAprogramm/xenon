// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The git hooks, served by this binary.
//!
//! A hook is a link to the binary that carries the hook's name. Git runs the
//! link, the binary sees the name in its arguments, and the gate runs. Nothing
//! in the repository is a script, and the gate that runs is the same one CI
//! runs.

use std::path::{Path, PathBuf};

use crate::{
    dev::{git_output, repo_root},
    error::{AppError, AppResult}
};

/// The hooks this binary serves.
const HOOKS: &[&str] = &["pre-commit", "pre-push"];

/// The hooks path the old shell layout used.
const RETIRED_HOOKS_PATH: &str = ".githooks";

/// The name the binary was called under.
#[must_use]
pub fn program_name() -> Option<String> {
    std::env::args_os().next().and_then(|argument| {
        Path::new(&argument)
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
    })
}

/// The hook the caller invoked, when the binary was called as a hook.
#[must_use]
pub fn invoked_hook() -> Option<String> {
    let name = program_name()?;
    HOOKS
        .iter()
        .find(|hook| **hook == name)
        .map(|hook| (*hook).to_string())
}

/// The directory git reads the hooks from.
fn hooks_dir() -> AppResult<PathBuf> {
    let root = repo_root();
    let (_, configured) = git_output(&["config", "--get", "core.hooksPath"])?;
    let configured = configured.trim().to_string();
    if configured.is_empty() || configured == RETIRED_HOOKS_PATH {
        return Ok(root.join(".git").join("hooks"));
    }

    let path = PathBuf::from(configured);
    if path.is_absolute() {
        Ok(path)
    } else {
        Ok(root.join(path))
    }
}

/// The binary the hooks point at.
fn binary() -> AppResult<PathBuf> {
    std::env::current_exe().map_err(|error| AppError::Generic {
        message: format!("cannot find this binary: {error}")
    })
}

/// Whether the hook at the path points at this binary.
fn points_at_binary(path: &Path) -> bool {
    let Ok(target) = std::fs::read_link(path) else {
        return false;
    };
    let Ok(current) = binary() else {
        return false;
    };
    target == current || target.file_name() == current.file_name()
}

/// Install the hooks as links to this binary.
///
/// # Returns
///
/// `Ok(true)` when the hooks are installed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn install() -> AppResult<bool> {
    let root = repo_root();
    if !root.join(".git").exists() {
        crate::cli::output::info(
            "This is not a git repository, so there are no hooks to install."
        );
        return Ok(false);
    }

    let directory = hooks_dir()?;
    std::fs::create_dir_all(&directory)?;

    let target = binary()?;
    let mut installed = false;

    for hook in HOOKS {
        let path = directory.join(hook);
        if path.symlink_metadata().is_ok() && !points_at_binary(&path) {
            crate::cli::output::warn(&format!(
                "{} is not a link to this binary, so it was left alone.",
                path.display()
            ));
            continue;
        }

        if path.symlink_metadata().is_ok() {
            std::fs::remove_file(&path)?;
        }

        std::os::unix::fs::symlink(&target, &path)?;
        crate::cli::output::ok(&format!("The hook is in place: {}", path.display()));
        installed = true;
    }

    Ok(installed)
}

/// Remove the hooks this binary installed.
///
/// # Returns
///
/// `Ok(true)` when at least one hook was removed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn uninstall() -> AppResult<bool> {
    let directory = hooks_dir()?;
    let mut removed = false;

    for hook in HOOKS {
        let path = directory.join(hook);
        if path.symlink_metadata().is_ok() && points_at_binary(&path) {
            std::fs::remove_file(&path)?;
            crate::cli::output::ok(&format!("The hook is gone: {}", path.display()));
            removed = true;
        }
    }

    Ok(removed)
}

/// Report which hooks point at this binary.
///
/// # Returns
///
/// `Ok(true)` when every hook is installed.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn status() -> AppResult<bool> {
    use crate::cli::output::{field, heading, scheme};
    let colors = scheme();

    let directory = hooks_dir()?;
    let mut complete = true;

    heading(colors, &format!("Git hooks — {}", directory.display()));
    println!();
    for hook in HOOKS {
        let path = directory.join(hook);
        if points_at_binary(&path) {
            field(hook, &colors.colorize("green", "installed"));
        } else {
            field(hook, &colors.colorize("yellow", "missing"));
            complete = false;
        }
    }

    Ok(complete)
}

/// Run the gate the hook stands for.
///
/// # Arguments
///
/// * `hook` — the name of the hook git called.
///
/// # Returns
///
/// `Ok(true)` when the gate let the action through.
///
/// # Errors
///
/// Returns an error when the gate stops the action.
pub fn run(hook: &str) -> AppResult<bool> {
    match hook {
        "pre-commit" => {
            let passed = crate::dev::check::run(crate::dev::check::CheckOptions {
                full: false
            })?;
            if !passed {
                return Err(AppError::Generic {
                    message: "the checks failed — the commit was not made".to_string()
                });
            }
            Ok(true)
        }
        "pre-push" => {
            let decision = crate::dev::prepush::Gate::run_from_stdin()?;
            if decision == crate::dev::prepush::Decision::Stop {
                return Err(AppError::Generic {
                    message: "the pre-push gate stopped this push".to_string()
                });
            }
            Ok(true)
        }
        other => Err(AppError::Generic {
            message: format!("unknown hook: {other}")
        })
    }
}
