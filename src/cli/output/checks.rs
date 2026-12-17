// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
// SPDX-License-Identifier: MIT

//! Environment checks the commands require before they run.

use super::text::err;
use crate::error::AppResult;

/// Check if a command exists.
///
/// # Arguments
///
/// * `cmd` — the name of the command.
///
/// # Returns
///
/// `true` when the command is on the search path.
#[must_use]
pub fn have(cmd: &str) -> bool {
    which::which(cmd).is_ok()
}

/// Require podman.
///
/// # Errors
///
/// Returns an error when podman is missing.
pub fn require_podman() -> AppResult<()> {
    if !have("podman") {
        err("podman is needed. Run `xenon init` to install it.");
    }
    Ok(())
}

/// Require not running as root.
///
/// # Errors
///
/// Returns an error when the command runs as root.
pub fn require_not_root() -> AppResult<()> {
    let output = std::process::Command::new("id").arg("-u").output()?;
    let uid_str = String::from_utf8_lossy(&output.stdout);
    let uid_str = uid_str.trim();
    if uid_str == "0" {
        err("Don't run this as root (sudo). Run as your normal user.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_have() {
        assert!(have("sh"));
        assert!(!have("this_command_definitely_does_not_exist_12345"));
    }
}
