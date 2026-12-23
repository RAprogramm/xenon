// SPDX-FileCopyrightText: 2026 RAprogramm <andrey.rozanov.vl@gmail.com>
//
// SPDX-License-Identifier: MIT

//! NPU autostart management.

use std::{
    env::current_exe,
    fs::{create_dir_all, read_to_string, write},
    path::PathBuf
};

use crate::{
    error::{AppError, AppResult},
    server::running_model_key_async,
    system::systemd::{remove_units, systemctl, unit_dir, user_systemd_reachable}
};

const SERVICE_NAME: &str = "halogen-flash.service";

/// What the login autostart unit is in.
#[derive(Debug)]
pub enum AutostartState {
    /// No unit file exists.
    Off,
    /// The unit points at a binary that no longer exists.
    StaleTarget(String),
    /// The unit exists but this machine has no user systemd.
    NoSystemd,
    /// The unit is enabled.
    Enabled,
    /// The unit exists but is not enabled.
    UnitNotEnabled
}

/// What enabling autostart did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutostartEnableOutcome {
    /// A full model runs, so the unit takes effect at the next boot.
    FullModelRunning,
    /// The unit was enabled and started now.
    Started
}

/// The path of the autostart unit.
fn unit_path() -> PathBuf {
    unit_dir().join(SERVICE_NAME)
}

/// Show autostart status.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn autostart_status() -> AppResult<AutostartState> {
    let path = unit_path();
    if !path.exists() {
        return Ok(AutostartState::Off);
    }
    let content = read_to_string(&path)?;
    let target = content
        .lines()
        .find(|line| line.starts_with("ExecStart="))
        .and_then(|line| line.strip_prefix("ExecStart="))
        .and_then(|line| line.split_whitespace().next())
        .map(String::from);
    if let Some(target) = target
        && !std::path::Path::new(&target).exists()
    {
        return Ok(AutostartState::StaleTarget(target));
    }
    if !user_systemd_reachable().await {
        return Ok(AutostartState::NoSystemd);
    }
    if systemctl(&["is-enabled", SERVICE_NAME]).await.is_ok() {
        Ok(AutostartState::Enabled)
    } else {
        Ok(AutostartState::UnitNotEnabled)
    }
}

/// Enable autostart.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn autostart_enable() -> AppResult<AutostartEnableOutcome> {
    if !user_systemd_reachable().await {
        return Err(AppError::Generic {
            message: "This machine has no user systemd, so autostart cannot be set up."
                .to_string()
        });
    }
    let path = unit_path();
    create_dir_all(unit_dir())?;
    let script_path = current_exe()?;
    let script_path = script_path.to_string_lossy();
    let content = format!(
        "[Unit]
Description=Halogen Flash (starts the server at login)
Wants=network-online.target
After=network-online.target
StartLimitIntervalSec=600
StartLimitBurst=4
[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart={script_path} start
TimeoutStartSec=900
Restart=on-failure
RestartSec=30
[Install]
WantedBy=default.target
"
    );
    write(&path, content)?;
    systemctl(&["daemon-reload"]).await?;
    systemctl(&["enable", SERVICE_NAME]).await?;
    if running_model_key_async().await?.is_some() {
        return Ok(AutostartEnableOutcome::FullModelRunning);
    }
    systemctl(&["start", SERVICE_NAME]).await?;
    Ok(AutostartEnableOutcome::Started)
}

/// Disable autostart.
///
/// # Errors
///
/// Returns an error when the operation fails.
pub async fn autostart_disable() -> AppResult<()> {
    remove_units(&[SERVICE_NAME], &[SERVICE_NAME]).await
}
