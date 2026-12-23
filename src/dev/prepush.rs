// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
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

use std::io::{Read, stdin};

use crate::{dev::git_output, error::AppResult};

/// What the gate decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// The push may go on.
    Allow,
    /// The push stops with a message.
    Stop
}

/// The gate result with messages for the caller to print.
#[derive(Debug, Clone)]
pub struct GateReport {
    /// The decision the gate made.
    pub decision: Decision,
    /// The messages explaining the decision.
    pub messages: Vec<String>
}

/// The branch the push comes from.
fn current_branch() -> Option<String> {
    let (success, output) = git_output(&["rev-parse", "--abbrev-ref", "HEAD"]).ok()?;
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
    let (success, output) = git_output(&["config", &format!("branch.{branch}.remote")]).ok()?;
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
    let Ok((_, output)) = git_output(&["rev-list", &format!("HEAD..{upstream}")]) else {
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
    let Ok((_, output)) = git_output(&["show", "--pretty=format:", "--name-only", commit]) else {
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
    let unstaged = git_output(&["diff", "--quiet"]).is_ok_and(|(success, _)| !success);
    let staged = git_output(&["diff", "--cached", "--quiet"]).is_ok_and(|(success, _)| !success);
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
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn run(refs: &[String]) -> AppResult<GateReport> {
        let mut messages = Vec::new();
        let decision = Self::run_inner(refs, &mut messages);
        Ok(GateReport {
            decision,
            messages
        })
    }

    fn run_inner(refs: &[String], messages: &mut Vec<String>) -> Decision {
        let Some(branch) = current_branch() else {
            return Decision::Allow;
        };
        if !pushes_own_branch(&branch, refs) {
            return Decision::Allow;
        }
        let Some(remote) = tracked_remote(&branch) else {
            return Decision::Allow;
        };
        let _ = git_output(&["fetch", "-q", &remote, &branch]);
        let upstream = format!("refs/remotes/{remote}/{branch}");
        let Ok((success, _)) = git_output(&["rev-parse", "-q", "--verify", &upstream]) else {
            return Decision::Allow;
        };
        if !success {
            return Decision::Allow;
        }
        let missing = missing_commits(&upstream);
        if missing.is_empty() {
            return Decision::Allow;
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
            messages.push("The remote has work this branch was not built on:".to_string());
            messages.push(format!("  {reason}"));
            messages
                .push("Pull deliberately, then push: git pull --rebase && git push".to_string());
            return Decision::Stop;
        }
        if has_uncommitted_changes() {
            messages
                .push("You have uncommitted changes, and the remote only carries the".to_string());
            messages
                .push("generated changelog commit. Commit or stash, then push again.".to_string());
            return Decision::Stop;
        }
        let rebased = git_output(&["rebase", "-q", &upstream]).is_ok_and(|(success, _)| success);
        if rebased {
            messages.push(format!(
                "Rebased onto the generated changelog commit(s) ({}). Push again: git push",
                missing.len()
            ));
        } else {
            messages.push("The rebase did not finish. Sort it out, then push.".to_string());
        }
        Decision::Stop
    }

    /// Run the gate with the refs git sends on standard input.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    pub fn run_from_stdin() -> AppResult<GateReport> {
        let mut raw = String::new();
        stdin().read_to_string(&mut raw)?;
        let refs: Vec<String> = raw
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect();
        Self::run(&refs)
    }

    /// Run the gate on the refs from standard input and report the decision.
    ///
    /// # Errors
    ///
    /// Returns an error when the refs cannot be read.
    pub fn enforce_stdin() -> AppResult<GateReport> {
        Self::run_from_stdin()
    }
}
