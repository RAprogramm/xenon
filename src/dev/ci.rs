// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The work CI does after a push to the main branch.
//!
//! The plugin version and the changelog are generated files: the marketplace
//! serves the payload the version points at, and the changelog is read from
//! the history. Both are rebuilt here and committed, so nobody has to
//! remember to.
//!
//! The version comes first and the changelog second. A commit that changes
//! the version is part of the history, so the changelog is written after it
//! and describes it. The commit that carries the changelog changes nothing
//! but the changelog, and such commits stay out of the changelog, so the file
//! matches the history when the checks run.

use std::process::Command;

use crate::{
    dev::repo_root,
    error::{AppError, AppResult}
};

/// The paths the plugin ships.
const PAYLOAD: &[&str] = &[".claude", ".claude-plugin"];

/// The manifest that carries the plugin version.
const MANIFEST: &str = ".claude-plugin/plugin.json";

/// The files the version bump writes.
const BUMP_FILES: &[&str] = &[MANIFEST, "README.md", "CHANGELOG.md"];

/// Run a git command in the repository root and report whether it worked.
///
/// # Errors
///
/// Returns an error when git cannot be run.
fn git(arguments: &[&str]) -> AppResult<bool> {
    let status = Command::new("git")
        .args(arguments)
        .current_dir(repo_root())
        .status()
        .map_err(|error| AppError::Generic {
            message: format!("cannot run git {}: {error}", arguments.join(" "))
        })?;

    Ok(status.success())
}

/// Run a git command in the repository root and return its output.
///
/// # Errors
///
/// Returns an error when git cannot be run.
fn git_output(arguments: &[&str]) -> AppResult<String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repo_root())
        .output()
        .map_err(|error| AppError::Generic {
            message: format!("cannot run git {}: {error}", arguments.join(" "))
        })?;

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// The last commit that changed the plugin manifest.
fn last_version_commit() -> Option<String> {
    let output = git_output(&["log", "-1", "--format=%H", "--", MANIFEST]).ok()?;
    let commit = output.trim().to_string();
    if commit.is_empty() {
        None
    } else {
        Some(commit)
    }
}

/// Whether the plugin payload changed since the last version bump.
fn payload_changed() -> bool {
    let Some(commit) = last_version_commit() else {
        return true;
    };

    let mut arguments = vec!["diff", "--name-only", &commit, "HEAD", "--"];
    arguments.extend_from_slice(PAYLOAD);

    git_output(&arguments).map_or(true, |output| !output.trim().is_empty())
}

/// Commit the paths when they carry changes.
///
/// # Arguments
///
/// * `paths` — the paths to stage.
/// * `message` — the commit message.
///
/// # Returns
///
/// `Ok(true)` when a commit was made.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn commit(paths: &[&str], message: &str) -> AppResult<bool> {
    ensure_identity()?;

    let mut add = vec!["add", "--"];
    add.extend_from_slice(paths);
    if !git(&add)? {
        return Err(AppError::Generic {
            message: format!("git add failed for {}", paths.join(", "))
        });
    }

    let staged = git_output(&["diff", "--cached", "--name-only"])?;
    if staged.trim().is_empty() {
        return Ok(false);
    }

    if !git(&["commit", "-m", message])? {
        return Err(AppError::Generic {
            message: "git commit failed — nothing was committed".to_string()
        });
    }
    Ok(true)
}

/// Push the branch the commit sits on.
///
/// # Errors
///
/// Returns an error when the push fails.
fn push() -> AppResult<()> {
    if !git(&["push"])? {
        return Err(AppError::Generic {
            message: "the push failed — the commit stays local".to_string()
        });
    }
    Ok(())
}

/// Make sure the commits carry an author.
///
/// A machine that never committed anything has no identity in its git
/// configuration, and a commit without one fails. The fallback names the
/// automation, so the commit says who made it.
fn ensure_identity() -> AppResult<()> {
    let email = git_output(&["config", "user.email"])?;
    if email.trim().is_empty() {
        git(&["config", "user.email", "hfs@localhost"])?;
    }

    let name = git_output(&["config", "user.name"])?;
    if name.trim().is_empty() {
        git(&["config", "user.name", "hfs"])?;
    }

    Ok(())
}

/// Bump the plugin version when the payload it ships changed.
///
/// # Returns
///
/// `Ok(true)` when the version was bumped and committed.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn bump_version() -> AppResult<bool> {
    if !payload_changed() {
        crate::cli::output::info("The plugin payload did not change; the version stays.");
        return Ok(false);
    }

    crate::dev::release::run(&crate::dev::release::Bump::Patch, true)?;
    let version = crate::dev::release::current_version()?;

    let message = format!("ci: bump the hfs plugin to {version} [skip ci]");
    if !commit(BUMP_FILES, &message)? {
        crate::cli::output::info("The version did not change; nothing was committed.");
        return Ok(false);
    }

    push()?;
    crate::cli::output::ok(&format!("The plugin version is now {version}."));
    Ok(true)
}

/// Rebuild the changelog and commit it when it changed.
///
/// # Returns
///
/// `Ok(true)` when the changelog was rebuilt and committed.
///
/// # Errors
///
/// Returns an error when the operation fails.
fn rebuild_changelog() -> AppResult<bool> {
    crate::dev::changelog::run()?;

    if !commit(&["CHANGELOG.md"], "docs: regenerate changelog [skip ci]")? {
        crate::cli::output::info("CHANGELOG.md is up to date.");
        return Ok(false);
    }

    push()?;
    Ok(true)
}

/// Run the work CI does after a push to the main branch.
///
/// # Returns
///
/// `Ok(true)` when a commit was made.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run() -> AppResult<bool> {
    let bumped = bump_version()?;
    let changelog = rebuild_changelog()?;

    Ok(bumped || changelog)
}
