// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! The pre-push gate.
//!
//! CI rebuilds CHANGELOG.md from the history on every push to main and commits
//! it. A branch built before that commit is then always behind, and git refuses
//! the next push with "fetch first". This gate fetches and, when the only
//! commits it is missing are those generated changelog commits — they touch
//! nothing but CHANGELOG.md — it rebases onto them and stops the push with one
//! line: the next git push is a fast-forward and lands. Anything else new on
//! the remote is work this branch did not build on, so the push stops and says
//! to pull by hand. Uncommitted changes are never rebased over.

use crate::dev::repo_root;
use crate::error::AppResult;
use std::io::Read;
use std::process::{Command, Stdio};

/// What the gate decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// The push may go on.
    Allow,
    /// The push stops with a message.
    Stop,
}

/// Run a git command in the repository root and return its output.
fn git(arguments: &[&str]) -> Option<(bool, String)> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repo_root())
        .output()
        .ok()?;

    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Some((output.status.success(), text))
}

/// The branch the push comes from.
fn current_branch() -> Option<String> {
    let (success, output) = git(&["rev-parse", "--abbrev-ref", "HEAD"])?;
    if !success {
        return None;
    }

    let branch = output.trim().to_string();
    if branch.is_empty() || branch == "HEAD" {
        return None;
    }
    Some(branch)
}

/// The remote the branch tracks.
fn tracked_remote(branch: &str) -> Option<String> {
    let (success, output) = git(&["config", &format!("branch.{branch}.remote")])?;
    if !success {
        return None;
    }

    let remote = output.trim().to_string();
    if remote.is_empty() {
        return None;
    }
    Some(remote)
}

/// The commits this branch is missing.
fn missing_commits(upstream: &str) -> Vec<String> {
    let Some((_, output)) = git(&["rev-list", &format!("HEAD..{upstream}")]) else {
        return Vec::new();
    };

    output
        .lines()
        .map(str::to_string)
        .filter(|line| !line.is_empty())
        .collect()
}

/// The files one commit touches.
fn changed_files(commit: &str) -> Vec<String> {
    let Some((_, output)) = git(&["show", "--pretty=format:", "--name-only", commit]) else {
        return Vec::new();
    };

    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(String::from)
        .collect()
}

/// Whether the working tree holds uncommitted changes.
fn has_uncommitted_changes() -> bool {
    let unstaged = git(&["diff", "--quiet"]).is_some_and(|(success, _)| !success);
    let staged = git(&["diff", "--cached", "--quiet"]).is_some_and(|(success, _)| !success);
    unstaged || staged
}

/// Whether the push updates the branch's own upstream.
fn pushes_own_branch(branch: &str, refs: &[String]) -> bool {
    let prefix = format!("refs/heads/{branch} ");
    refs.iter().any(|reference| reference.starts_with(&prefix))
}

/// The gate itself.
pub struct Gate;

impl Gate {
    /// Run the gate for the refs the caller passed.
    ///
    /// # Arguments
    ///
    /// * `refs` — the ref updates git sends on standard input.
    ///
    /// # Returns
    ///
    /// The decision the gate made.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn run(refs: &[String]) -> AppResult<Decision> {
        let Some(branch) = current_branch() else {
            return Ok(Decision::Allow);
        };

        if !pushes_own_branch(&branch, refs) {
            return Ok(Decision::Allow);
        }

        let Some(remote) = tracked_remote(&branch) else {
            return Ok(Decision::Allow);
        };

        let _ = Command::new("git")
            .args(["fetch", "-q", &remote, &branch])
            .current_dir(repo_root())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        let upstream = format!("refs/remotes/{remote}/{branch}");
        let Some((success, _)) = git(&["rev-parse", "-q", "--verify", &upstream]) else {
            return Ok(Decision::Allow);
        };
        if !success {
            return Ok(Decision::Allow);
        }

        let missing = missing_commits(&upstream);
        if missing.is_empty() {
            return Ok(Decision::Allow);
        }

        for commit in &missing {
            let files = changed_files(commit);
            let other: Vec<&String> = files
                .iter()
                .filter(|file| file.as_str() != "CHANGELOG.md")
                .collect();

            if !files.is_empty() && other.is_empty() {
                continue;
            }

            let reason = if other.is_empty() {
                format!("a commit that touches no files ({commit})")
            } else {
                other
                    .iter()
                    .map(|file| file.as_str())
                    .collect::<Vec<&str>>()
                    .join("\n  ")
            };

            eprintln!("The remote has work this branch was not built on:");
            eprintln!("  {reason}");
            eprintln!("Pull deliberately, then push: git pull --rebase && git push");
            return Ok(Decision::Stop);
        }

        if has_uncommitted_changes() {
            eprintln!("You have uncommitted changes, and the remote only carries the");
            eprintln!("generated changelog commit. Commit or stash, then push again.");
            return Ok(Decision::Stop);
        }

        let rebased = git(&["rebase", "-q", &upstream]).is_some_and(|(success, _)| success);
        if rebased {
            eprintln!(
                "Rebased onto the generated changelog commit(s) ({}). Push again: git push",
                missing.len()
            );
        } else {
            eprintln!("The rebase did not finish. Sort it out, then push.");
        }

        Ok(Decision::Stop)
    }

    /// Run the gate with the refs git sends on standard input.
    ///
    /// # Returns
    ///
    /// The decision the gate made.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn run_from_stdin() -> AppResult<Decision> {
        let mut raw = String::new();
        std::io::stdin().read_to_string(&mut raw)?;
        let refs: Vec<String> = raw
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect();

        Self::run(&refs)
    }
}
