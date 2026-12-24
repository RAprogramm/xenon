// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The podman secrets the API key lives in: the inspect and the replace.

use std::{
    io::Write,
    process::{Command, Stdio}
};

use crate::error::{AppError, AppResult};

/// Whether the named secret exists in the podman store.
#[must_use]
pub fn secret_exists(name: &str) -> bool {
    Command::new("podman")
        .args(["secret", "inspect", name])
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Replace the named secret with the value through its standard input.
///
/// The value never appears in the command line or the podman metadata, so a
/// reader of `ps` or `podman inspect` cannot pick it up.
///
/// # Arguments
///
/// * `name` — the name of the secret in the podman store.
/// * `value` — the bytes the secret holds.
///
/// # Errors
///
/// Returns an error when podman refuses the removal or the creation.
pub fn secret_replace(name: &str, value: &str) -> AppResult<()> {
    if secret_exists(name) {
        let removal = Command::new("podman")
            .args(["secret", "rm", name])
            .output()?;
        if !removal.status.success() {
            return Err(AppError::PodmanError {
                command: format!("podman secret rm {name}"),
                message: String::from_utf8_lossy(&removal.stderr).to_string()
            });
        }
    }
    let mut child = Command::new("podman")
        .args(["secret", "create", name, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(value.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(AppError::PodmanError {
            command: format!("podman secret create {name}"),
            message: String::from_utf8_lossy(&output.stderr).to_string()
        });
    }
    Ok(())
}
