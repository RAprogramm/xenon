// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Claude Code `UserPromptSubmit` hook — answers `/hfs` commands locally.
//!
//! The hook reads the submitted prompt as JSON on standard input, runs the
//! matching `hfs` command, and prints the result as a JSON decision so the
//! model never sees the prompt. Any other prompt passes through untouched.

use crate::error::{AppError, AppResult};
use serde_json::json;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The prefix that marks a local command prompt.
const COMMAND_PREFIX: &str = "/hfs";

/// Read the hook payload from standard input.
fn read_payload() -> AppResult<serde_json::Value> {
    let mut raw = String::new();
    std::io::stdin().read_to_string(&mut raw)?;
    Ok(serde_json::from_str(&raw).unwrap_or_else(|_| json!({})))
}

/// Extract the command from the prompt, when the prompt asks for one.
fn command_from_prompt(prompt: &str) -> Option<String> {
    let trimmed = prompt.trim();
    if trimmed == COMMAND_PREFIX {
        return Some("status".to_string());
    }
    if let Some(rest) = trimmed.strip_prefix(&format!("{COMMAND_PREFIX}:")) {
        return Some(rest.trim().to_string());
    }
    if let Some(rest) = trimmed.strip_prefix(COMMAND_PREFIX)
        && rest.starts_with(char::is_whitespace)
    {
        return Some(rest.trim().to_string());
    }
    None
}

/// The folder the command runs from.
fn working_root() -> PathBuf {
    if let Ok(dir) = std::env::var("HALOGEN_REPO_DIR") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return path;
        }
    }

    if let Ok(dir) = std::env::var("CLAUDE_PROJECT_DIR") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return path;
        }
    }

    if let Ok(current) = std::env::current_dir()
        && current.join("Cargo.toml").is_file()
    {
        return current;
    }

    let pointer = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("halogen-flash")
        .join("repo_root");
    if let Ok(content) = std::fs::read_to_string(pointer) {
        let path = PathBuf::from(content.trim());
        if path.is_dir() {
            return path;
        }
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// The `hfs` binary that answers the command.
fn hfs_binary(root: &Path) -> PathBuf {
    if let Ok(path) = std::env::var("HFS_BINARY") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return candidate;
        }
    }

    if let Ok(current) = std::env::current_exe() {
        return current;
    }

    let release = root.join("target/release/hfs");
    if release.is_file() {
        return release;
    }

    let debug = root.join("target/debug/hfs");
    if debug.is_file() {
        return debug;
    }

    PathBuf::from("hfs")
}

/// Print a decision that blocks the prompt and shows the reason.
fn block(reason: &str) {
    let payload = json!({
        "decision": "block",
        "reason": reason,
        "suppressOriginalPrompt": true,
    });
    println!("{payload}");
}

/// Run the hook for one submitted prompt.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn run() -> AppResult<()> {
    let payload = read_payload()?;
    let prompt = payload
        .get("prompt")
        .and_then(|value| value.as_str())
        .unwrap_or_default();

    let Some(command) = command_from_prompt(prompt) else {
        return Ok(());
    };

    let root = working_root();
    let binary = hfs_binary(&root);
    let arguments: Vec<String> = command.split_whitespace().map(String::from).collect();

    let output = Command::new(&binary)
        .args(&arguments)
        .current_dir(&root)
        .output()
        .map_err(|error| AppError::Generic {
            message: format!("cannot run {}: {error}", binary.display()),
        })?;

    let mut report = String::from_utf8_lossy(&output.stdout).to_string();
    report.push_str(&String::from_utf8_lossy(&output.stderr));
    let report = report.trim().to_string();

    let report = if report.is_empty() {
        format!("Exit code: {}", output.status.code().unwrap_or(1))
    } else {
        report
    };

    block(&report);
    Ok(())
}
