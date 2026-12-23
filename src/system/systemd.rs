// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! The user systemd units and the `systemctl --user` calls that manage them.

use std::{fs::remove_file, path::PathBuf};

use crate::error::{AppError, AppResult};

/// The directory the user units of systemd live in.
#[must_use]
pub fn unit_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join(".config/systemd/user")
}

/// Whether the machine answers as a user systemd instance.
#[must_use]
pub async fn user_systemd_reachable() -> bool {
    tokio::process::Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .await
        .is_ok_and(|output| output.status.success())
}

/// Run one `systemctl --user` command and fail when it does not work.
///
/// # Arguments
///
/// * `args` — the command and its arguments, without `--user`.
///
/// # Errors
///
/// Returns an error when systemd cannot be reached or answers with a failure.
pub async fn systemctl(args: &[&str]) -> AppResult<()> {
    let output = tokio::process::Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .await
        .map_err(|error| AppError::Generic {
            message: format!("systemctl did not answer: {error}")
        })?;
    if !output.status.success() {
        return Err(AppError::Generic {
            message: format!(
                "`systemctl --user {}` did not work: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            )
        });
    }
    Ok(())
}

/// Disable and stop one unit, tolerating a unit systemd never knew about.
///
/// # Arguments
///
/// * `unit` — the unit name to disable and stop.
///
/// # Errors
///
/// Returns an error when systemd cannot be reached or refuses for a reason
/// other than the unit not existing.
async fn disable_unit(unit: &str) -> AppResult<()> {
    let output = tokio::process::Command::new("systemctl")
        .arg("--user")
        .args(["disable", "--now", unit])
        .output()
        .await
        .map_err(|error| AppError::Generic {
            message: format!("systemctl did not answer: {error}")
        })?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("does not exist") {
        return Ok(());
    }
    Err(AppError::Generic {
        message: format!(
            "`systemctl --user disable --now {unit}` did not work: {}",
            stderr.trim()
        )
    })
}

/// Disable units, delete their files from the user unit directory, and
/// reload the daemon.
///
/// # Arguments
///
/// * `disable` — the units to disable and stop.
/// * `remove` — the unit files to delete, whether or not they are enabled.
///
/// # Errors
///
/// Returns an error when systemd refuses or a unit file cannot be removed.
pub async fn remove_units(disable: &[&str], remove: &[&str]) -> AppResult<()> {
    for unit in disable {
        disable_unit(unit).await?;
    }
    for unit in remove {
        let path = unit_dir().join(unit);
        if path.exists() {
            remove_file(&path)?;
        }
    }
    systemctl(&["daemon-reload"]).await?;
    Ok(())
}
