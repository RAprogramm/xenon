// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The podman calls themselves: run the command, take what podman prints, and
//! report the failure when the command fails.

use std::process::Command;

use crate::error::{AppError, AppResult};

/// Run a podman command and return the output.
///
/// # Errors
///
/// Returns an error when the command fails to execute.
pub fn podman_output(args: &[&str]) -> AppResult<std::process::Output> {
    Command::new("podman")
        .args(args)
        .output()
        .map_err(|e| AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: e.to_string()
        })
}

/// Run a podman command and return the stdout as a string.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned or answers with a failure.
pub fn podman_stdout(args: &[&str]) -> AppResult<String> {
    let output = podman_output(args)?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: String::from_utf8_lossy(&output.stderr).trim().to_string()
        });
    }
    String::from_utf8(output.stdout).map_err(|e| AppError::PodmanError {
        command: format!("podman {}", args.join(" ")),
        message: format!("invalid UTF-8: {e}")
    })
}

/// Run a podman command without blocking the async runtime.
///
/// # Arguments
///
/// * `args` — the arguments after the program name.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned.
pub async fn podman_output_async(args: &[&str]) -> AppResult<std::process::Output> {
    tokio::process::Command::new("podman")
        .args(args)
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: e.to_string()
        })
}

/// The stdout of a podman command, asked without blocking the runtime.
///
/// # Arguments
///
/// * `args` — the arguments after the program name.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned or answers with a failure.
pub async fn podman_stdout_async(args: &[&str]) -> AppResult<String> {
    let output = podman_output_async(args).await?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: String::from_utf8_lossy(&output.stderr).trim().to_string()
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Run a podman command to completion, without blocking the runtime.
///
/// The bool says whether podman reported success; a command that cannot be
/// spawned is an error. The output streams to the terminal, so the caller
/// keeps the progress of a pull or a removal.
///
/// # Errors
///
/// Returns an error when podman cannot be spawned.
pub async fn podman_status_async(args: &[&str]) -> AppResult<bool> {
    let status = tokio::process::Command::new("podman")
        .args(args)
        .kill_on_drop(true)
        .status()
        .await
        .map_err(|e| AppError::PodmanError {
            command: format!("podman {}", args.join(" ")),
            message: e.to_string()
        })?;
    Ok(status.success())
}

/// A podman process ready for arguments, without blocking the runtime.
///
/// The callers that stream the output wire the stdio themselves.
#[must_use]
pub fn podman_command() -> tokio::process::Command {
    tokio::process::Command::new("podman")
}

/// Run the container command to completion and report a podman failure.
///
/// The command blocks until the container exits. A container that exits
/// non-zero becomes an [`AppError::PodmanError`] naming the exit status.
///
/// # Errors
///
/// Returns an error when the command cannot be spawned or the container
/// exits non-zero.
pub fn run_container_command(cmd: &[String]) -> AppResult<()> {
    let status = Command::new(&cmd[0]).args(&cmd[1..]).status()?;
    if !status.success() {
        return Err(AppError::PodmanError {
            command: "podman run".to_string(),
            message: format!("Container exited with status: {status}")
        });
    }
    Ok(())
}

/// The first meaningful lines podman printed on failure.
///
/// # Arguments
///
/// * `stderr` — the captured standard error of the podman process.
///
/// # Returns
///
/// Up to three trimmed lines, each capped at 200 characters, or an empty
/// string.
///
/// # Examples
///
/// ```
/// use xenon::podman::stderr_detail;
///
/// assert_eq!(stderr_detail("\nError: no device\n"), "Error: no device\n");
/// ```
#[must_use]
pub fn stderr_detail(stderr: &str) -> String {
    let mut detail = String::new();
    for line in stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
    {
        detail.push_str(&line.chars().take(200).collect::<String>());
        detail.push('\n');
    }
    detail
}
